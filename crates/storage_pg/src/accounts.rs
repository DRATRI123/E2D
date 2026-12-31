//! Sign-in, devices and invitations. Tokens and codes are kept only as hashes; a password is kept
//! as Argon2id. Nothing here tells a stranger whether a sign-in name exists.
use crate::apply::Trust;
use crate::{Error, Pg, Result, enter, hash, new_id, random};
use bos_sync::access::Access;
use bos_sync::wire::{Hello, Session};
use bos_sync::{Event, Op, Row, SCHEMA};
use deadpool_postgres::Transaction;
use serde_json::{Value, json};

const ACCESS_MS: i64 = 15 * 60_000;
/// A phone may stay away for 90 days and more without signing in again.
const REFRESH_MS: i64 = 200 * 86_400_000;
const INVITE_MS: i64 = 2 * 86_400_000;
const SETUP_MS: i64 = 7 * 86_400_000;
/// Wrong passwords before the name has to wait.
const FREE_TRIES: i64 = 5;
const LONGEST_WAIT_MS: i64 = 15 * 60_000;

/// The person and device behind a request.
#[derive(Debug, Clone)]
pub struct Who {
    pub org: String,
    pub user: String,
    pub device: String,
    pub role: String,
    pub access: Access,
    /// The device was signed out by the owner, or the person left. It may still hand over what it
    /// has, but gets nothing.
    pub removed: bool,
}

impl Who {
    /// The server itself.
    pub(crate) fn server(org: &str) -> Self {
        Self {
            org: org.into(),
            user: String::new(),
            device: String::new(),
            role: "owner".into(),
            access: Access::everything(),
            removed: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct NewBusiness {
    pub code: String,
    pub org: String,
    pub user: String,
    pub device: String,
    pub login: String,
    pub password: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Invite {
    pub code: String,
    pub expires_ms: i64,
}

fn clean_login(login: &str) -> Result<String> {
    let login = login.trim().to_lowercase();
    let good = (3..=100).contains(&login.chars().count()) && !login.chars().any(char::is_control);
    if good {
        Ok(login)
    } else {
        Err(Error::Invalid("login"))
    }
}

async fn hash_password(password: &str) -> Result<String> {
    if password.chars().count() < 8 || password.len() > 200 {
        return Err(Error::Invalid("password"));
    }
    let password = password.to_string();
    let work = move || bos_security::hash_password(&password, random());
    let hash = tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Invalid("password"))?;
    hash.map_err(|_| Error::Invalid("password"))
}

async fn password_fits(password: &str, hash: &str) -> bool {
    let (password, hash) = (password.to_string(), hash.to_string());
    tokio::task::spawn_blocking(move || bos_security::password_fits(&password, &hash))
        .await
        .unwrap_or(false)
}

/// Easy to read out: no letters that look alike.
fn code() -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes: [u8; 16] = random();
    let text: Vec<String> = bytes
        .chunks(4)
        .map(|c| {
            c.iter()
                .map(|b| LETTERS[usize::from(b % 32)] as char)
                .collect()
        })
        .collect();
    text.join("-")
}

fn clean_code(code: &str) -> String {
    let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect();
    hash(&code.to_uppercase())
}

fn token() -> String {
    random::<32>().iter().map(|b| format!("{b:02x}")).collect()
}

impl Pg {
    // ---------------------------------------------------------------- for the administrator

    /// A code that lets one new business onto this server.
    pub async fn new_setup_code(&self) -> Result<String> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let code = code();
        tx.batch_execute("SET LOCAL ROLE NONE").await?;
        tx.execute(
            "INSERT INTO srv.setup_codes (code_hash,expires_ms) VALUES ($1,$2)",
            &[&clean_code(&code), &(self.now() + SETUP_MS)],
        )
        .await?;
        tx.commit().await?;
        Ok(code)
    }

    /// For an owner who forgot the password. All devices of the person stay signed in.
    pub async fn set_password(&self, login: &str, password: &str) -> Result<()> {
        let (login, hash) = (clean_login(login)?, hash_password(password).await?);
        let sql =
            "UPDATE srv.logins SET password_hash=$2,failed=0,locked_until_ms=0 WHERE login=$1";
        match self.client().await?.execute(sql, &[&login, &hash]).await? {
            0 => Err(Error::NotFound),
            _ => Ok(()),
        }
    }

    // ---------------------------------------------------------------- joining

    /// Puts a business that lives on one device onto this server.
    pub async fn register(&self, b: &NewBusiness) -> Result<Session> {
        let (login, hash, now) = (
            clean_login(&b.login)?,
            hash_password(&b.password).await?,
            self.now(),
        );
        for id in [&b.org, &b.user, &b.device] {
            if !(30..=40).contains(&id.len())
                || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            {
                return Err(Error::Invalid("id"));
            }
        }
        // The answer of an earlier try may have been lost: the same person goes on where it ended.
        if let Ok((org, user)) = self.check_password(&login, &b.password).await {
            let mut client = self.client().await?;
            let tx = client.transaction().await?;
            enter(&tx, &org).await?;
            if (&org, &user) != (&b.org, &b.user) || self.is_ready(&tx, &org).await? {
                return Err(Error::LoginTaken);
            }
            let s = self.start_session(&tx, &org, &user, &b.device).await?;
            tx.commit().await?;
            return Ok(Session { empty: true, ..s });
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &b.org).await?;
        let sql = "UPDATE srv.setup_codes SET used_ms=$2 WHERE code_hash=$1 AND used_ms IS NULL AND expires_ms>$2";
        if tx.execute(sql, &[&clean_code(&b.code), &now]).await? != 1 {
            return Err(Error::BadCode);
        }
        let sql = "INSERT INTO srv.orgs (org_id,created_ms) VALUES ($1,$2) ON CONFLICT DO NOTHING";
        if tx.execute(sql, &[&b.org, &now]).await? != 1 {
            return Err(Error::Invalid("already here"));
        }
        self.add_login(&tx, &b.org, &b.user, &login, &hash).await?;
        let s = self.start_session(&tx, &b.org, &b.user, &b.device).await?;
        tx.commit().await?;
        Ok(Session { empty: true, ..s })
    }

    async fn add_login(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        user: &str,
        login: &str,
        hash: &str,
    ) -> Result<()> {
        let sql = "INSERT INTO srv.logins (login,org_id,user_id,password_hash,created_ms) VALUES ($1,$2,$3,$4,$5)
                   ON CONFLICT DO NOTHING";
        match tx
            .execute(sql, &[&login, &org, &user, &hash, &self.now()])
            .await?
        {
            1 => Ok(()),
            _ => Err(Error::LoginTaken),
        }
    }

    /// A code with which one person joins on one device. An older open code of the person ends.
    pub async fn invite(&self, who: &Who, user: &str) -> Result<Invite> {
        if !who.access.has(bos_sync::access::Right::Staff) || who.removed {
            return Err(Error::NotAllowed);
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let row = self
            .user_row(&tx, &who.org, user)
            .await?
            .ok_or(Error::NotFound)?;
        if row.get("ended_ms").is_some_and(|v| !v.is_null()) {
            return Err(Error::NotFound);
        }
        // Whoever holds the code becomes this person, so it needs at least the same rights.
        let theirs = self.access_of(&tx, &who.org, &row).await?;
        if who.role != "owner"
            && (row["role"] == "owner" || !theirs.rights.is_subset(&who.access.rights))
        {
            return Err(Error::NotAllowed);
        }
        tx.execute(
            "DELETE FROM srv.invites WHERE org_id=$1 AND user_id=$2 AND used_ms IS NULL",
            &[&who.org, &user],
        )
        .await?;
        let invite = Invite {
            code: code(),
            expires_ms: self.now() + INVITE_MS,
        };
        tx.execute(
            "INSERT INTO srv.invites (code_hash,org_id,user_id,made_by,expires_ms) VALUES ($1,$2,$3,$4,$5)",
            &[&clean_code(&invite.code), &who.org, &user, &who.user, &invite.expires_ms],
        )
        .await?;
        tx.commit().await?;
        Ok(invite)
    }

    /// Joins with an invitation. The person chooses a name and password, or sets a new password
    /// when there was one before.
    pub async fn join(
        &self,
        invite: &str,
        login: &str,
        password: &str,
        device_name: &str,
    ) -> Result<Session> {
        let (login, hash, now) = (
            clean_login(login)?,
            hash_password(password).await?,
            self.now(),
        );
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let sql = "UPDATE srv.invites SET used_ms=$2 WHERE code_hash=$1 AND used_ms IS NULL AND expires_ms>$2
                   RETURNING org_id,user_id";
        let row = tx
            .query_opt(sql, &[&clean_code(invite), &now])
            .await?
            .ok_or(Error::BadCode)?;
        let (org, user): (String, String) = (row.get(0), row.get(1));
        enter(&tx, &org).await?;
        tx.execute(
            "DELETE FROM srv.logins WHERE org_id=$1 AND user_id=$2",
            &[&org, &user],
        )
        .await?;
        self.add_login(&tx, &org, &user, &login, &hash).await?;
        let s = self.add_device(&tx, &org, &user, device_name).await?;
        tx.commit().await?;
        Ok(s)
    }

    /// Signs in on a new device.
    pub async fn sign_in(&self, login: &str, password: &str, device_name: &str) -> Result<Session> {
        let (org, user) = self.check_password(login, password).await?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &org).await?;
        let s = self.add_device(&tx, &org, &user, device_name).await?;
        tx.commit().await?;
        Ok(s)
    }

    /// The same person goes on with the same device, after its sign-in ran out. A removed device
    /// stays removed: it can only hand over what it still has.
    pub async fn sign_in_again(
        &self,
        login: &str,
        password: &str,
        device: &str,
    ) -> Result<Session> {
        let (org, user) = self.check_password(login, password).await?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &org).await?;
        let sql = "SELECT user_id=$3 FROM devices WHERE org_id=$1 AND id=$2";
        let own = tx.query_opt(sql, &[&org, &device, &user]).await?;
        let own: Option<bool> = own.ok_or(Error::NotFound)?.get(0);
        if own != Some(true) {
            return Err(Error::NotAllowed);
        }
        let sql = "UPDATE srv.sessions SET ended_ms=$3 WHERE org_id=$1 AND device_id=$2 AND ended_ms IS NULL";
        tx.execute(sql, &[&org, &device, &self.now()]).await?;
        let s = self.start_session(&tx, &org, &user, device).await?;
        tx.commit().await?;
        Ok(s)
    }

    async fn check_password(&self, login: &str, password: &str) -> Result<(String, String)> {
        let login = clean_login(login).map_err(|_| Error::WrongPassword)?;
        let now = self.now();
        let client = self.client().await?;
        let sql =
            "SELECT org_id,user_id,password_hash,locked_until_ms FROM srv.logins WHERE login=$1";
        let Some(r) = client.query_opt(sql, &[&login]).await? else {
            // Takes as long as a wrong password.
            let _ = hash_password("not a real password").await;
            return Err(Error::WrongPassword);
        };
        if r.get::<_, i64>(3) > now {
            return Err(Error::TooManyTries);
        }
        if password_fits(password, r.get(2)).await {
            client
                .execute(
                    "UPDATE srv.logins SET failed=0,locked_until_ms=0 WHERE login=$1",
                    &[&login],
                )
                .await?;
            return Ok((r.get(0), r.get(1)));
        }
        let sql =
            "UPDATE srv.logins SET failed=failed+1,locked_until_ms=CASE WHEN failed+1<$2 THEN 0
                   ELSE $3+least($4,30000*(2^least(failed+1-$2,10))::bigint) END WHERE login=$1";
        client
            .execute(sql, &[&login, &FREE_TRIES, &now, &LONGEST_WAIT_MS])
            .await?;
        Err(Error::WrongPassword)
    }

    pub async fn change_password(&self, who: &Who, old: &str, new: &str) -> Result<()> {
        let sql = "SELECT login FROM srv.logins WHERE org_id=$1 AND user_id=$2";
        let row = self
            .client()
            .await?
            .query_opt(sql, &[&who.org, &who.user])
            .await?
            .ok_or(Error::NotFound)?;
        let login: String = row.get(0);
        self.check_password(&login, old).await?;
        self.set_password(&login, new).await
    }

    /// Every device gets its own letters for bill numbers, so two devices never make the same one.
    async fn add_device(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        user: &str,
        name: &str,
    ) -> Result<Session> {
        let head = self.lock_line(tx, org).await?;
        if !self.is_ready(tx, org).await? {
            return Err(Error::NotReady);
        }
        let row = self
            .user_row(tx, org, user)
            .await?
            .ok_or(Error::WrongPassword)?;
        if row.get("ended_ms").is_some_and(|v| !v.is_null()) {
            return Err(Error::WrongPassword);
        }
        let used: Vec<String> = tx
            .query("SELECT series FROM devices", &[])
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect();
        let series = next_series(&used);
        let branch = match row.get("branch_id").and_then(Value::as_str) {
            Some(b) => b.to_string(),
            None => tx
                .query_one("SELECT min(id) FROM branches", &[])
                .await?
                .get(0),
        };
        let name: String = name.trim().chars().take(40).collect();
        let id = new_id(self.now());
        let row = json!({
            "id": id, "org_id": org, "branch_id": branch, "series": series, "user_id": user,
            "name": if name.is_empty() { &series } else { &name },
        });
        let op = insert_op("devices", row);
        self.server_change(tx, org, head + 1, "device.added", &id, vec![op])
            .await?;
        self.start_session(tx, org, user, &id).await
    }

    /// A change that the server makes itself, in the same line as all others.
    pub(crate) async fn server_change(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        seq: i64,
        kind: &str,
        entity: &str,
        ops: Vec<Op>,
    ) -> Result<()> {
        let who = Who::server(org);
        let e = Event {
            id: new_id(self.now()),
            schema: SCHEMA,
            device: String::new(),
            user: String::new(),
            base: seq - 1,
            made_ms: self.now(),
            kind: kind.into(),
            entity_id: entity.into(),
            reason: String::new(),
            blind: false,
            ops,
        };
        let done = self.apply_in(tx, &who, &e, Trust::Owner, seq).await?;
        self.write_down(tx, &who, &e, seq, &done).await
    }

    // ---------------------------------------------------------------- sessions

    async fn start_session(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        user: &str,
        device: &str,
    ) -> Result<Session> {
        let (access_token, refresh_token, now) = (token(), token(), self.now());
        tx.execute(
            "INSERT INTO srv.sessions (id,org_id,user_id,device_id,access_hash,access_until_ms,refresh_hash,
               refresh_until_ms,rotated_ms,created_ms,seen_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$9,$9)",
            &[
                &new_id(now), &org, &user, &device, &hash(&access_token), &(now + ACCESS_MS), &hash(&refresh_token),
                &(now + REFRESH_MS), &now,
            ],
        )
        .await?;
        Ok(Session {
            org: org.into(),
            user: user.into(),
            device: device.into(),
            access_token,
            refresh_token,
            empty: false,
        })
    }

    /// New tokens for old ones. The old refresh token works once more only while the new ones were
    /// never used, because the answer may have been lost on the way. After that it means that
    /// somebody copied it, and the session ends.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Session> {
        let (old, now) = (hash(refresh_token), self.now());
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let sql = "SELECT id,org_id,user_id,device_id,refresh_hash=$1,seen_ms>rotated_ms,refresh_until_ms>$2 AND ended_ms IS NULL
                   FROM srv.sessions WHERE refresh_hash=$1 OR old_refresh_hash=$1 FOR UPDATE";
        let r = tx
            .query_opt(sql, &[&old, &now])
            .await?
            .ok_or(Error::NotSignedIn)?;
        let (id, current, used, valid): (String, bool, bool, bool) =
            (r.get(0), r.get(4), r.get(5), r.get(6));
        if !valid {
            return Err(Error::NotSignedIn);
        }
        if !current && used {
            tx.execute(
                "UPDATE srv.sessions SET ended_ms=$2 WHERE id=$1",
                &[&id, &now],
            )
            .await?;
            tx.commit().await?;
            return Err(Error::NotSignedIn);
        }
        let (access_token, refresh_token) = (token(), token());
        tx.execute(
            "UPDATE srv.sessions SET access_hash=$2,access_until_ms=$3,refresh_hash=$4,refresh_until_ms=$5,
               old_refresh_hash=$6,rotated_ms=$7,seen_ms=$7 WHERE id=$1",
            &[&id, &hash(&access_token), &(now + ACCESS_MS), &hash(&refresh_token), &(now + REFRESH_MS), &old, &now],
        )
        .await?;
        tx.commit().await?;
        let (org, user, device) = (r.get(1), r.get(2), r.get(3));
        Ok(Session {
            org,
            user,
            device,
            access_token,
            refresh_token,
            empty: false,
        })
    }

    /// Who sends this request. Rights are read fresh each time, so a change counts at once.
    pub async fn who(&self, access_token: &str) -> Result<Who> {
        let now = self.now();
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let st = tx
            .prepare_cached(
                "SELECT id,org_id,user_id,device_id,seen_ms,rotated_ms FROM srv.sessions
                 WHERE access_hash=$1 AND access_until_ms>$2 AND ended_ms IS NULL",
            )
            .await?;
        let r = tx
            .query_opt(&st, &[&hash(access_token), &now])
            .await?
            .ok_or(Error::NotSignedIn)?;
        let (session, org, user, device): (String, String, String, String) =
            (r.get(0), r.get(1), r.get(2), r.get(3));
        let (seen, rotated): (i64, i64) = (r.get(4), r.get(5));
        if seen <= rotated || seen < now - 60_000 {
            let seen = now.max(rotated + 1);
            tx.execute(
                "UPDATE srv.sessions SET seen_ms=$2 WHERE id=$1",
                &[&session, &seen],
            )
            .await?;
        }
        enter(&tx, &org).await?;
        let who = match self.user_row(&tx, &org, &user).await? {
            // The first device before its first copy.
            None if !self.is_ready(&tx, &org).await? => Who {
                user,
                device,
                ..Who::server(&org)
            },
            None => return Err(Error::NotSignedIn),
            Some(row) => {
                let gone = |r: &Row, c: &str| r.get(c).is_some_and(|v| !v.is_null());
                let st = tx
                    .prepare_cached(
                        "SELECT removed_ms IS NOT NULL FROM devices WHERE org_id=$1 AND id=$2",
                    )
                    .await?;
                let removed = tx
                    .query_opt(&st, &[&org, &device])
                    .await?
                    .is_some_and(|r| r.get(0));
                Who {
                    role: row
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    access: self.access_of(&tx, &org, &row).await?,
                    removed: removed || gone(&row, "ended_ms"),
                    org,
                    user,
                    device,
                }
            }
        };
        tx.commit().await?;
        Ok(who)
    }

    pub async fn sign_out(&self, access_token: &str) -> Result<()> {
        let sql = "UPDATE srv.sessions SET ended_ms=$2 WHERE access_hash=$1";
        self.client()
            .await?
            .execute(sql, &[&hash(access_token), &self.now()])
            .await?;
        Ok(())
    }

    pub async fn hello(&self, who: &Who) -> Result<Hello> {
        let sql = "SELECT head,(SELECT epoch FROM srv.meta) FROM srv.orgs WHERE org_id=$1";
        let r = self.client().await?.query_one(sql, &[&who.org]).await?;
        Ok(Hello {
            head: r.get(0),
            epoch: r.get(1),
            view: who.access.view_key(),
            now_ms: self.now(),
            schema: SCHEMA,
        })
    }

    async fn user_row(&self, tx: &Transaction<'_>, org: &str, user: &str) -> Result<Option<Row>> {
        let st = tx
            .prepare_cached("SELECT to_jsonb(u) FROM users u WHERE org_id=$1 AND id=$2")
            .await?;
        Ok(tx
            .query_opt(&st, &[&org, &user])
            .await?
            .and_then(|r| object(r.get(0))))
    }

    pub(crate) async fn access_of(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        user: &Row,
    ) -> Result<Access> {
        let custom = match user.get("custom_role_id").and_then(Value::as_str) {
            Some(id) if user.get("role") == Some(&json!("custom")) => {
                let st = tx
                    .prepare_cached(
                        "SELECT to_jsonb(c) FROM custom_roles c WHERE org_id=$1 AND id=$2",
                    )
                    .await?;
                tx.query_opt(&st, &[&org, &id])
                    .await?
                    .and_then(|r| object(r.get(0)))
            }
            _ => None,
        };
        Ok(Access::from_rows(user, custom.as_ref()))
    }
}

fn object(v: Value) -> Option<Row> {
    match v {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

pub(crate) fn insert_op(table: &str, row: Value) -> Op {
    let row = object(row).unwrap_or_default();
    let key = Row::from_iter([("id".to_string(), row["id"].clone())]);
    Op {
        table: table.into(),
        key,
        old: None,
        new: Some(row),
    }
}

/// A1 to Z9, then AA1 to ZZ9. A letter at the end would look like the mark of a credit note, and no
/// series may be the start of another one.
fn next_series(used: &[String]) -> String {
    let short = ('A'..='Z').flat_map(|l| (1..=9).map(move |n| format!("{l}{n}")));
    let long = ('A'..='Z')
        .flat_map(|a| ('A'..='Z').flat_map(move |b| (1..=9).map(move |n| format!("{a}{b}{n}"))));
    let clashes = |s: &str| {
        used.iter()
            .any(|u| s.starts_with(u.as_str()) || u.starts_with(s))
    };
    short
        .chain(long)
        .find(|s| !clashes(s))
        .unwrap_or_else(|| format!("Z{}", used.len()))
}

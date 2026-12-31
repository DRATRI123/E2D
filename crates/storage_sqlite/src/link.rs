//! The connection of this device with a server: what waits to be sent, what the server said, and
//! the first copy in both directions. The network itself is in the client crate.
use crate::apply::Mode;
use crate::capture::{self, columns, sql_value, where_key};
use crate::db::{Change, Context, open_file};
use crate::setup::{load_context, put_setting};
use crate::{Error, Result, Store};
use bos_sync::access::{Access, Right};
use bos_sync::tables::{TABLES, Table, table};
use bos_sync::wire::{Ack, Hello, Outcome, Part, Remote, Session};
use bos_sync::{Event, Op, Row};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::PathBuf;

/// Sent events are kept this long, in case the server loses them and is restored from a backup.
const KEEP_SENT_MS: i64 = 90 * 86_400_000;
/// A clock that is wrong by more than this is reported.
const CLOCK_LIMIT_MS: i64 = 5 * 60_000;
/// Rows of one table in one message of the first copy.
const PART_ROWS: i64 = 1000;

pub(crate) fn text(conn: &Connection, key: &str) -> Result<Option<String>> {
    let sql = "SELECT value FROM sync_state WHERE key=?1";
    Ok(conn
        .prepare_cached(sql)?
        .query_row([key], |r| r.get(0))
        .optional()?)
}

pub(crate) fn number(conn: &Connection, key: &str) -> Result<i64> {
    Ok(text(conn, key)?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

pub(crate) fn put(conn: &Connection, key: &str, value: impl ToString) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO sync_state VALUES (?1,?2) ON CONFLICT (key) DO UPDATE SET value=excluded.value",
    )?
    .execute([key, &value.to_string()])?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkState {
    /// One device, no server.
    #[default]
    Off,
    /// The first copy goes to the server.
    Sending,
    /// The business is being loaded. It cannot be used yet.
    Loading,
    Ready,
}

/// What the user sees about the sync.
#[derive(Debug, Clone, Default)]
pub struct SyncInfo {
    pub state: LinkState,
    pub server: String,
    /// Changes that were not sent yet.
    pub waiting: i64,
    /// Changes that the server refused.
    pub refused: i64,
    /// Open questions, such as two phone numbers for one customer.
    pub questions: i64,
    pub last_ok_ms: Option<i64>,
    /// Stable code of the last problem, empty when all is well.
    pub problem: String,
    /// The clock of the phone minus the clock of the server, when it is wrong.
    pub clock_off_ms: Option<i64>,
    /// 0 to 100 while sending or loading the first copy.
    pub percent: i64,
}

/// Backups of this device on the server.
#[derive(Debug, Clone, Default)]
pub struct ServerBackup {
    pub on: bool,
    pub last_ms: Option<i64>,
    pub due: bool,
}

/// A change that the server did not take.
#[derive(Debug, Clone)]
pub struct RefusedRow {
    pub event_id: String,
    pub kind: String,
    pub entity_id: String,
    pub made_ms: i64,
    /// already_done, not_allowed, period_locked, missing, depends_on, removed, held ...
    pub reason: String,
    pub detail: String,
    /// Number of the bill or receipt, or the name of the customer or product.
    pub title: String,
    /// Later changes that go with it when it is taken back.
    pub depending: i64,
}

/// Everything the client needs to talk to the server.
#[derive(Debug, Clone, Default)]
pub struct Connected {
    /// This device, also while the business is still loading.
    pub device: String,
    pub server: String,
    /// SHA-256 of the certificate, for a server with its own certificate.
    pub pin: String,
    pub access_token: String,
    pub refresh_token: String,
    pub cursor: i64,
}

impl Store {
    pub fn access(&self) -> Result<Access> {
        Ok(self.context()?.access)
    }

    pub fn sync_info(&self) -> Result<SyncInfo> {
        let c = &self.conn;
        if !capture::is_linked(c)? {
            // A restored copy still knows where its business was.
            return Ok(SyncInfo {
                server: text(c, "server")?.unwrap_or_default(),
                ..SyncInfo::default()
            });
        }
        let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
        let state = match text(c, "load")?.as_deref() {
            Some("sending") => LinkState::Sending,
            Some("loading") => LinkState::Loading,
            _ => LinkState::Ready,
        };
        let percent = match state {
            LinkState::Sending => number(c, "up_table")? * 100 / TABLES.len() as i64,
            LinkState::Loading => number(c, "cursor")? * 100 / number(c, "head")?.max(1),
            _ => 100,
        };
        let off = number(c, "clock_off")?;
        Ok(SyncInfo {
            state,
            server: text(c, "server")?.unwrap_or_default(),
            waiting: count("SELECT count(*) FROM sync_outbox WHERE state='waiting'")?,
            refused: count("SELECT count(*) FROM sync_outbox WHERE state='refused'")?
                + count("SELECT count(*) FROM sync_inbox")?,
            questions: count("SELECT count(*) FROM attention WHERE resolved_ms IS NULL")?,
            last_ok_ms: text(c, "last_ok")?.and_then(|v| v.parse().ok()),
            problem: text(c, "problem")?.unwrap_or_default(),
            clock_off_ms: (off.abs() > CLOCK_LIMIT_MS).then_some(off),
            percent: percent.min(100),
        })
    }

    pub fn connection(&self) -> Result<Connected> {
        let get = |k: &str| Ok::<_, Error>(text(&self.conn, k)?.unwrap_or_default());
        Ok(Connected {
            device: self.local("device_id")?.unwrap_or_default(),
            server: get("server")?,
            pin: get("pin")?,
            access_token: get("access_token")?,
            refresh_token: get("refresh_token")?,
            cursor: number(&self.conn, "cursor")?,
        })
    }

    pub fn put_tokens(&self, access: &str, refresh: &str) -> Result<()> {
        put(&self.conn, "access_token", access)?;
        put(&self.conn, "refresh_token", refresh)
    }

    /// Remembers why the last try failed. Empty: it worked.
    pub fn sync_problem(&self, code: &str) -> Result<()> {
        if code.is_empty() {
            put(&self.conn, "last_ok", self.env.now_ms())?;
        }
        put(&self.conn, "problem", code)
    }

    /// Ids of this business, for signing it up on a server.
    pub fn own_ids(&self) -> Result<(String, String, String, String)> {
        let c = self.context()?;
        Ok((c.org, c.user, c.device, c.series))
    }

    // ------------------------------------------------------------ pictures

    /// Pictures that this device knows by name but does not have yet.
    pub fn wanted_pictures(&self) -> Result<Vec<String>> {
        let sql =
            "SELECT sha256 FROM files WHERE length(content)=0 ORDER BY created_ms DESC LIMIT 500";
        let mut st = self.conn.prepare_cached(sql)?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps the content of a picture, if it is the one with this name.
    pub fn put_wanted_picture(&self, sha256: &str, content: &[u8]) -> Result<()> {
        let found: String = Sha256::digest(content)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if found != sha256 {
            return Err(Error::Invalid("picture"));
        }
        let sql = "UPDATE files SET content=?2 WHERE sha256=?1 AND length(content)=0";
        self.conn.execute(sql, params![sha256, content])?;
        Ok(())
    }

    // ------------------------------------------------------------ backups on the server

    /// A new backup goes to the server once a day, when the owner switched it on.
    pub fn server_backup(&self) -> Result<ServerBackup> {
        let c = &self.conn;
        let last = text(c, "backup_ms")?.and_then(|v| v.parse::<i64>().ok());
        let on = number(c, "backup_on")? == 1;
        let day = 86_400_000;
        Ok(ServerBackup {
            on,
            last_ms: last,
            due: on && last.is_none_or(|l| (self.env.now_ms() - l).abs() >= day),
        })
    }

    pub fn set_server_backup(&self, on: bool) -> Result<()> {
        if on && !self.backup_state()?.password_set {
            return Err(Error::Required("backup_password"));
        }
        if !self.access()?.has(Right::Settings) {
            return Err(Error::Invalid("right"));
        }
        put(&self.conn, "backup_on", i64::from(on))
    }

    pub fn server_backup_done(&self) -> Result<()> {
        put(&self.conn, "backup_ms", self.env.now_ms())
    }

    // ------------------------------------------------------------ first copy to the server

    fn frozen(&self) -> PathBuf {
        self.path.with_extension("sending")
    }

    /// Connects this business with a server. From now on every change is recorded; what was there
    /// before is sent from a frozen copy, so billing can go on.
    pub fn start_sending(&mut self, server: &str, pin: &str, s: &Session) -> Result<()> {
        let c = self.context()?;
        if c.linked {
            return Err(Error::AlreadySetUp);
        }
        // From now on it matters who works on which device.
        let sql = "UPDATE devices SET user_id=?2 WHERE id=?1";
        self.conn.execute(sql, [&c.device, &s.user])?;
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        std::fs::copy(&self.path, self.frozen())?;
        let tx = self.conn.transaction()?;
        for (k, v) in [
            ("linked", "1"),
            ("load", "sending"),
            ("server", server),
            ("pin", pin),
            ("user", &s.user),
            ("access_token", &s.access_token),
            ("refresh_token", &s.refresh_token),
        ] {
            put(&tx, k, v)?;
        }
        tx.commit()?;
        capture::prepare(&self.conn)?;
        self.ctx = load_context(&self.conn)?;
        Ok(())
    }

    /// The next rows of the first copy, or None when all are sent.
    pub fn next_part(&self) -> Result<Option<Part>> {
        let copy = open_file(&self.frozen(), &self.key)?;
        let mut at = number(&self.conn, "up_table")? as usize;
        while let Some(t) = TABLES.get(at) {
            let after = text(&self.conn, "up_after")?.unwrap_or_default();
            let rows = part_of(&copy, t, &after)?;
            if !rows.is_empty() {
                return Ok(Some(Part {
                    table: t.name.into(),
                    rows,
                }));
            }
            at += 1;
            put(&self.conn, "up_table", at)?;
            put(&self.conn, "up_after", "")?;
        }
        Ok(None)
    }

    pub fn part_sent(&self, part: &Part) -> Result<()> {
        let copy = open_file(&self.frozen(), &self.key)?;
        let t = table(&part.table).ok_or(Error::Invalid("table"))?;
        let Some(last) = part.rows.last() else {
            return Ok(());
        };
        put(&self.conn, "up_after", place_of(&copy, t, last)?)
    }

    /// The server has the whole first copy. `head` is its number of the last part.
    pub fn sending_done(&mut self, hello: &Hello) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM sync_state WHERE key IN ('load','up_table','up_after')",
            [],
        )?;
        put(&tx, "cursor", hello.head)?;
        put(&tx, "epoch", &hello.epoch)?;
        put(&tx, "view", &hello.view)?;
        tx.commit()?;
        let _ = std::fs::remove_file(self.frozen());
        Ok(())
    }

    // ------------------------------------------------------------ first copy from the server

    /// Joins a business that is on a server. The app has no business yet.
    pub fn start_loading(
        &mut self,
        server: &str,
        pin: &str,
        s: &Session,
        hello: &Hello,
    ) -> Result<()> {
        if self.ctx.is_some() || capture::is_linked(&self.conn)? {
            return Err(Error::AlreadySetUp);
        }
        let tx = self.conn.transaction()?;
        for (k, v) in [
            ("linked", "1"),
            ("load", "loading"),
            ("cursor", "0"),
            ("server", server),
            ("pin", pin),
            ("user", &s.user),
            ("epoch", &hello.epoch),
            ("view", &hello.view),
            ("access_token", &s.access_token),
            ("refresh_token", &s.refresh_token),
        ] {
            put(&tx, k, v)?;
        }
        put_setting(&tx, "device_id", &s.device)?;
        tx.commit()?;
        capture::prepare(&self.conn)
    }

    /// The person may see more or less than before, or the data has to be loaded again. Own bill
    /// numbers go on where they were.
    pub fn load_again(&mut self) -> Result<()> {
        let open = "SELECT count(*) FROM sync_outbox WHERE state IN ('waiting','refused')";
        if self.conn.query_row(open, [], |r| r.get::<_, i64>(0))? > 0 {
            return Err(Error::NotSent);
        }
        self.conn.execute_batch("PRAGMA foreign_keys=OFF")?;
        let done = (|| -> Result<()> {
            let tx = self.conn.transaction()?;
            crate::apply::without_guards(&tx, || {
                // Pictures stay: this phone may be the only one that has them.
                let tables = TABLES
                    .iter()
                    .rev()
                    .map(|t| t.name)
                    .filter(|t| *t != "files");
                for t in tables.chain([
                    "stock_balances",
                    "batch_balances",
                    "account_balances",
                    "cost_layers",
                    "reservations",
                    "sync_shadow",
                    "sync_inbox",
                    "sync_outbox",
                ]) {
                    tx.execute(&format!("DELETE FROM {t}"), [])?;
                }
                Ok(())
            })?;
            capture::forget(&tx)?;
            put(&tx, "load", "loading")?;
            put(&tx, "cursor", 0)?;
            tx.commit()?;
            Ok(())
        })();
        self.conn.execute_batch("PRAGMA foreign_keys=ON")?;
        self.ctx = load_context(&self.conn)?;
        done
    }

    // ------------------------------------------------------------ sending changes

    /// The next changes to send, oldest first.
    pub fn outbox(&self, max_bytes: usize) -> Result<Vec<Event>> {
        let mut st = self.conn.prepare_cached(
            "SELECT body_json FROM sync_outbox WHERE state='waiting' ORDER BY seq LIMIT 200",
        )?;
        let mut rows = st.query([])?;
        let (mut out, mut size) = (vec![], 0);
        while let Some(r) = rows.next()? {
            let body: String = r.get(0)?;
            size += body.len();
            if size > max_bytes && !out.is_empty() {
                break;
            }
            out.push(serde_json::from_str(&body)?);
        }
        Ok(out)
    }

    /// Changes that wait for the owner. Asked again now and then, to learn the answer.
    pub fn held(&self) -> Result<Vec<Event>> {
        let sql = "SELECT body_json FROM sync_outbox WHERE state='refused' AND reason='held' ORDER BY seq LIMIT 100";
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Notes what the server said about each event.
    pub fn acknowledge(&mut self, acks: &[Ack]) -> Result<()> {
        for a in acks {
            let state = match a.outcome {
                Outcome::Accepted | Outcome::Already => "sent",
                Outcome::Refused | Outcome::Held => "refused",
            };
            self.conn.execute(
                "UPDATE sync_outbox SET state=?2,server_seq=?3,reason=?4,detail=?5 WHERE event_id=?1 AND state<>'undone'",
                params![a.id, state, a.seq, a.reason, a.detail],
            )?;
            // The same step was done on another device: there is nothing left to decide here.
            if a.outcome == Outcome::Refused && a.reason == "already_done" {
                self.take_back(&a.id)?;
            }
        }
        self.conn.execute(
            "DELETE FROM sync_outbox WHERE state IN ('sent','undone') AND json_extract(body_json,'$.made_ms')<?1",
            [self.env.now_ms() - KEEP_SENT_MS],
        )?;
        Ok(())
    }

    /// Changes that need a person, oldest first.
    pub fn refused(&self) -> Result<Vec<RefusedRow>> {
        let mut st = self.conn.prepare(
            "SELECT body_json,reason,detail FROM sync_outbox WHERE state='refused' ORDER BY seq",
        )?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(body, reason, detail)| {
                let e: Event = serde_json::from_str(&body)?;
                Ok(RefusedRow {
                    title: bos_sync::title_of(&e.ops),
                    depending: self.depending(&e.id)?.len() as i64 - 1,
                    event_id: e.id,
                    kind: e.kind,
                    entity_id: e.entity_id,
                    made_ms: e.made_ms,
                    reason,
                    detail,
                })
            })
            .collect()
    }

    /// Sends a refused change again, with everything that depended on it.
    pub fn send_again(&mut self, event: &str) -> Result<()> {
        for id in self.depending(event)? {
            self.conn.execute(
                "UPDATE sync_outbox SET state='waiting',reason='',detail='' WHERE event_id=?1 AND state='refused'",
                [&id],
            )?;
        }
        Ok(())
    }

    /// This change and all later unsent ones that use a record it made, oldest first.
    fn depending(&self, event: &str) -> Result<Vec<String>> {
        let from: i64 = self
            .conn
            .query_row(
                "SELECT seq FROM sync_outbox WHERE event_id=?1",
                [event],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound("change"))?;
        let mut st = self.conn.prepare(
            "SELECT body_json FROM sync_outbox WHERE seq>=?1 AND state IN ('waiting','refused') ORDER BY seq",
        )?;
        let mut made: HashSet<String> = HashSet::new();
        let mut out = vec![];
        for body in st.query_map([from], |r| r.get::<_, String>(0))? {
            let e: Event = serde_json::from_str(&body?)?;
            let uses = e.ops.iter().any(|o| {
                let values = o.key.values().chain(o.new.iter().flat_map(|n| n.values()));
                values.filter_map(Value::as_str).any(|v| made.contains(v))
            });
            if e.id == event || uses {
                // Batches and the like may be made by several changes; they stay.
                let own = |o: &&Op| {
                    o.is_insert() && o.key.contains_key("id") && !SHARED.contains(&o.table.as_str())
                };
                made.extend(e.ops.iter().filter(own).map(Op::id));
                out.push(e.id);
            }
        }
        Ok(out)
    }

    /// Takes a refused change back on this device, as if it had never been made. The change log of
    /// the business says so.
    pub fn take_back(&mut self, event: &str) -> Result<()> {
        for id in self.depending(event)?.into_iter().rev() {
            let sql = "SELECT json_extract(body_json,'$.kind'),json_extract(body_json,'$.entity_id'),reason
                       FROM sync_outbox WHERE event_id=?1";
            let (kind, entity, reason): (String, String, String) =
                self.conn
                    .query_row(sql, [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            self.apply_with(Mode::Undo(id))?;
            self.action(|a| {
                let why = format!("{kind}: {reason}");
                a.record(
                    "change.taken_back",
                    &entity,
                    Change {
                        reason: &why,
                        ..Default::default()
                    },
                )
            })?;
        }
        self.ctx = load_context(&self.conn)?;
        // A change of another device may have waited for this.
        self.retry_received()
    }

    // ------------------------------------------------------------ receiving changes

    /// Compares what the server says about itself with what this device knows. True: load again.
    pub fn greet(&mut self, h: &Hello) -> Result<bool> {
        put(&self.conn, "clock_off", self.env.now_ms() - h.now_ms)?;
        put(&self.conn, "head", h.head)?;
        let known = text(&self.conn, "epoch")?.unwrap_or_default();
        let loading = text(&self.conn, "load")?.as_deref() == Some("loading");
        if known != h.epoch && loading {
            // The restored server may have other changes under the same numbers.
            self.load_again()?;
            put(&self.conn, "epoch", &h.epoch)?;
        } else if known != h.epoch || number(&self.conn, "cursor")? > h.head {
            // The server was restored from a backup and lost its newest changes. This device sends
            // its own once more; the server knows by their ids which ones it still has.
            let tx = self.conn.transaction()?;
            tx.execute("UPDATE sync_outbox SET state='waiting',server_seq=NULL WHERE state='sent' AND server_seq>?1", [h.head])?;
            put(&tx, "cursor", number(&tx, "cursor")?.min(h.head))?;
            put(&tx, "epoch", &h.epoch)?;
            tx.commit()?;
        }
        Ok(text(&self.conn, "view")?.unwrap_or_default() != h.view)
    }

    pub fn put_view(&self, view: &str) -> Result<()> {
        put(&self.conn, "view", view)
    }

    /// Applies changes of other devices. `next` is where to go on. A change that does not fit is
    /// set aside and does not stop the rest.
    pub fn receive(&mut self, events: &[Remote], next: i64, head: i64) -> Result<()> {
        put(&self.conn, "head", head)?;
        if text(&self.conn, "load")?.as_deref() == Some("loading") {
            return self.load(events, next, head);
        }
        for r in events {
            if let Err(e) = self.apply_with(Mode::Remote(r)) {
                self.conn.execute(
                    "INSERT OR REPLACE INTO sync_inbox VALUES (?1,?2,?3)",
                    params![r.seq, serde_json::to_string(&r.event)?, e.to_string()],
                )?;
                put(&self.conn, "cursor", r.seq)?;
            }
        }
        put(&self.conn, "cursor", next)?;
        self.ctx = load_context(&self.conn)?;
        Ok(())
    }

    /// Tries changes that were set aside once more.
    pub fn retry_received(&mut self) -> Result<()> {
        let list = {
            let mut st = self
                .conn
                .prepare("SELECT server_seq,body_json FROM sync_inbox ORDER BY server_seq")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (seq, body) in list {
            let cursor = number(&self.conn, "cursor")?;
            let done = self.apply_with(Mode::Remote(&Remote {
                seq,
                event: serde_json::from_str(&body)?,
            }));
            put(&self.conn, "cursor", cursor)?;
            if done.is_ok() {
                self.conn
                    .execute("DELETE FROM sync_inbox WHERE server_seq=?1", [seq])?;
            }
        }
        Ok(())
    }

    fn load(&mut self, events: &[Remote], next: i64, head: i64) -> Result<()> {
        self.apply_with(Mode::Load {
            events,
            next,
            last: next >= head,
        })?;
        if next >= head {
            self.ctx = load_context(&self.conn)?;
            if self.ctx.is_none() {
                return Err(Error::BadChange("no business".into()));
            }
            self.update_chart()?;
        }
        Ok(())
    }

    /// A stand-in while the business is not there yet.
    pub(crate) fn any_context(&self) -> Result<Context> {
        if let Some(c) = &self.ctx {
            return Ok(c.clone());
        }
        let none = String::new;
        Ok(Context {
            org: none(),
            branch: none(),
            registration: none(),
            warehouse: none(),
            device: none(),
            series: none(),
            user: none(),
            tz_offset_min: 330,
            access: Access::everything(),
            linked: true,
        })
    }
}

/// Records that several changes may create, or that others use after a change is taken back.
pub(crate) const SHARED: [&str; 3] = ["batches", "serials", "files"];

fn has_rowid(conn: &Connection, table: &str) -> Result<bool> {
    let sql = "SELECT wr=0 FROM pragma_table_list(?1) WHERE schema='main'";
    Ok(conn.query_row(sql, [table], |r| r.get(0))?)
}

/// Rows after a place, in the order in which they were written, so what they point to comes first.
fn part_of(copy: &Connection, t: &Table, after: &str) -> Result<Vec<Row>> {
    let all = columns(copy, t)?;
    let pairs: Vec<String> = all.iter().map(|c| format!("'{c}',{c}")).collect();
    let order = if has_rowid(copy, t.name)? {
        "rowid".to_string()
    } else {
        t.key.join(",")
    };
    let place: Vec<Value> = if after.is_empty() {
        vec![]
    } else {
        serde_json::from_str(after)?
    };
    let filter = if place.is_empty() {
        String::new()
    } else {
        format!("WHERE ({order}) > ({})", vec!["?"; place.len()].join(","))
    };
    let sql = format!(
        "SELECT json_object({}) FROM {} {filter} ORDER BY {order} LIMIT {PART_ROWS}",
        pairs.join(","),
        t.name
    );
    let mut st = copy.prepare(&sql)?;
    let rows = st.query_map(
        rusqlite::params_from_iter(place.iter().map(sql_value)),
        |r| r.get::<_, String>(0),
    )?;
    rows.map(|r| {
        let mut row: Row = serde_json::from_str(&r?)?;
        row.retain(|_, v| !v.is_null());
        Ok(row)
    })
    .collect()
}

fn place_of(copy: &Connection, t: &Table, row: &Row) -> Result<String> {
    let key: Vec<&Value> = t.key.iter().map(|k| &row[*k]).collect();
    if !has_rowid(copy, t.name)? {
        return Ok(json!(key).to_string());
    }
    let sql = format!("SELECT rowid FROM {} WHERE {}", t.name, where_key(t));
    let at: i64 = copy.query_row(
        &sql,
        rusqlite::params_from_iter(key.into_iter().map(sql_value)),
        |r| r.get(0),
    )?;
    Ok(json!([at]).to_string())
}

/// Remembers the server's value of a column that has an unsent change here.
pub(crate) fn shadow(
    conn: &Connection,
    table: &str,
    key: &str,
    column: &str,
    value: &Value,
) -> Result<()> {
    conn.prepare_cached("INSERT OR REPLACE INTO sync_shadow VALUES (?1,?2,?3,?4)")?
        .execute([table, key, column, &json!(value).to_string()])?;
    Ok(())
}

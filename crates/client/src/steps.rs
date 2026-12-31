//! What a device does with its server.
use crate::{Client, Fault, Result};
use bos_storage_sqlite::{LinkState, Store};
use bos_sync::wire::{Hello, Part, Pulled, Push, Pushed, Session};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::File;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Bytes of changes in one message.
const MESSAGE: usize = bos_sync::wire::MAX_PUSH;

/// A join code as text or QR: `BOS1|address|fingerprint|code`, or only the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Code {
    pub address: String,
    pub fingerprint: String,
    pub code: String,
}

impl Code {
    pub fn read(text: &str) -> Self {
        let text = text.trim();
        let parts: Vec<&str> = text.split('|').map(str::trim).collect();
        match parts[..] {
            ["BOS1", address, fingerprint, code] => Self {
                address: address.into(),
                fingerprint: fingerprint.into(),
                code: code.into(),
            },
            _ => Self {
                code: text.into(),
                ..Self::default()
            },
        }
    }

    pub fn write(&self) -> String {
        format!("BOS1|{}|{}|{}", self.address, self.fingerprint, self.code)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Person {
    pub login: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Invite {
    pub code: String,
    pub expires_ms: i64,
}

/// A change of a removed device or without the right for it, that waits for the owner.
#[derive(Debug, Clone, Deserialize)]
pub struct HeldRow {
    pub id: String,
    pub device: String,
    pub user: String,
    pub reason: String,
    pub kind: String,
    pub title: String,
    pub made_ms: i64,
    pub received_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupRow {
    pub id: String,
    pub device: String,
    pub made_ms: i64,
    pub size: i64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Space {
    pub pictures: i64,
    pub backups: i64,
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts the business of this device on a server. The first copy goes with the next [`sync`].
pub fn register(store: &Mutex<Store>, client: &Client, code: &Code, p: &Person) -> Result<()> {
    let (org, user, device, _) = lock(store).own_ids()?;
    if lock(store).sync_info()?.state != LinkState::Off {
        return Err(bos_storage_sqlite::Error::AlreadySetUp.into());
    }
    let body = json!({
        "code": code.code, "org": org, "user": user, "device": device, "login": p.login, "password": p.password,
    });
    let s: Session = client.post("/v1/register", "", &body)?;
    Ok(lock(store).start_sending(&code.address, &code.fingerprint, &s)?)
}

/// Joins a business on a server, with an invitation or, when the code is empty, by signing in.
/// The business is loaded with the next [`sync`].
pub fn join(
    store: &Mutex<Store>,
    client: &Client,
    code: &Code,
    p: &Person,
    device_name: &str,
) -> Result<()> {
    let (path, body) = if code.code.is_empty() {
        (
            "/v1/sign-in",
            json!({ "login": p.login, "password": p.password, "device_name": device_name }),
        )
    } else {
        let body = json!({
            "code": code.code, "login": p.login, "password": p.password, "device_name": device_name,
        });
        ("/v1/join", body)
    };
    let s: Session = client.post(path, "", &body)?;
    let hello: Hello = client.get("/v1/hello", &s.access_token)?;
    Ok(lock(store).start_loading(&code.address, &code.fingerprint, &s, &hello)?)
}

/// The sign-in of this phone ran out. It goes on as the same device with everything it has.
pub fn sign_in_again(store: &Mutex<Store>, client: &Client, p: &Person) -> Result<()> {
    let device = lock(store).connection()?.device;
    let body = json!({ "login": p.login, "password": p.password, "device": device });
    let s: Session = client.post("/v1/sign-in", "", &body)?;
    Ok(lock(store).put_tokens(&s.access_token, &s.refresh_token)?)
}

static RENEW: Mutex<()> = Mutex::new(());

/// Sends requests as the signed-in person, and renews the sign-in when it ran out.
pub struct Signed<'a> {
    store: &'a Mutex<Store>,
    client: &'a Client,
}

impl<'a> Signed<'a> {
    pub fn new(store: &'a Mutex<Store>, client: &'a Client) -> Self {
        Self { store, client }
    }

    fn run<T>(&self, mut ask: impl FnMut(&str) -> Result<T>) -> Result<T> {
        let c = lock(self.store).connection()?;
        match ask(&c.access_token) {
            Err(Fault::Server(code)) if code == "not_signed_in" => {}
            other => return other,
        }
        // Two requests must not use the same renewal: the server would take the second for a thief.
        let _one = RENEW.lock().unwrap_or_else(PoisonError::into_inner);
        let now = lock(self.store).connection()?;
        if now.access_token != c.access_token {
            return ask(&now.access_token);
        }
        let s: Session = self.client.post(
            "/v1/refresh",
            "",
            &json!({ "refresh_token": c.refresh_token }),
        )?;
        lock(self.store).put_tokens(&s.access_token, &s.refresh_token)?;
        ask(&s.access_token)
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.run(|t| self.client.get(path, t))
    }

    pub fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        self.run(|t| self.client.post(path, t, body))
    }

    pub fn invite(&self, user: &str) -> Result<Invite> {
        self.post("/v1/invites", &json!({ "user": user }))
    }

    pub fn held(&self) -> Result<Vec<HeldRow>> {
        self.get("/v1/held")
    }

    pub fn decide(&self, id: &str, accept: bool) -> Result<()> {
        self.post::<Value>(&format!("/v1/held/{id}"), &json!({ "accept": accept }))
            .map(|_| ())
    }

    /// Makes a locked backup and keeps it on the server. `work` is a place for the file meanwhile.
    pub fn send_backup(&self, work: &Path) -> Result<()> {
        let job = lock(self.store).backup_job()?;
        let sent = job.run(work).map_err(Fault::from).and_then(|_| {
            self.run(|t| {
                let file = File::open(work)?;
                self.client.send_file::<Value>("/v1/backups", t, &file)
            })
        });
        let _ = std::fs::remove_file(work);
        sent?;
        Ok(lock(self.store).server_backup_done()?)
    }

    /// Backups of all devices of the business, newest first.
    pub fn backups(&self) -> Result<Vec<BackupRow>> {
        self.get("/v1/backups")
    }

    /// Loads a backup into a file. It is opened with the backup password.
    pub fn get_backup(&self, id: &str, to: &Path) -> Result<()> {
        let done = self.run(|t| {
            let mut file = File::create(to)?;
            self.client
                .bytes(&format!("/v1/backups/{id}"), t, &mut file)?;
            Ok(file.sync_all()?)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(to);
        }
        done
    }

    /// Space that the business uses on the server.
    pub fn space(&self) -> Result<Space> {
        self.get("/v1/space")
    }

    pub fn sign_out(&self) -> Result<()> {
        self.post::<Value>("/v1/sign-out", &json!({})).map(|_| ())
    }

    pub fn change_password(&self, old: &str, new: &str) -> Result<()> {
        self.post::<Value>("/v1/password", &json!({ "old": old, "new": new }))
            .map(|_| ())
    }
}

/// Sends what waits and gets what is new. It may be cut anywhere: the next call goes on from there.
pub fn sync(store: &Mutex<Store>, client: &Client) -> Result<()> {
    let done = run(&Signed::new(store, client));
    let code = done.as_ref().err().map(Fault::code).unwrap_or_default();
    lock(store).sync_problem(&code)?;
    done
}

fn run(s: &Signed) -> Result<()> {
    // Not inside `match`: the store would stay locked in all its arms.
    let state = lock(s.store).sync_info()?.state;
    match state {
        LinkState::Off => return Ok(()),
        LinkState::Sending => send_first_copy(s)?,
        LinkState::Loading | LinkState::Ready => {}
    }
    let hello: Hello = s.get("/v1/hello")?;
    let again = lock(s.store).greet(&hello)?;
    push(s)?;
    if again && lock(s.store).sync_info()?.refused == 0 {
        let mut store = lock(s.store);
        store.load_again()?;
        store.put_view(&hello.view)?;
    }
    pull(s)?;
    // What was built on a change that the owner accepted just now.
    push(s)?;
    pictures(s)
}

/// Pictures travel on their own, after the records that name them.
fn pictures(s: &Signed) -> Result<()> {
    let skip = |r: Result<()>| match r {
        // The other device did not send it yet, or this person may not see it.
        Err(Fault::Server(_)) => Ok(()),
        other => other,
    };
    for name in s.get::<Vec<String>>("/v1/pictures")? {
        let content = lock(s.store).picture(&name)?;
        if let Some(content) = content {
            let path = format!("/v1/pictures/{name}");
            skip(s.run(|t| s.client.put(&path, t, &content)))?;
        }
    }
    let wanted = lock(s.store).wanted_pictures()?;
    for name in wanted {
        let get = || {
            let mut content = vec![];
            s.run(|t| {
                content.clear();
                s.client
                    .bytes(&format!("/v1/pictures/{name}"), t, &mut content)
            })?;
            Ok(lock(s.store).put_wanted_picture(&name, &content)?)
        };
        skip(get())?;
    }
    Ok(())
}

fn send_first_copy(s: &Signed) -> Result<()> {
    loop {
        let Some(part): Option<Part> = lock(s.store).next_part()? else {
            break;
        };
        s.post::<Value>("/v1/first/part", &part)?;
        lock(s.store).part_sent(&part)?;
    }
    let hello: Hello = s.post("/v1/first/done", &json!({}))?;
    Ok(lock(s.store).sending_done(&hello)?)
}

fn push(s: &Signed) -> Result<()> {
    // The owner may have decided about changes that wait on the server.
    let mut events = lock(s.store).held()?;
    if events.is_empty() {
        events = lock(s.store).outbox(MESSAGE)?;
    }
    while !events.is_empty() {
        let answer: Pushed = s.post("/v1/changes", &Push { events })?;
        if answer.acks.is_empty() {
            return Err(Fault::OtherServer);
        }
        lock(s.store).acknowledge(&answer.acks)?;
        events = lock(s.store).outbox(MESSAGE)?;
    }
    Ok(())
}

fn pull(s: &Signed) -> Result<()> {
    loop {
        let (after, loading) = {
            let store = lock(s.store);
            let loading = store.sync_info()?.state == LinkState::Loading;
            (store.connection()?.cursor, loading)
        };
        let p: Pulled = s.get(&format!("/v1/changes?after={after}&loading={loading}"))?;
        lock(s.store).receive(&p.events, p.next, p.head)?;
        if p.next >= p.head {
            return Ok(());
        }
        if p.next <= after {
            return Err(Fault::OtherServer);
        }
    }
}

//! A real server with its own certificate, real devices, and a line that can break.
#![allow(dead_code)]
#[path = "../../../storage_pg/tests/server/mod.rs"]
pub mod server;

use bos_client::{Client, Code, Fault, Person as Login, Signed, join, register, sync};
use bos_server::{Listener, Options, serve, tls};
use bos_storage_sqlite::*;
use server::common::world::World;
use server::common::{Shop, TestEnv, env, open, temp_db};
use server::{PASSWORD, Server};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};

pub struct Net {
    pub server: Server,
    pub rt: tokio::runtime::Runtime,
    pub address: SocketAddr,
    pub fingerprint: String,
}

impl Net {
    pub fn start() -> Self {
        Self::with(
            Options {
                tries_per_minute: 1000,
                ..Options::default()
            },
            None,
        )
    }

    /// `copy_of` starts with a copy of the database of another server, as from a backup.
    pub fn with(options: Options, copy_of: Option<&Server>) -> Self {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = temp_db().parent().unwrap().to_path_buf();
        let cert = tls::load_or_make(&dir).unwrap();
        // The second time the same certificate is read again.
        assert_eq!(
            tls::load_or_make(&dir).unwrap().fingerprint,
            cert.fingerprint
        );
        std::fs::remove_dir_all(dir).unwrap();
        let (server, address) = rt.block_on(async {
            let server = match copy_of {
                Some(s) => s.copy().await,
                None => Server::start().await,
            };
            let listener = Listener::bind("127.0.0.1:0", Some(cert.acceptor))
                .await
                .unwrap();
            let address = listener.address();
            let options = Options {
                certificate: Some(cert.der),
                ..options
            };
            tokio::spawn(serve(
                server.pg.clone(),
                options,
                listener,
                std::future::pending(),
            ));
            (server, address)
        });
        Self {
            server,
            rt,
            address,
            fingerprint: cert.fingerprint,
        }
    }

    pub fn code(&self, code: &str) -> Code {
        let text = format!("BOS1|https://{}|{}|{code}", self.address, self.fingerprint);
        Code::read(&text)
    }

    pub fn client(&self) -> Client {
        Client::new(&format!("https://{}", self.address), &self.fingerprint).unwrap()
    }

    pub fn setup_code(&self) -> Code {
        self.code(&self.rt.block_on(self.server.pg.new_setup_code()).unwrap())
    }

    /// Puts a shop on the server.
    pub fn first(&self, x: Shop, login: &str) -> Phone {
        let p = Phone::new(x, self.client());
        register(&p.store, &p.client, &self.setup_code(), &who(login)).unwrap();
        p.sync();
        p
    }

    /// Another device: `code` empty signs in, else it joins with the invitation.
    pub fn next(&self, first: &Phone, login: &str, code: &str, seed: u64) -> Phone {
        let (path, env) = (temp_db(), env(seed * 7919));
        env.now.store(first.now.load(SeqCst), SeqCst);
        let p = Phone::new(
            Shop {
                s: open(&path, &env),
                env,
                path,
            },
            self.client(),
        );
        join(
            &p.store,
            &p.client,
            &self.code(code),
            &who(login),
            "Next phone",
        )
        .unwrap();
        p.sync();
        assert!(p.s().business().unwrap().is_some());
        p
    }

    /// Adds a person and gives them a phone.
    pub fn staff(&self, owner: &Phone, name: &str, role: &str, seed: u64) -> Phone {
        let id = owner.s().new_id();
        let person = Person {
            id: id.clone(),
            name: name.into(),
            role: role.into(),
            scope: "all".into(),
            ..Default::default()
        };
        owner.s().save_person(&person).unwrap();
        owner.sync();
        let invite = owner.signed().invite(&id).unwrap();
        self.next(owner, &name.to_lowercase(), &invite.code, seed)
    }
}

pub fn who(login: &str) -> Login {
    Login {
        login: login.into(),
        password: PASSWORD.into(),
    }
}

/// A device of the shop with its store and its line to the server.
pub struct Phone {
    pub store: Mutex<Store>,
    pub client: Client,
    pub path: std::path::PathBuf,
    pub env: TestEnv,
    pub now: Arc<AtomicI64>,
}

impl Phone {
    pub fn new(x: Shop, client: Client) -> Self {
        let x = std::mem::ManuallyDrop::new(x);
        // The shop is taken apart; its folder is removed with the phone.
        let (s, path, env) = unsafe { (std::ptr::read(&x.s), x.path.clone(), x.env.clone()) };
        Self {
            store: Mutex::new(s),
            client,
            path,
            now: env.now.clone(),
            env,
        }
    }

    /// Somebody changes the database of the phone, as a changed app could. Then it starts again.
    pub fn tamper(&self, sql: &str) {
        self.raw().execute_batch(sql).unwrap();
        *self.s() = open(&self.path, &self.env);
    }

    pub fn s(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    pub fn signed(&self) -> Signed<'_> {
        Signed::new(&self.store, &self.client)
    }

    pub fn sync(&self) {
        sync(&self.store, &self.client).unwrap();
    }

    pub fn try_sync(&self) -> std::result::Result<(), Fault> {
        sync(&self.store, &self.client)
    }

    pub fn raw(&self) -> rusqlite::Connection {
        server::common::raw(&self.path)
    }

    pub fn questions(&self) -> Vec<String> {
        self.s()
            .questions()
            .unwrap()
            .into_iter()
            .map(|q| q.kind)
            .collect()
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Passes a connection on, but cuts it after some bytes in one direction. 0 lets all through.
pub struct BadLine {
    pub address: SocketAddr,
    pub cut_after: Arc<AtomicI64>,
    pub from_server: Arc<std::sync::atomic::AtomicBool>,
}

impl BadLine {
    pub fn to(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let line = Self {
            address,
            cut_after: Arc::default(),
            from_server: Arc::default(),
        };
        let (cut, from_server) = (line.cut_after.clone(), line.from_server.clone());
        std::thread::spawn(move || {
            for phone in listener.incoming() {
                let (Ok(phone), Ok(server)) = (phone, TcpStream::connect(server)) else {
                    continue;
                };
                let limit = match cut.load(SeqCst) {
                    0 => i64::MAX,
                    n => n,
                };
                let back = from_server.load(SeqCst);
                let pass = |mut from: TcpStream, mut to: TcpStream, mut left: i64| {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = from.read(&mut buf) {
                        let n = (n as i64).min(left) as usize;
                        if to.write_all(&buf[..n]).is_err() {
                            break;
                        }
                        left -= n as i64;
                        if left <= 0 {
                            break;
                        }
                    }
                    let _ = from.shutdown(std::net::Shutdown::Both);
                    let _ = to.shutdown(std::net::Shutdown::Both);
                };
                let (a, b) = (phone.try_clone().unwrap(), server.try_clone().unwrap());
                let (up, down) = if back {
                    (i64::MAX, limit)
                } else {
                    (limit, i64::MAX)
                };
                std::thread::spawn(move || pass(a, b, up));
                std::thread::spawn(move || pass(server, phone, down));
            }
        });
        line
    }
}

/// A world on a phone, for random work.
pub fn small_world(seed: u64, steps: usize) -> World {
    let mut w = World::new(seed, Costing::Average);
    for _ in 0..steps {
        let _ = w.step();
    }
    w
}

//! A real PostgreSQL for each test, and devices that sync with it.
#![allow(dead_code)]
#[path = "../../../storage_sqlite/tests/common/mod.rs"]
pub mod common;

use bos_storage_pg::{NewBusiness, Pg, Who};
use bos_storage_sqlite::{Env, LinkState};
use bos_sync::wire::{Ack, Outcome, Session};
use common::compare::{Dump, dump};
use common::world::World;
use common::{Shop, env, open, temp_db};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::SeqCst};

pub const PASSWORD: &str = "correct horse";

pub struct Server {
    pub pg: Pg,
    pub url: String,
    pub now: Arc<AtomicI64>,
    name: String,
}

fn admin_url() -> String {
    std::env::var("BOS_TEST_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://bos_test:bos_test@127.0.0.1:5432/postgres".into())
}

async fn admin(sql: &str) {
    let help = "these tests need PostgreSQL; see docs/DEVELOPMENT.md or set BOS_TEST_DATABASE_URL";
    let (client, connection) = tokio_postgres::connect(&admin_url(), tokio_postgres::NoTls)
        .await
        .expect(help);
    tokio::spawn(connection);
    client.batch_execute(sql).await.unwrap();
}

impl Server {
    pub async fn start() -> Self {
        let name = Self::new_name();
        admin(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")).await;
        admin(&format!("CREATE DATABASE {name}")).await;
        Self::on(name, Arc::new(AtomicI64::new(common::NOON))).await
    }

    /// A second server with the database as it is now, as after restoring a backup.
    pub async fn copy(&self) -> Self {
        let (name, old) = (Self::new_name(), &self.name);
        let end = format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='{old}' AND usename=current_user"
        );
        let copy = format!("CREATE DATABASE {name} TEMPLATE {old}");
        let (client, connection) = tokio_postgres::connect(&admin_url(), tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        for turn in 0.. {
            client.batch_execute(&end).await.unwrap();
            match client.batch_execute(&copy).await {
                Ok(()) => break,
                Err(e) => assert!(turn < 50, "{e}"),
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Self::on(name, self.now.clone()).await
    }

    fn new_name() -> String {
        static N: AtomicU64 = AtomicU64::new(0);
        format!("bos_t_{}_{}", std::process::id(), N.fetch_add(1, SeqCst))
    }

    async fn on(name: String, now: Arc<AtomicI64>) -> Self {
        let base = admin_url();
        let url = format!("{}/{name}", &base[..base.rfind('/').unwrap()]);
        let clock = now.clone();
        let pg = Pg::open_at(&url, Arc::new(move || clock.fetch_add(1, SeqCst)))
            .await
            .unwrap();
        Self { pg, url, now, name }
    }

    /// A connection that sees everything, past row-level security of the app role.
    pub async fn raw(&self) -> tokio_postgres::Client {
        let (client, connection) = tokio_postgres::connect(&self.url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        client
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let name = self.name.clone();
        let run = move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let sql = format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)");
            rt.block_on(async {
                let (client, connection) =
                    tokio_postgres::connect(&admin_url(), tokio_postgres::NoTls)
                        .await
                        .unwrap();
                tokio::spawn(connection);
                // PostgreSQL itself may just be cleaning up in there.
                for _ in 0..20 {
                    if client.batch_execute(&sql).await.is_ok() {
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            });
        };
        let _ = std::thread::spawn(run).join();
    }
}

pub struct Device {
    pub w: World,
    pub access: String,
    pub refresh: String,
}

pub fn session(d: &Shop) -> Session {
    let (org, user, device, _) = d.s.own_ids().unwrap();
    Session {
        org,
        user,
        device,
        ..Default::default()
    }
}

/// Puts the shop of this world on the server.
pub async fn first_device(server: &Server, mut w: World, login: &str) -> Device {
    let me = session(&w.x);
    let code = server.pg.new_setup_code().await.unwrap();
    let new = NewBusiness {
        code,
        org: me.org,
        user: me.user,
        device: me.device,
        login: login.into(),
        password: PASSWORD.into(),
    };
    let s = server.pg.register(&new).await.unwrap();
    assert!(s.empty);
    w.x.s.start_sending("https://test", "", &s).unwrap();
    let mut d = Device {
        w,
        access: s.access_token,
        refresh: s.refresh_token,
    };
    let who = d.who(server).await;
    while let Some(part) = d.w.x.s.next_part().unwrap() {
        server.pg.first_part(&who, &part).await.unwrap();
        // The answer was lost once: the same part goes again.
        server.pg.first_part(&who, &part).await.unwrap();
        d.w.x.s.part_sent(&part).unwrap();
    }
    server.pg.first_done(&who).await.unwrap();
    let hello = server.pg.hello(&who).await.unwrap();
    d.w.x.s.sending_done(&hello).unwrap();
    d.sync(server).await;
    d
}

/// Another device of the same shop. `as_user` joins with an invitation, None signs the owner in.
pub async fn next_device(
    server: &Server,
    first: &Device,
    login: &str,
    as_user: Option<&str>,
    seed: u64,
) -> Device {
    let s = match as_user {
        None => server.pg.sign_in(login, PASSWORD, "Second").await.unwrap(),
        Some(user) => {
            let invite = server
                .pg
                .invite(&first.who(server).await, user)
                .await
                .unwrap();
            server
                .pg
                .join(&invite.code, login, PASSWORD, "Staff phone")
                .await
                .unwrap()
        }
    };
    let (path, env) = (temp_db(), env(seed * 7919));
    env.now.store(first.w.x.env.now.load(SeqCst), SeqCst);
    let mut store = open(&path, &env);
    let who = server.pg.who(&s.access_token).await.unwrap();
    let hello = server.pg.hello(&who).await.unwrap();
    store.start_loading("https://test", "", &s, &hello).unwrap();
    let x = Shop {
        s: store,
        env,
        path,
    };
    let mut d = Device {
        w: first.w.beside(x, seed),
        access: s.access_token,
        refresh: s.refresh_token,
    };
    d.pull(server).await;
    assert!(d.w.x.s.business().unwrap().is_some());
    d
}

impl Device {
    pub async fn who(&self, server: &Server) -> Who {
        server.pg.who(&self.access).await.unwrap()
    }

    pub async fn renew(&mut self, server: &Server) {
        let s = server.pg.refresh(&self.refresh).await.unwrap();
        (self.access, self.refresh) = (s.access_token, s.refresh_token);
    }

    pub async fn push(&mut self, server: &Server) -> Vec<Ack> {
        let mut all = vec![];
        loop {
            let events = self.w.x.s.outbox(1 << 20).unwrap();
            if events.is_empty() {
                return all;
            }
            // Over the wire everything is text.
            let events = serde_json::from_str(&serde_json::to_string(&events).unwrap()).unwrap();
            let who = self.who(server).await;
            let acks = server.pg.push(&who, &events_of(events)).await.unwrap();
            self.w.x.s.acknowledge(&acks).unwrap();
            all.extend(acks);
        }
    }

    pub async fn pull(&mut self, server: &Server) {
        loop {
            let who = self.who(server).await;
            let after = self.w.x.s.connection().unwrap().cursor;
            let loading = self.w.x.s.sync_info().unwrap().state == LinkState::Loading;
            let p = server.pg.pull(&who, after, loading).await.unwrap();
            self.w.x.s.receive(&p.events, p.next, p.head).unwrap();
            if p.next >= p.head {
                return;
            }
        }
    }

    /// Sends and gets everything. Returns what the server refused.
    pub async fn sync(&mut self, server: &Server) -> Vec<Ack> {
        let mut acks = self.push(server).await;
        self.pull(server).await;
        // Something refused may go once a held one was accepted.
        acks.extend(self.push(server).await);
        acks.retain(|a| matches!(a.outcome, Outcome::Refused | Outcome::Held));
        acks
    }

    pub fn dump(&self) -> Dump {
        dump(&self.w.x.raw())
    }

    pub fn at(&self) -> i64 {
        self.w.x.env.now_ms()
    }
}

fn events_of(e: Vec<bos_sync::Event>) -> Vec<bos_sync::Event> {
    e
}

/// The server's tables hold the same rows as a device that may see everything.
pub async fn same_on_server(server: &Server, d: &Device) {
    let (raw, own) = (server.raw().await, d.w.x.raw());
    raw.batch_execute("SET ROLE bos_app").await.unwrap();
    let org = session(&d.w.x).org;
    raw.execute("SELECT set_config('app.org_id',$1,false)", &[&org])
        .await
        .unwrap();
    let mut names: Vec<(&str, Vec<&str>)> = bos_sync::tables::TABLES
        .iter()
        .map(|t| {
            (
                t.name,
                t.derived
                    .iter()
                    .copied()
                    .filter(|c| !c.ends_with("_paise"))
                    .collect(),
            )
        })
        .collect();
    names.extend([("stock_balances", vec![]), ("batch_balances", vec![])]);
    for (table, skip) in names {
        let mut st = own
            .prepare("SELECT name FROM pragma_table_xinfo(?1)")
            .unwrap();
        let all: Vec<String> = st
            .query_map([table], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let list: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|c| !skip.contains(c))
            .collect();
        let list = list.join(",");
        let sql = format!("SELECT json_array({list}) FROM {table}");
        let mut st = own.prepare(&sql).unwrap();
        let here = st
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap());
        let plain = |t: String| {
            serde_json::from_str::<serde_json::Value>(&t)
                .unwrap()
                .to_string()
        };
        let mut here: Vec<String> = here.map(plain).collect();
        let sql = format!("SELECT jsonb_build_array({list})::text FROM {table}");
        let rows = raw.query(&sql, &[]).await.unwrap();
        let mut there: Vec<String> = rows.iter().map(|r| plain(r.get(0))).collect();
        here.sort();
        there.sort();
        assert_eq!(here.len(), there.len(), "{table}");
        for (a, b) in here.iter().zip(&there) {
            assert_eq!(a, b, "{table}");
        }
    }
}

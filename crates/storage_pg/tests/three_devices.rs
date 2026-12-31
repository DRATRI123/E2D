//! Three devices and a real PostgreSQL: the scenarios of the spec for sync.
mod server;
use bos_storage_sqlite::*;
use server::common::compare::compare;
use server::common::world::World;
use server::*;
use std::collections::BTreeMap;

/// Everybody works offline at random, now and then one of them syncs. In the end all are equal.
async fn together(seed: u64, costing: Costing, rounds: usize) {
    let server = Server::start().await;
    let mut w = World::new(seed, costing);
    for _ in 0..200 {
        let _ = w.step();
    }
    let a = first_device(&server, w, "owner").await;
    let b = next_device(&server, &a, "owner", None, 2).await;
    let c = next_device(&server, &a, "owner", None, 3).await;
    let mut all = [a, b, c];
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    for round in 0..rounds {
        for d in &mut all {
            for _ in 0..12 {
                if let Err(e) = d.w.step() {
                    assert_ne!(e.code().0, "internal", "{e}");
                }
            }
        }
        for turn in 0..3 {
            let d = &mut all[(round + turn) % 3];
            for ack in d.sync(&server).await {
                *refused
                    .entry(format!("{} {}", ack.reason, ack.detail))
                    .or_default() += 1;
                // The person takes back what clashed.
                if d.w
                    .x
                    .s
                    .refused()
                    .unwrap()
                    .iter()
                    .any(|r| r.event_id == ack.id)
                {
                    d.w.x.s.take_back(&ack.id).unwrap();
                }
            }
        }
        if round % 5 == 4 || round + 1 == rounds {
            for d in &mut all {
                assert!(d.sync(&server).await.is_empty());
            }
            for d in &mut all {
                d.sync(&server).await;
                let info = d.w.x.s.sync_info().unwrap();
                let sql = "SELECT group_concat(problem||' '||substr(body_json,1,900),x'0a') FROM sync_inbox";
                let aside: Option<String> = d.w.x.raw().query_row(sql, [], |r| r.get(0)).unwrap();
                assert_eq!((info.waiting, info.refused), (0, 0), "{info:?} {aside:?}");
            }
            let first = all[0].dump();
            for d in &all[1..] {
                compare(&first, &d.dump(), &[]);
            }
        }
    }
    same_on_server(&server, &all[0]).await;
    println!("refused: {refused:?}");
    let kinds: BTreeMap<String, i64> = {
        let c = all[0].w.x.raw();
        let mut st = c
            .prepare("SELECT kind,count(*) FROM attention GROUP BY kind")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    println!("questions: {kinds:?}");
    let numbers = "SELECT count(*)-count(DISTINCT number||fy||gst_registration_id) FROM documents";
    let double: i64 = all[0]
        .w
        .x
        .raw()
        .query_row(numbers, [], |r| r.get(0))
        .unwrap();
    assert_eq!(double, 0);
}

/// The server's tables hold the same rows as a device that may see everything.
async fn same_on_server(server: &Server, d: &Device) {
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

fn seed(usual: u64) -> u64 {
    std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(usual)
}

#[tokio::test(flavor = "multi_thread")]
async fn three_devices_end_up_equal_average_cost() {
    together(seed(41), Costing::Average, 15).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn three_devices_end_up_equal_first_in_first_out() {
    together(seed(42), Costing::Fifo, 15).await;
}

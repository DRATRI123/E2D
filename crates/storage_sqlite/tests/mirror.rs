//! A second device that gets only the recorded changes must end up with the same business.
mod common;
use bos_storage_sqlite::*;
use bos_sync::tables::{NOT_SENT, TABLES};
use bos_sync::wire::{Hello, Remote, Session};
use bos_sync::{Event, Op, Row};
use common::world::World;
use common::*;
use rusqlite::Connection;
use std::collections::BTreeMap;

/// Every row of every table that all devices share, and the totals.
fn dump(c: &Connection) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let totals = [
        (
            "stock_balances",
            "warehouse_id,product_id,qty_e3,value_paise",
            "qty_e3<>0 OR value_paise<>0",
        ),
        (
            "batch_balances",
            "warehouse_id,batch_id,qty_e3",
            "qty_e3<>0",
        ),
        (
            "account_balances",
            "account_id,balance_paise",
            "balance_paise<>0",
        ),
        ("reservations", "item_id,product_id,qty_e3", "1"),
        (
            "cost_layers",
            "warehouse_id,product_id,sum(qty_e3),sum(value_paise)",
            "1 GROUP BY warehouse_id,product_id",
        ),
    ];
    let mut read = |name: &str, columns: &str, filter: &str| {
        let mut st = c
            .prepare(&format!(
                "SELECT json_array({columns}) FROM {name} WHERE {filter}"
            ))
            .unwrap();
        let mut rows: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        rows.sort();
        out.insert(name.to_string(), rows);
    };
    for t in TABLES {
        let mut st = c
            .prepare("SELECT name FROM pragma_table_xinfo(?1)")
            .unwrap();
        let all: Vec<String> = st
            .query_map([t.name], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        // Derived columns count too, apart from the copies in the change log.
        let used: Vec<String> = all
            .into_iter()
            .filter(|c| !["before_json", "after_json", "content"].contains(&c.as_str()))
            .collect();
        read(t.name, &used.join(","), "1");
    }
    for (name, columns, filter) in totals {
        read(name, columns, filter);
    }
    out
}

fn compare(a: &BTreeMap<String, Vec<String>>, b: &BTreeMap<String, Vec<String>>, skip: &[&str]) {
    for (name, rows) in a.iter().filter(|(n, _)| !skip.contains(&n.as_str())) {
        let other = &b[name];
        if rows != other {
            let only = |x: &Vec<String>, y: &Vec<String>| {
                x.iter()
                    .filter(|r| !y.contains(r))
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            panic!(
                "{name}: {} and {} rows\n here {:#?}\nthere {:#?}",
                rows.len(),
                other.len(),
                only(rows, other),
                only(other, rows)
            );
        }
    }
}

fn session(s: &Store) -> Session {
    let (org, user, device, _) = s.own_ids().unwrap();
    Session {
        org,
        user,
        device,
        ..Default::default()
    }
}

/// The first copy, as the server would hand it to a new device.
fn first_copy(s: &Store) -> Vec<Remote> {
    let mut out = vec![];
    while let Some(part) = s.next_part().unwrap() {
        s.part_sent(&part).unwrap();
        let t = bos_sync::tables::table(&part.table).unwrap();
        let op = |row: &Row| Op {
            table: part.table.clone(),
            key: t
                .key
                .iter()
                .map(|k| (k.to_string(), row[*k].clone()))
                .collect(),
            old: None,
            new: Some(row.clone()),
        };
        let event = Event {
            id: format!("part-{}", out.len()),
            schema: 1,
            device: String::new(),
            user: String::new(),
            base: 0,
            made_ms: 0,
            kind: "first_copy".into(),
            entity_id: String::new(),
            reason: String::new(),
            ops: part.rows.iter().map(op).collect(),
        };
        out.push(Remote {
            seq: out.len() as i64 + 1,
            event,
        });
    }
    out
}

fn mirror(seed: u64, costing: Costing) {
    let mut w = World::new(seed, costing);
    for _ in 0..600 {
        let _ = w.step();
    }
    let me = session(&w.x.s);
    w.x.s.start_sending("https://x", "", &me).unwrap();
    // Work goes on while the first copy is on its way.
    for _ in 0..20 {
        let _ = w.step();
    }
    let parts = first_copy(&w.x.s);
    let head = parts.len() as i64;
    let hello = Hello {
        epoch: "e".into(),
        head,
        ..Default::default()
    };
    w.x.s.sending_done(&hello).unwrap();

    let (path, env) = (temp_db(), env(seed + 1));
    let mut other = open(&path, &env);
    other.start_loading("https://x", "", &me, &hello).unwrap();
    assert!(other.business().unwrap().is_none());
    for (i, p) in parts.iter().enumerate() {
        assert_eq!(other.sync_info().unwrap().state, LinkState::Loading);
        // The app may be killed between two parts, and a part may come twice.
        if i % 7 == 3 {
            other
                .receive(std::slice::from_ref(p), i as i64, head)
                .unwrap();
            drop(other);
            other = open(&path, &env);
        }
        other.receive(std::slice::from_ref(p), p.seq, head).unwrap();
    }
    assert_eq!(other.sync_info().unwrap().state, LinkState::Ready);
    assert_eq!(other.check_data().unwrap(), []);

    let mut seq = head;
    for round in 0..12 {
        for _ in 0..if round == 0 { 0 } else { 100 } {
            if let Err(e) = w.step() {
                assert_ne!(e.code().0, "internal", "{e}");
            }
        }
        loop {
            let events = w.x.s.outbox(1 << 20).unwrap();
            if events.is_empty() {
                break;
            }
            let mut acks = vec![];
            for event in events {
                seq += 1;
                let r = Remote { seq, event };
                other.receive(std::slice::from_ref(&r), seq, seq).unwrap();
                if seq % 3 == 0 {
                    other.receive(std::slice::from_ref(&r), seq, seq).unwrap();
                    // The device that made it hears of it as well.
                    w.x.s.receive(std::slice::from_ref(&r), seq, seq).unwrap();
                }
                acks.push(bos_sync::wire::Ack {
                    id: r.event.id.clone(),
                    outcome: bos_sync::wire::Outcome::Accepted,
                    seq,
                    reason: String::new(),
                    detail: String::new(),
                });
            }
            w.x.s.acknowledge(&acks).unwrap();
        }
        assert_eq!(
            other.sync_info().unwrap().refused,
            0,
            "a change could not be applied"
        );
        compare(&dump(&w.x.raw()), &dump(&raw(&path)), &[]);
        assert_eq!(other.check_data().unwrap(), []);
    }
    let triggers = "SELECT count(*) FROM sqlite_master WHERE type='trigger'";
    let count = |c: Connection| c.query_row(triggers, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(raw(&path)), count(shop("regular").raw()));
    assert!(raw(&path).execute("DELETE FROM documents", []).is_err());
}

#[test]
fn a_second_device_has_the_same_business_average_cost() {
    mirror(5, Costing::Average);
}

#[test]
fn a_second_device_has_the_same_business_first_in_first_out() {
    mirror(6, Costing::Fifo);
}

#[test]
fn every_table_has_a_rule() {
    let x = shop("regular");
    let c = x.raw();
    let mut st = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap();
    for name in st
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|r| r.unwrap())
    {
        let sent = bos_sync::tables::table(&name).is_some();
        assert_ne!(
            sent,
            NOT_SENT.contains(&name.as_str()),
            "{name} needs exactly one rule"
        );
    }
    // Keys and columns named in the rules exist, and what a row points to is written before it.
    for (at, t) in TABLES.iter().enumerate() {
        let list = |sql: &str| -> Vec<String> {
            let mut st = c.prepare(sql).unwrap();
            st.query_map([t.name], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        let all = list("SELECT name FROM pragma_table_xinfo(?1)");
        assert_eq!(
            list("SELECT name FROM pragma_table_xinfo(?1) WHERE pk>0 ORDER BY pk"),
            t.key,
            "{}",
            t.name
        );
        for column in t
            .once
            .iter()
            .chain(t.latest)
            .chain(t.server_wins)
            .chain(t.derived)
        {
            assert!(all.contains(&column.to_string()), "{}.{column}", t.name);
        }
        for parent in list("SELECT DISTINCT \"table\" FROM pragma_foreign_key_list(?1)") {
            let place = TABLES.iter().position(|p| p.name == parent);
            assert!(
                place.is_none_or(|p| p <= at),
                "{} points to {parent}",
                t.name
            );
        }
    }
}

/// Taking back the last change gives exactly the state from before it.
#[test]
fn a_change_can_be_taken_back_completely() {
    for costing in [Costing::Average, Costing::Fifo] {
        let mut w = World::new(9, costing);
        let me = session(&w.x.s);
        w.x.s.start_sending("https://x", "", &me).unwrap();
        for _ in 0..200 {
            let _ = w.step();
        }
        let mut tried = 0;
        for _ in 0..250 {
            let before = dump(&w.x.raw());
            let newest = |w: &World, filter: &str| -> Option<(i64, String)> {
                let sql = format!(
                    "SELECT seq,event_id FROM sync_outbox WHERE {filter} ORDER BY seq DESC LIMIT 1"
                );
                w.x.raw()
                    .query_row(&sql, [], |r| Ok((r.get(0)?, r.get(1)?)))
                    .ok()
            };
            let start = newest(&w, "1").unwrap().0;
            let known = w.known();
            if w.step().is_err() && newest(&w, "1").unwrap().0 == start {
                continue;
            }
            // One step of the random shop may be several changes.
            while let Some((_, id)) = newest(&w, &format!("seq>{start} AND state='waiting'")) {
                w.x.s.take_back(&id).unwrap();
            }
            w.forget(known);
            // A batch or serial number that was typed stays known, without stock.
            compare(
                &before,
                &dump(&w.x.raw()),
                &["audit_logs", "batches", "serials", "files"],
            );
            assert_eq!(w.x.s.check_data().unwrap(), []);
            tried += 1;
            let _ = w.step();
        }
        assert!(tried > 60, "{tried}");
    }
}

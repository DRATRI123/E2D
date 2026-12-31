//! Changes that come twice, late or at the same moment, and the cost of goods for devices that do
//! not know it.
mod server;
use bos_storage_sqlite::*;
use bos_sync::access::COST_CODES;
use bos_sync::wire::Outcome;
use bos_sync::{Event, Op, fixed_id};
use serde_json::{Value, json};
use server::common::world::World;
use server::*;
use std::collections::{BTreeMap, HashMap, HashSet};

fn seed(usual: u64) -> u64 {
    std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(usual)
}

async fn device_with_work(server: &Server, seed: u64, costing: Costing) -> (Device, Vec<Event>) {
    let mut w = World::new(seed, costing);
    for _ in 0..80 {
        let _ = w.step();
    }
    let mut d = first_device(server, w, "owner").await;
    for _ in 0..150 {
        let _ = d.w.step();
    }
    let events = d.w.x.s.outbox(1 << 30).unwrap();
    assert!(events.len() > 80);
    (d, events)
}

/// Any mix of repeated changes, in any packing and from several connections at the same moment,
/// gives the same result as sending each of them once.
#[tokio::test(flavor = "multi_thread")]
async fn repeated_changes_count_once() {
    let server = Server::start().await;
    let mut n = seed(5);
    let mut random = move |below: usize| {
        n ^= n << 13;
        n ^= n >> 7;
        n ^= n << 17;
        (n % below as u64) as usize
    };
    let (mut d, events) = device_with_work(&server, seed(5), Costing::Average).await;
    let who = d.who(&server).await;
    let (mut done, mut taken) = (0, HashSet::new());
    let mut count = |acks: Vec<bos_sync::wire::Ack>| {
        for a in acks {
            match a.outcome {
                Outcome::Accepted => assert!(taken.insert(a.id.clone()), "{} counted twice", a.id),
                Outcome::Already => assert!(a.seq > 0),
                _ => panic!("{a:?}"),
            }
        }
    };
    while done < events.len() {
        let next = (done + 1 + random(9)).min(events.len());
        // Old ones, the new ones, and old ones again, in one message.
        let mut message: Vec<Event> = vec![];
        for _ in 0..random(4) {
            message.push(events[random(next)].clone());
        }
        message.retain(|e| events[..done].contains(e));
        message.extend(events[done..next].iter().cloned());
        for _ in 0..random(4) {
            message.push(events[random(next)].clone());
        }
        let (a, b, c) = tokio::join!(
            server.pg.push(&who, &message),
            server.pg.push(&who, &message),
            server.pg.push(&who, &events[..done.min(5)]),
        );
        for acks in [a, b, c] {
            count(acks.unwrap());
        }
        done = next;
    }
    assert_eq!(taken.len(), events.len());
    assert!(d.sync(&server).await.is_empty());
    same_on_server(&server, &d).await;
}

/// What a phone without the right to see costs would have sent instead.
type Names = HashMap<String, String>;

fn without_cost(e: &Event, accounts: &Names, papers: &Names) -> Event {
    let mut e = e.clone();
    // Bills, challans and returns of customers: made, cancelled or closed now.
    let sale = e.ops.iter().any(|o| {
        let id = match o.table.as_str() {
            "documents" | "document_status" => o.id(),
            _ => return false,
        };
        papers.get(&id).is_some_and(|t| {
            [
                "tax_invoice",
                "bill_of_supply",
                "credit_note",
                "delivery_challan",
            ]
            .contains(&t.as_str())
        })
    });
    if !sale {
        return e;
    }
    e.blind = true;
    let costs: HashSet<String> = e
        .ops
        .iter()
        .filter(|o| o.table == "journal_lines")
        .filter(|o| COST_CODES.contains(&accounts[o.text("account_id").unwrap()].as_str()))
        .filter_map(|o| o.text("entry_id").map(String::from))
        .collect();
    e.ops.retain(|o| match o.table.as_str() {
        "journal_entries" => !costs.contains(&o.id()),
        "journal_lines" => !costs.contains(o.text("entry_id").unwrap()),
        _ => true,
    });
    for o in &mut e.ops {
        let column = match o.table.as_str() {
            "inventory_movements" => "value_paise",
            "document_items" => "cost_paise",
            _ => continue,
        };
        let new = o.new.as_mut().unwrap();
        new.insert(column.into(), json!(0));
        if let Some(Value::String(parts)) = new.get_mut("parts_json") {
            let mut list: Vec<Value> = serde_json::from_str(parts).unwrap();
            for p in &mut list {
                p["cost"] = json!(0);
            }
            *parts = json!(list).to_string();
        }
    }
    e
}

/// The server values the sales of such a phone exactly as an owner's phone does it.
async fn the_server_knows_the_cost(seed: u64, costing: Costing) {
    let server = Server::start().await;
    let (mut d, events) = device_with_work(&server, seed, costing).await;
    let own = d.w.x.raw();
    let names = |sql: &str| -> Names {
        let mut st = own.prepare(sql).unwrap();
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let accounts = names("SELECT id,code FROM accounts");
    let papers = names("SELECT id,doc_type FROM documents");
    let who = d.who(&server).await;
    let raw = server.raw().await;
    raw.execute("SELECT set_config('app.org_id',$1,false)", &[&who.org])
        .await
        .unwrap();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for e in &events {
        let sent = without_cost(e, &accounts, &papers);
        if sent.blind {
            *kinds.entry(e.kind.clone()).or_default() += 1;
        }
        let ack = server
            .pg
            .push(&who, std::slice::from_ref(&sent))
            .await
            .unwrap()
            .remove(0);
        assert_eq!(ack.outcome, Outcome::Accepted, "{} {ack:?}", e.kind);
        for (table, column) in [
            ("inventory_movements", "value_paise"),
            ("document_items", "cost_paise"),
        ] {
            let list = e
                .ops
                .iter()
                .filter(|o: &&Op| o.table == table && o.is_insert());
            let (mut here, mut there) = (vec![], vec![]);
            for o in list {
                let sql = format!("SELECT {column} FROM {table} WHERE id=$1");
                there.push(
                    raw.query_one(&sql, &[&o.id()])
                        .await
                        .unwrap()
                        .get::<_, i64>(0),
                );
                here.push(o.number(column).unwrap());
            }
            assert_eq!(there, here, "{} {table}", e.kind);
        }
        // The books, account by account, for everything that this change posted.
        let mut here: BTreeMap<&str, i64> = BTreeMap::new();
        for o in e.ops.iter().filter(|o| o.table == "journal_lines") {
            let code = accounts[o.text("account_id").unwrap()].as_str();
            *here.entry(code).or_default() +=
                o.number("debit_paise").unwrap() - o.number("credit_paise").unwrap();
        }
        here.retain(|_, v| *v != 0);
        let mut entries: Vec<String> = vec![];
        for o in &e.ops {
            match o.table.as_str() {
                "journal_entries" => entries.push(o.id()),
                "documents" => entries.push(fixed_id(&["cost", &e.id, "document", &o.id()])),
                "document_status" => {
                    for kind in ["document_cancel", "document_close"] {
                        entries.push(fixed_id(&["cost", &e.id, kind, &o.id()]));
                    }
                }
                _ => {}
            }
        }
        let sql = "SELECT a.code,sum(l.debit_paise-l.credit_paise)::bigint FROM journal_lines l JOIN accounts a ON a.id=l.account_id
                   WHERE l.entry_id=ANY($1) GROUP BY 1 HAVING sum(l.debit_paise-l.credit_paise)<>0";
        let rows = raw.query(sql, &[&entries]).await.unwrap();
        let there: BTreeMap<String, i64> = rows.iter().map(|r| (r.get(0), r.get(1))).collect();
        let here: BTreeMap<String, i64> = here.into_iter().map(|(k, v)| (k.into(), v)).collect();
        assert_eq!(there, here, "{}", e.kind);
    }
    let left: String = raw
        .query_one("SELECT coalesce(json_agg(q ORDER BY 1,2)::text,'') FROM (SELECT product_id,warehouse_id,qty_e3,value_paise FROM stock_balances WHERE qty_e3<>0 OR value_paise<>0) q", &[])
        .await
        .unwrap()
        .get(0);
    let here: i64 = own
        .query_row(
            "SELECT count(*) FROM stock_balances WHERE qty_e3<>0 OR value_paise<>0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let list: Vec<Value> = serde_json::from_str(&left).unwrap();
    assert_eq!(list.len() as i64, here);
    for v in list {
        let sql =
            "SELECT qty_e3,value_paise FROM stock_balances WHERE product_id=?1 AND warehouse_id=?2";
        let ids = [
            v["product_id"].as_str().unwrap(),
            v["warehouse_id"].as_str().unwrap(),
        ];
        let b: (i64, i64) = own
            .query_row(sql, ids, |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(
            (
                v["qty_e3"].as_i64().unwrap(),
                v["value_paise"].as_i64().unwrap()
            ),
            b
        );
    }
    println!("valued: {kinds:?}");
    d.renew(&server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cost_is_worked_out_average() {
    the_server_knows_the_cost(seed(8), Costing::Average).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cost_is_worked_out_first_in_first_out() {
    the_server_knows_the_cost(seed(9), Costing::Fifo).await;
}

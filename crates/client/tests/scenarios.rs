//! The scenarios of the spec for several devices, over a real network with a real server.
mod net;
use bos_client::Fault;
use bos_storage_sqlite::*;
use net::server::common::compare::{compare, dump};
use net::server::common::*;
use net::*;
use std::sync::atomic::Ordering::SeqCst;

fn pay_bill(p: &Phone, product: &str, party: Option<&str>, rupees: i64) -> BillRow {
    let mut s = p.s();
    let bill = BillInput {
        id: s.new_id(),
        party_id: party.map(String::from),
        lines: vec![BillLineInput {
            product_id: product.into(),
            qty_e3: 1000,
            unit_price_e4: rupees * 10_000,
            ..Default::default()
        }],
        payments: vec![cash(&s, rupees)],
        ..Default::default()
    };
    s.finalize_bill(&bill).unwrap().row
}

/// 8: Two offline devices make bills; no duplicate numbers after sync.
#[test]
fn two_offline_devices_never_make_the_same_number() {
    let net = Net::start();
    let mut x = shop("unregistered");
    let p = x.product("Soap", 100, 60, 1000, "EXEMPT");
    let a = net.first(x, "asha");
    let b = net.next(&a, "asha", "", 2);
    let c = net.staff(&a, "Ravi", "cashier", 3);
    let mut numbers = vec![];
    for _ in 0..25 {
        for d in [&a, &b, &c] {
            numbers.push(pay_bill(d, &p, None, 100).number);
        }
    }
    for d in [&b, &a, &c, &b, &a] {
        d.sync();
    }
    let all = numbers.len();
    numbers.sort();
    numbers.dedup();
    assert_eq!(numbers.len(), all);
    for d in [&a, &b, &c] {
        let sql = "SELECT count(DISTINCT number) FROM documents WHERE doc_type='bill_of_supply'";
        let known: i64 = d.raw().query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(known as usize, all);
        assert_eq!(d.s().product(&p).unwrap().stock_e3, 925_000);
        assert_eq!(d.s().check_data().unwrap(), []);
    }
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
}

/// 9: Two offline devices sell the last item; both bills kept, exception shown.
#[test]
fn the_last_piece_is_sold_twice() {
    let net = Net::start();
    let mut x = shop("unregistered");
    let p = x.product("Lamp", 100, 60, 1, "EXEMPT");
    let a = net.first(x, "asha");
    let b = net.next(&a, "asha", "", 2);
    let (one, two) = (pay_bill(&a, &p, None, 100), pay_bill(&b, &p, None, 100));
    a.sync();
    b.sync();
    a.sync();
    for d in [&a, &b] {
        for bill in [&one, &two] {
            assert_eq!(d.s().bill(&bill.id).unwrap().row.number, bill.number);
        }
        assert_eq!(d.s().product(&p).unwrap().stock_e3, -1000);
        let q = d.s().questions().unwrap();
        assert_eq!(
            (q.len(), q[0].kind.as_str(), q[0].title.as_str()),
            (1, "stock_below_zero", "Lamp")
        );
        assert_eq!(d.s().sync_info().unwrap().questions, 1);
    }
    // One of them clears it, and it is gone for all.
    let id = a.s().questions().unwrap()[0].id.clone();
    a.s().answer_question(&id, false).unwrap();
    a.sync();
    b.sync();
    assert_eq!(b.questions(), Vec::<String>::new());
}

/// 10: Two people edit the same customer.
#[test]
fn two_people_edit_the_same_customer() {
    let net = Net::start();
    let mut x = shop("unregistered");
    let id = x.party("Meena", Some("24"));
    let a = net.first(x, "asha");
    let b = net.next(&a, "asha", "", 2);
    let change = |d: &Phone, f: fn(&mut PartyInput)| {
        let mut p = d.s().party(&id).unwrap().party;
        f(&mut p);
        d.s().save_party(&p).unwrap();
    };
    // Different fields: both stay.
    change(&a, |p| p.phone = "9825012345".into());
    change(&b, |p| p.address = "Paldi".into());
    for d in [&a, &b, &a] {
        d.sync();
    }
    for d in [&a, &b] {
        let p = d.s().party(&id).unwrap().party;
        assert_eq!(
            (p.phone.as_str(), p.address.as_str()),
            ("9825012345", "Paldi")
        );
        assert!(d.questions().is_empty());
    }
    // The same field: both values are kept and somebody chooses.
    change(&a, |p| p.name = "Meena Shah".into());
    change(&b, |p| p.name = "Meena Patel".into());
    for d in [&a, &b, &a] {
        d.sync();
    }
    for d in [&a, &b] {
        assert_eq!(d.s().party(&id).unwrap().party.name, "Meena Shah");
        let q = d.s().questions().unwrap();
        assert_eq!(
            (
                q[0].kind.as_str(),
                q[0].field.as_str(),
                q[0].kept.as_str(),
                q[0].other.as_str()
            ),
            ("two_values", "name", "Meena Shah", "Meena Patel")
        );
    }
    let q = b.s().questions().unwrap()[0].id.clone();
    b.s().answer_question(&q, true).unwrap();
    b.sync();
    a.sync();
    for d in [&a, &b] {
        assert_eq!(d.s().party(&id).unwrap().party.name, "Meena Patel");
        assert_eq!(
            d.s()
                .parties(Side::Customer, "patel", None, 9)
                .unwrap()
                .len(),
            1
        );
        assert!(d.questions().is_empty());
    }
}

/// 11: Sync is cut in the middle, then resumes; nothing lost or doubled. The line breaks after
/// more and more bytes, in both directions, during the first copy, joining and daily work.
#[test]
fn a_broken_line_loses_and_doubles_nothing() {
    let net = Net::start();
    let line = BadLine::to(net.address);
    let far =
        || bos_client::Client::new(&format!("https://{}", line.address), &net.fingerprint).unwrap();
    let mut cuts = 0;
    let mut until_done = |p: &Phone, step: i64| {
        for n in 1.. {
            line.cut_after.store(1500 + n * step, SeqCst);
            line.from_server.store(n % 2 == 0, SeqCst);
            // A new connection for each try, as after a dead spot.
            let client = match bos_client::Client::new(
                &format!("https://{}", line.address),
                &net.fingerprint,
            ) {
                Ok(c) => c,
                Err(e) => {
                    assert_eq!(e.code(), "offline");
                    continue;
                }
            };
            match bos_client::sync(&p.store, &client) {
                Ok(()) => break,
                Err(e) => {
                    assert!(matches!(e, Fault::Offline), "{e:?}");
                    cuts += 1;
                }
            }
            assert!(n < 2000, "it never gets through");
        }
        line.cut_after.store(0, SeqCst);
    };
    let mut w = small_world(7, 150);
    // The random work may have ended in another storeroom.
    let main =
        w.x.raw()
            .query_row("SELECT min(id) FROM warehouses", [], |r| {
                r.get::<_, String>(0)
            });
    w.x.s.switch_warehouse(&main.unwrap()).unwrap();
    let p = w.x.product("Matches", 60, 40, 5000, "EXEMPT");
    let a = Phone::new(shop_of(w), far());
    bos_client::register(&a.store, &a.client, &net.setup_code(), &who("asha")).unwrap();
    until_done(&a, 700);
    let path = temp_db();
    let e = env(99);
    e.now.store(a.now.load(SeqCst), SeqCst);
    let b = Phone::new(
        Shop {
            s: open(&path, &e),
            env: e,
            path,
        },
        far(),
    );
    bos_client::join(&b.store, &b.client, &net.code(""), &who("asha"), "B").unwrap();
    until_done(&b, 700);
    // The first device learns of the second one.
    until_done(&a, 700);
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    for round in 0..6 {
        for d in [&a, &b] {
            for _ in 0..8 {
                pay_bill(d, &p, None, 60 + round);
            }
        }
        for d in [&a, &b, &a] {
            until_done(d, 400);
        }
        compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    }
    assert!(cuts > 30, "only {cuts} cuts");
    for d in [&a, &b] {
        assert_eq!(d.s().check_data().unwrap(), []);
        let i = d.s().sync_info().unwrap();
        assert_eq!((i.waiting, i.refused, i.problem.as_str()), (0, 0, ""));
    }
    println!("{cuts} cuts");
}

fn shop_of(w: world::World) -> Shop {
    w.x
}

/// 16: A cashier cannot see cost or profit, even through the API.
#[test]
fn a_cashier_never_learns_the_cost() {
    let net = Net::start();
    let mut x = shop("regular");
    // A cost that appears nowhere else.
    let p = x.product("Oil", 200, 0, 0, "GST5");
    x.change(&p, |p| p.purchase_price_e4 = 1_234_500).unwrap();
    let supplier = x.supplier("Secret Pharma", "24AAACC1206D1ZM", None);
    let mut b = x.buy(&supplier, "S1", &[(&p, 10, 1)]);
    b.lines[0].unit_price_e4 = 1_234_500;
    x.s.save_purchase(&b).unwrap();
    let owner = net.first(x, "asha");
    let till = net.staff(&owner, "Ravi", "cashier", 3);

    // Everything that the server ever sends to this phone.
    let mut said = String::new();
    let mut after = 0;
    loop {
        let v: serde_json::Value = till
            .signed()
            .get(&format!("/v1/changes?after={after}&loading=true"))
            .unwrap();
        said += &v.to_string();
        after = v["next"].as_i64().unwrap();
        if v["next"] == v["head"] {
            break;
        }
    }
    assert!(said.contains("Oil"));
    for secret in [
        "1234500",
        "12345",
        "123450",
        "purchase_price_e4",
        "cost_paise",
        "purchase_invoice",
    ] {
        assert!(!said.contains(secret), "{secret} was sent");
    }
    let raw = till.raw();
    let sum = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        sum("SELECT coalesce(sum(abs(value_paise)),0) FROM inventory_movements"),
        0
    );
    assert_eq!(
        sum("SELECT coalesce(sum(cost_paise),0) FROM document_items"),
        0
    );
    assert_eq!(
        sum("SELECT count(*) FROM documents WHERE doc_type LIKE 'purchase%'"),
        0
    );
    assert_eq!(till.s().product(&p).unwrap().stock_e3, 10_000);

    // The till sells and takes money without knowing the cost, and the owner's books are right.
    let bill = pay_bill(&till, &p, None, 200);
    till.sync();
    owner.sync();
    till.sync();
    let books = owner.raw();
    let cost = |code: &str| account(&books, code);
    assert_eq!(cost("5000"), 12_345, "cost of goods of one bottle");
    assert_eq!(cost("1200"), 9 * 12_345);
    assert_eq!(owner.s().check_data().unwrap(), []);
    assert_eq!(till.s().check_data().unwrap(), []);
    // The phone shows no wrong profit instead: it shows none.
    let today = till.s().today();
    let month = till.s().month().unwrap();
    assert_eq!(
        (month.sales, month.gross_profit, month.stock_value),
        (21_000, None, None)
    );
    assert_eq!(till.s().bill(&bill.id).unwrap().profit_paise, None);
    let open: Vec<&str> = till
        .s()
        .my_reports()
        .unwrap()
        .iter()
        .map(|r| r.key)
        .collect();
    assert_eq!(open, ["payments", "dues"]);
    for r in report_list() {
        let got = till.s().report(r.key, today, today, true);
        assert_eq!(got.is_ok(), open.contains(&r.key), "{}", r.key);
    }
    assert!(till.s().export_tables().is_err());
    assert!(till.s().backup_job().is_err());
    // Loading everything again brings no cost either.
    till.s().load_again().unwrap();
    till.sync();
    let all: i64 = till
        .raw()
        .query_row("SELECT (SELECT coalesce(sum(cost_paise),0) FROM document_items)+(SELECT coalesce(sum(abs(value_paise)),0) FROM inventory_movements)", [], |r| r.get(0))
        .unwrap();
    assert_eq!(all, 0);
    // The cost entry of the own bill does not come back either.
    assert_eq!(
        sum(
            "SELECT count(*) FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.code IN ('1200','5000')"
        ),
        0
    );

    // What the till may not do is refused on the phone and, with a changed app, on the server.
    let back = cash(&till.s(), 200);
    let no = till
        .s()
        .cancel_bill(&bill.id, "mistake", Some(&back))
        .unwrap_err();
    assert_eq!(no.code(), ("not_allowed", "sell_cancel".into()));
    for path in ["/v1/held", "/v1/backups"] {
        let e = till.signed().get::<serde_json::Value>(path).unwrap_err();
        assert_eq!(e.code(), "not_allowed", "{path}");
    }
}

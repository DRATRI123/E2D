//! Posted records cannot change, nothing is half saved, and the file is encrypted.
mod common;
use bos_domain::*;
use bos_storage_sqlite::*;
use common::*;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

const TABLES: [&str; 12] = [
    "number_series",
    "documents",
    "document_items",
    "document_status",
    "inventory_movements",
    "journal_entries",
    "journal_lines",
    "account_balances",
    "payments",
    "payment_status",
    "settlements",
    "audit_logs",
];

#[test]
fn database_refuses_to_change_posted_records() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 5, "GST5");
    let mut b = x.bill(None, &[(&p, 1, 50)]);
    b.payments = vec![cash(&x.s, 50)];
    x.s.finalize_bill(&b).unwrap();
    let c = x.raw();
    for sql in [
        "UPDATE documents SET payable_paise=1",
        "DELETE FROM documents",
        "UPDATE document_items SET qty_e3=1",
        "DELETE FROM document_items",
        "DELETE FROM document_status",
        "UPDATE inventory_movements SET qty_e3=9",
        "DELETE FROM inventory_movements",
        "UPDATE journal_entries SET entry_date='2020-01-01'",
        "UPDATE journal_entries SET posted=0",
        "DELETE FROM journal_entries",
        "UPDATE journal_lines SET debit_paise=1",
        "DELETE FROM journal_lines",
        "UPDATE payments SET amount_paise=1",
        "DELETE FROM payments",
        "UPDATE settlements SET amount_paise=1",
        "DELETE FROM settlements",
        "UPDATE audit_logs SET reason='x'",
        "DELETE FROM audit_logs",
        "INSERT INTO journal_lines SELECT entry_id,99,account_id,NULL,5,0 FROM journal_lines LIMIT 1",
    ] {
        let e = c.execute(sql, []).expect_err(sql).to_string();
        assert!(e.contains("cannot be"), "{sql}: {e}");
    }
    // An unbalanced journal cannot be posted.
    c.execute_batch(
        "PRAGMA foreign_keys=OFF; INSERT INTO journal_entries (id,org_id,entry_date,source_type,source_id,created_ms)
         VALUES ('j','o','2026-01-01','stock','x',1);
         INSERT INTO journal_lines VALUES ('j',1,'a',NULL,100,0),('j',2,'b',NULL,0,99);",
    ).unwrap();
    let e = c
        .execute("UPDATE journal_entries SET posted=1 WHERE id='j'", [])
        .unwrap_err();
    assert!(e.to_string().contains("does not balance"));
}

#[test]
fn a_failure_at_any_step_saves_nothing() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 50, "GST5");
    let c = x.party("Ramesh", None);
    let raw = x.raw();
    for table in TABLES.iter().chain(["stock_balances"].iter()) {
        let before = TABLES.map(|t| count(&raw, t));
        raw.execute_batch(&format!(
            "CREATE TRIGGER boom_i BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'boom'); END;"
        ))
        .unwrap();
        let mut b = x.bill(Some(&c), &[(&p, 1, 50)]);
        b.payments = vec![cash(&x.s, 10)];
        let e = x.s.finalize_bill(&b).unwrap_err().to_string();
        assert!(e.contains("boom"), "{table}: {e}");
        raw.execute_batch("DROP TRIGGER boom_i").unwrap();
        assert_eq!(TABLES.map(|t| count(&raw, t)), before, "{table}");
        assert_eq!(
            (x.stock(&p), x.s.party(&c).unwrap().due_paise),
            (50, 0),
            "{table}"
        );
        x.assert_sound();
        // The same bill can be saved once the problem is gone, and gets the next number.
        x.s.finalize_bill(&b).unwrap();
        x.s.adjust_stock(&p, Qty::whole(1), "refill").unwrap();
        x.s.record_payment(
            &b.id,
            &PaymentInput {
                id: x.s.new_id(),
                method: "upi".into(),
                amount_paise: 4_300,
                ..Default::default()
            },
        )
        .unwrap();
    }
    let gaps: i64 = raw
        .query_row(
            "SELECT max(last_number)-(SELECT count(*) FROM documents) FROM number_series WHERE doc_type='tax_invoice'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(gaps, 0, "failed tries must not use up numbers");
}

/// Child process for the test below: makes bills until it is killed.
#[test]
fn crash_child() {
    let Ok(path) = std::env::var("BOS_CRASH_DB") else {
        return;
    };
    let seed = std::env::var("BOS_CRASH_SEED").unwrap().parse().unwrap();
    let path = std::path::PathBuf::from(path);
    let e = env(seed);
    e.now.store(
        NOON + seed as i64 * 100_000,
        std::sync::atomic::Ordering::SeqCst,
    );
    let mut x = Shop {
        s: open(&path, &e),
        env: e,
        path,
    };
    let p = x.s.products("Neem", None, 1).unwrap()[0].id.clone();
    loop {
        let b = x.bill(None, &[(&p, 1, 50)]);
        x.s.finalize_bill(&b).unwrap();
        println!("SAVED {}", b.id);
    }
}

#[test]
fn killing_the_app_never_loses_or_damages_a_saved_bill() {
    let mut x = shop("regular");
    x.product("Neem", 50, 30, 1_000_000, "GST5");
    let mut saved = 0;
    for round in 1..=12u64 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["crash_child", "--exact", "--nocapture", "--test-threads=1"])
            .env("BOS_CRASH_DB", &x.path)
            .env("BOS_CRASH_SEED", (round * 1000).to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(|l| l.ok());
        let mut ids = vec![];
        while ids.len() < 3 {
            let l = lines.next().expect("the child must save bills");
            ids.extend(l.split_once("SAVED ").map(|(_, id)| id.to_string()));
        }
        // Not in step with the writer, so the kill lands at a different point each round.
        std::thread::sleep(std::time::Duration::from_micros(round * 1370 % 9000));
        child.kill().unwrap();
        child.wait().unwrap();
        ids.extend(lines.filter_map(|l| l.split_once("SAVED ").map(|(_, id)| id.to_string())));
        let s = open(&x.path, &x.env);
        assert_eq!(s.check_data().unwrap(), []);
        for id in &ids {
            assert!(s.bill(id).is_ok(), "bill {id} was reported as saved");
        }
        saved += ids.len() as i64;
        let docs = count(&x.raw(), "documents");
        assert!(
            docs >= saved && docs <= saved + round as i64,
            "{docs} bills, {saved} reported"
        );
        assert_eq!(docs, count(&x.raw(), "audit_logs") - 2);
    }
}

#[test]
fn file_is_encrypted_and_needs_the_key() {
    let mut x = shop("regular");
    x.product("SecretProductName", 50, 30, 5, "GST5");
    let mut bytes = std::fs::read(&x.path).unwrap();
    bytes.extend(std::fs::read(x.path.with_extension("db-wal")).unwrap_or_default());
    let find = |n: &[u8]| bytes.windows(n.len()).any(|w| w == n);
    assert!(bytes.len() > 100_000);
    assert!(!find(b"SecretProductName") && !find(b"SQLite format 3") && !find(b"CREATE TABLE"));
    let wrong = Store::open(&x.path, &[8; 32], Box::new(x.env.clone()));
    assert_eq!(wrong.err().unwrap().code().0, "cannot_open");
}

#[test]
fn data_from_a_newer_app_is_not_touched() {
    let x = shop("regular");
    x.raw()
        .execute("INSERT INTO schema_migrations VALUES (99,'future',1)", [])
        .unwrap();
    let r = Store::open(&x.path, &KEY, Box::new(x.env.clone()));
    assert_eq!(r.err().unwrap().code().0, "newer_data");
}

/// SPEC scenario 12: the books still agree after 10,000 random actions.
#[test]
fn scenario_12_ten_thousand_random_actions() {
    let mut x = shop("regular");
    let products: Vec<String> = (0..12)
        .map(|i| {
            let tax = ["GST5", "MEDICINE", "GST18", "EXEMPT", "GST40", "GST3"][i % 6];
            x.product(
                &format!("P{i}"),
                10 + i as i64 * 37,
                7 + i as i64 * 21,
                40,
                tax,
            )
        })
        .collect();
    let parties: Vec<String> = (0..6)
        .map(|i| x.party(&format!("C{i}"), [None, Some("24"), Some("27")][i % 3]))
        .collect();
    let mut seed = 42u64;
    let mut r = move |n: i64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as i64) % n
    };
    let (mut open_bills, mut done, mut refused): (Vec<String>, i32, i32) = (vec![], 0, 0);
    while done + refused < 10_000 {
        let result = match r(10) {
            0..=4 => {
                let party = r(7) as usize;
                let items: Vec<_> = (0..1 + r(4))
                    .map(|_| (products[r(12) as usize].as_str(), 1 + r(5), 1 + r(900)))
                    .collect();
                let mut b = x.bill(parties.get(party).map(String::as_str), &items);
                for l in &mut b.lines {
                    l.price_includes_tax = r(2) == 0;
                    l.qty_e3 += r(3) * 125;
                    l.discount = Discount::Percent(RateBp(r(3) * 700));
                }
                b.discount = if r(3) == 0 {
                    Discount::Percent(RateBp(r(2000)))
                } else {
                    Discount::None
                };
                b.oversell_reason = (r(4) == 0).then(|| "counted".to_string());
                let res = x.s.finalize_bill(&b).map(|_| ());
                if res.is_ok() {
                    open_bills.push(b.id);
                }
                res
            }
            5 | 6 if !open_bills.is_empty() => {
                let id = open_bills[r(open_bills.len() as i64) as usize].clone();
                let row = x.s.bill(&id).unwrap().row;
                let due = row.payable_paise - row.paid_paise;
                let method = ["cash", "upi", "bank", "card", "cheque"][r(5) as usize].to_string();
                let amount_paise = if r(2) == 0 { due } else { 1 + r(due.max(1)) };
                x.s.record_payment(
                    &id,
                    &PaymentInput {
                        id: x.s.new_id(),
                        method,
                        amount_paise,
                        ..Default::default()
                    },
                )
            }
            7 if !open_bills.is_empty() => {
                let id = open_bills.swap_remove(r(open_bills.len() as i64) as usize);
                x.s.cancel_bill(&id, "random", None)
            }
            _ => {
                x.s.adjust_stock(&products[r(12) as usize], Qty(r(30_000) - 5_000), "count")
            }
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => {
                assert_ne!(e.code().0, "internal", "{e}");
                refused += 1;
            }
        }
        if (done + refused) % 2_500 == 0 {
            x.assert_sound();
        }
    }
    assert!(done > 7_000, "{done} done, {refused} refused");
    let total: i64 = x
        .raw()
        .query_row(
            "SELECT sum(debit_paise)-sum(credit_paise) FROM journal_lines",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total, 0);
    x.assert_sound();
}

#[test]
fn check_my_data_finds_damage() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 5, "GST5");
    let mut b = x.bill(None, &[(&p, 1, 50)]);
    b.payments = vec![cash(&x.s, 50)];
    x.s.finalize_bill(&b).unwrap();
    assert_eq!(x.s.check_data().unwrap(), []);
    for (damage, repair) in [
        (
            "UPDATE stock_balances SET qty_e3=qty_e3+1",
            "UPDATE stock_balances SET qty_e3=qty_e3-1",
        ),
        (
            "UPDATE stock_balances SET value_paise=value_paise+1",
            "UPDATE stock_balances SET value_paise=value_paise-1",
        ),
        (
            "UPDATE account_balances SET balance_paise=balance_paise+1",
            "UPDATE account_balances SET balance_paise=balance_paise-1",
        ),
        (
            "UPDATE document_status SET paid_paise=paid_paise+1",
            "UPDATE document_status SET paid_paise=paid_paise-1",
        ),
    ] {
        let c = x.raw();
        c.execute_batch(damage).unwrap();
        assert!(!x.s.check_data().unwrap().is_empty(), "missed: {damage}");
        c.execute_batch(repair).unwrap();
        assert_eq!(x.s.check_data().unwrap(), []);
    }
}

/// A phone without a server belongs to its owner, also after more people were added while the clock was wrong.
#[test]
fn the_owner_stays_the_user_of_a_single_phone() {
    let mut shop = shop("regular");
    let who = |s: &Store| {
        s.people()
            .unwrap()
            .into_iter()
            .find(|p| p.me)
            .unwrap()
            .person
            .role
    };
    assert_eq!(who(&shop.s), "owner");
    let branch = shop.s.branches().unwrap()[0].id.clone();
    let mut ravi = Person {
        name: "Ravi".into(),
        role: "cashier".into(),
        scope: "all".into(),
        branch_id: Some(branch),
        ..Default::default()
    };
    assert!(matches!(
        shop.s.save_person(&ravi),
        Err(Error::Invalid("id"))
    ));
    ravi.id = shop.s.new_id();
    shop.s.save_person(&ravi).unwrap();
    assert_eq!(who(&shop.s), "owner");
    // The clock was wrong when the business was made and is right now.
    shop.env
        .now
        .store(NOON - 900 * 86_400_000, std::sync::atomic::Ordering::SeqCst);
    ravi.id = shop.s.new_id();
    ravi.name = "Meena".into();
    shop.s.save_person(&ravi).unwrap();
    assert_eq!(who(&shop.s), "owner");
}

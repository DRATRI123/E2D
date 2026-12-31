//! Scenario 12 of the spec for a whole shop. After thousands of random actions the books, the
//! stock and the reports still agree.
mod common;
use bos_storage_sqlite::*;
use common::world::World;
use common::*;
use std::collections::BTreeMap;

fn play(seed: u64, costing: Costing) {
    let mut w = World::new(seed, costing);
    let (mut done, mut refused) = (0, BTreeMap::<&str, i32>::new());
    for step in 0..5_000 {
        match w.step() {
            Ok(()) => done += 1,
            Err(e) => {
                assert_ne!(e.code().0, "internal", "step {step}: {e}");
                *refused.entry(e.code().0).or_default() += 1;
            }
        }
        if step % 500 == 499 {
            assert_eq!(w.x.s.check_data().unwrap(), [], "after step {step}");
        }
    }
    println!("{done} done, refused: {refused:?}");
    assert!(done > 2_500, "{done} done, refused: {refused:?}");
    let raw = w.x.raw();
    let one = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        one("SELECT sum(debit_paise-credit_paise) FROM journal_lines"),
        0
    );
    assert_eq!(one("SELECT count(*) FROM stock_balances WHERE qty_e3<0"), 0);
    // Every report runs on this shop.
    let today = w.x.s.today();
    for r in report_list() {
        w.x.s
            .report(r.key, today.add_days(-30), today, true)
            .unwrap();
    }
    account_reports_equal_entries(&w.x);
    // The statements of the parties say what the ledger says.
    let mut owed = 0;
    for p in &w.suppliers {
        let m = w.x.s.party(p).unwrap();
        owed += m.payable_paise - m.paid_ahead_paise;
    }
    assert_eq!(owed, -one(
        "SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines l JOIN accounts a ON a.id=l.account_id
         WHERE a.code IN ('2010','1300') AND l.party_id IS NOT NULL",
    ));
}

#[test]
fn scenario_12_whole_shop_with_average_cost() {
    play(11, Costing::Average);
}

#[test]
fn scenario_12_whole_shop_first_in_first_out() {
    play(29, Costing::Fifo);
}

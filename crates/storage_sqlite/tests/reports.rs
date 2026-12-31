//! Reports of accounts, purchases and stock agree with the ledger and the stock table.
mod common;
use bos_documents::Side;
use bos_reports::{Cell, Report};
use bos_storage_sqlite::*;
use common::*;

fn value(c: &Cell) -> i64 {
    match c {
        Cell::Money(v) | Cell::Count(v) | Cell::Qty(v) => *v,
        _ => 0,
    }
}

fn sum(r: &Report, column: &str) -> i64 {
    let i = r.columns.iter().position(|c| c.key == column).unwrap();
    r.rows.iter().map(|r| value(&r.cells[i])).sum()
}

fn books_agree(x: &Shop) {
    account_reports_equal_entries(x);
    let today = x.s.today();
    let from = today.add_days(-15);
    let raw = x.raw();
    let one = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let get = |key: &str| x.s.report(key, from, today, false).unwrap();
    let t = get("trial-balance");
    assert_eq!(sum(&t, "opening"), 0);
    assert_eq!(sum(&t, "debit"), sum(&t, "credit"));
    assert_eq!(sum(&t, "closing-debit"), sum(&t, "closing-credit"));
    assert!(sum(&t, "closing-debit") > 0);
    let b = get("balance-sheet");
    assert_eq!(sum(&b, "assets"), sum(&b, "liabilities"));
    let m = get("cash-flow");
    let money = "SELECT sum(l.debit_paise-l.credit_paise) FROM journal_lines l JOIN accounts a ON a.id=l.account_id WHERE a.role='money'";
    assert_eq!(sum(&m, "balance"), one(money));
    assert_eq!(
        sum(&m, "money-in") - sum(&m, "money-out"),
        sum(&m, "balance") - value(&m.rows[0].cells[3])
    );
    assert_eq!(sum(&get("day-book"), "amount"), sum(&t, "debit"));
    let d = get("supplier-dues");
    assert_eq!(
        (sum(&d, "to-pay"), sum(&d, "paid-ahead")),
        (-x.balance("2010"), x.balance("1300"))
    );
    assert_eq!(x.s.home().unwrap().payable, -x.balance("2010"));
    let all =
        x.s.report("purchase-register", today.add_days(-400), today, false)
            .unwrap();
    let by_supplier =
        x.s.report("purchases-by-supplier", today.add_days(-400), today, false)
            .unwrap();
    for c in ["taxable", "total"] {
        assert_eq!(sum(&all, c), sum(&by_supplier, c));
    }
    assert_eq!(
        sum(&get("stock-movement"), "closing"),
        sum(&get("stock"), "quantity")
    );
    let places = get("stock-by-place");
    assert_eq!(sum(&places, "stock-value"), x.balance("1200"));
    assert_eq!(
        sum(&get("stock-by-batch"), "quantity"),
        one("SELECT sum(qty_e3) FROM batch_balances")
    );
    for a in x.s.accounts().unwrap() {
        let r = x.s.account_statement(&a.id, from, today).unwrap();
        let sign = if ["asset", "expense"].contains(&a.kind.as_str()) {
            1
        } else {
            -1
        };
        assert_eq!(
            value(r.totals.last().unwrap()),
            a.balance_paise * sign,
            "{}",
            a.code
        );
    }
}

#[test]
fn demo_reports_agree() {
    let path = temp_db();
    let env = env(4);
    create_demo(&path, &KEY, Box::new(env.clone())).unwrap();
    let x = Shop {
        s: open(&path, &env),
        env,
        path,
    };
    books_agree(&x);
    x.assert_sound();
    let today = x.s.today();
    let r = x.s.report("reorder", today, today, false).unwrap();
    let shown = |r: &Report, i: usize| {
        r.rows[i]
            .cells
            .iter()
            .map(|c| c.show(&|k| k.into()))
            .collect::<Vec<_>>()
            .join("|")
    };
    // 10 of 40 strips are still to come, and 29 strips are here: above the limit.
    assert!((0..r.rows.len()).all(|i| !shown(&r, i).starts_with("Giloy")));
    let r = x.s.report("open-orders", today, today, false).unwrap();
    assert!(
        (0..r.rows.len()).any(|i| shown(&r, i).contains("|40|30|10|strip")),
        "{}",
        shown(&r, 0)
    );
    let e = x.s.report("expiry", today, today, false).unwrap();
    assert!(
        shown(&e, 0).contains("|45|Giloy Tablets|DEMO-1|"),
        "{}",
        shown(&e, 0)
    );
    let sup = x.s.parties(Side::Supplier, "", None, 5).unwrap()[0]
        .party
        .id
        .clone();
    let s = x.s.statement(Side::Supplier, &sup, today, today).unwrap();
    assert_eq!(
        value(s.totals.last().unwrap()),
        x.s.party(&sup).unwrap().payable_paise
    );
}

#[test]
fn numbers_of_a_year_end_agree() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "GST5");
    let sup = x.supplier("Agency", "24AAACC1206D1ZM", None);
    let buy = x.buy(&sup, "A/1", &[(&soap, 10, 30)]);
    x.s.save_purchase(&buy).unwrap();
    x.s.finalize_bill(&BillInput {
        payments: vec![cash(&x.s, 525)],
        ..x.bill(None, &[(&soap, 5, 100)])
    })
    .unwrap();
    x.set_time(NOON + 101 * 86_400_000);
    x.s.finalize_bill(&BillInput {
        payments: vec![cash(&x.s, 525)],
        ..x.bill(None, &[(&soap, 5, 100)])
    })
    .unwrap();
    let last = day("2027-03-31");
    let before = x.s.report("balance-sheet", last, last, false).unwrap();
    x.s.close_year("26-27").unwrap();
    let after = x.s.report("balance-sheet", last, last, false).unwrap();
    for r in [&before, &after] {
        assert_eq!(sum(r, "assets"), sum(r, "liabilities"));
    }
    assert_eq!(sum(&before, "assets"), sum(&after, "assets"));
    let profit = |r: &Report| {
        r.rows
            .iter()
            .filter(|r| r.cells[1] == Cell::Label("profit-not-closed".into()))
            .count()
    };
    assert_eq!((profit(&before), profit(&after)), (1, 0));
    // Only this one is still open. 400 days back would leave the year, so ask for the open year.
    let r =
        x.s.report("profit-loss", day("2027-04-01"), x.s.today(), false)
            .unwrap();
    assert!(value(r.totals.last().unwrap()) > 0);
    x.assert_sound();
}

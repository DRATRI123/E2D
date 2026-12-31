//! R3: entries by hand, bank statements, cheques, locking and year end.
mod common;
use bos_reports::read::Table;
use bos_storage_sqlite::*;
use common::*;

const DAY: i64 = 86_400_000;

fn id_of(x: &Shop, code: &str) -> String {
    x.s.accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.code == code)
        .unwrap()
        .id
}

fn entry(x: &Shop, kind: VoucherKind, lines: &[(&str, i64)]) -> VoucherInput {
    VoucherInput {
        id: x.s.new_id(),
        kind,
        lines: lines
            .iter()
            .map(|(c, r)| VoucherLine {
                account_id: id_of(x, c),
                amount_paise: r * 100,
            })
            .collect(),
        notes: "test".into(),
        ..Default::default()
    }
}

#[test]
fn entries_by_hand_balance_and_keep_off_protected_accounts() {
    let mut x = shop("regular");
    x.s.save_voucher(&entry(
        &x,
        VoucherKind::Opening,
        &[("1000", 5_000), ("1010", 20_000), ("2500", -10_000)],
    ))
    .unwrap();
    assert_eq!(x.balance("3000"), -1_500_000);
    let to_bank = entry(
        &x,
        VoucherKind::Contra,
        &[("1010", 3_000), ("1000", -3_000)],
    );
    x.s.save_voucher(&to_bank).unwrap();
    x.s.save_voucher(&to_bank).unwrap();
    assert_eq!(x.balance("1010"), 2_300_000);
    assert_eq!(
        code(x.s.save_voucher(&entry(
            &x,
            VoucherKind::Contra,
            &[("1010", 1), ("3010", -1)]
        ))),
        "invalid"
    );
    assert_eq!(
        code(x.s.save_voucher(&entry(
            &x,
            VoucherKind::Journal,
            &[("1010", 2), ("3010", -1)]
        ))),
        "not_balanced"
    );
    assert_eq!(
        code(x.s.save_voucher(&entry(
            &x,
            VoucherKind::Journal,
            &[("1100", 1), ("3010", -1)]
        ))),
        "protected_account"
    );
    // The owner's own account.
    let id = x.s.new_id();
    x.s.save_account(&id, "Delivery van", "asset", false, "")
        .unwrap();
    let van =
        x.s.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.id == id)
            .unwrap();
    assert_eq!((van.code.as_str(), van.built_in), ("1800", false));
    let buy = entry(
        &x,
        VoucherKind::Journal,
        &[("1800", 2_000), ("1010", -2_000)],
    );
    x.s.save_voucher(&buy).unwrap();
    assert_eq!(code(x.s.hide_account(&id)), "account_in_use");
    x.s.cancel_voucher(&buy.id, "wrong").unwrap();
    assert_eq!(code(x.s.cancel_voucher(&buy.id, "wrong")), "not_found");
    x.s.hide_account(&id).unwrap();
    let list = x.s.vouchers(None, 10).unwrap();
    assert_eq!(
        (list.len(), list[0].cancelled, list[0].lines.len()),
        (3, true, 2)
    );
    assert_eq!(
        code(x.s.save_account(&x.s.new_id(), "HDFC", "asset", true, "12345")),
        "invalid"
    );
    x.assert_sound();
}

fn table(rows: &[[&str; 5]]) -> Table {
    let cells = |r: &[&str; 5]| r.iter().map(|c| c.to_string()).collect::<Vec<_>>();
    Table {
        headers: cells(&["HDFC Bank", "", "", "", ""]),
        rows: rows.iter().map(cells).collect(),
    }
}

#[test]
fn bank_statement_is_matched_with_the_books() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    let hdfc = x.s.new_id();
    x.s.save_account(&hdfc, "HDFC", "asset", true, "4321")
        .unwrap();
    x.s.set_method_account("upi", &hdfc).unwrap();
    let pay = |x: &Shop, method: &str, rupees: i64, reference: &str| PaymentInput {
        method: method.into(),
        reference: reference.into(),
        ..cash(&x.s, rupees)
    };
    // Two equal payments on one day: the reference decides which line is which.
    for r in ["412345678901", "498765432109"] {
        let b = BillInput {
            payments: vec![pay(&x, "upi", 500, r)],
            ..x.bill(None, &[(&soap, 5, 100)])
        };
        x.s.finalize_bill(&b).unwrap();
    }
    assert_eq!((x.balance("1020"), x.balance("1050")), (0, 100_000));
    let file = table(&[
        ["Statement of account", "", "", "", ""],
        [
            "Date",
            "Narration",
            "Withdrawal Amt.",
            "Deposit Amt.",
            "Closing Balance",
        ],
        ["30/12/26", "UPI-498765432109-RAM", "", "500.00", "1,500.00"],
        [
            "30/12/26",
            "UPI-412345678901-SITA",
            "",
            "500.00",
            "2,000.00",
        ],
        ["30/12/26", "SMS CHARGES", "17.70", "", "1,982.30"],
        ["", "End of statement", "", "", ""],
        ["32/12/26", "broken", "1.00", "", ""],
    ]);
    let look = x.s.import_statement(&hdfc, &file, false).unwrap();
    assert_eq!((look.added, look.known, look.bad_rows), (3, 0, vec![6]));
    assert_eq!(x.s.import_statement(&hdfc, &file, true).unwrap().added, 3);
    let again = x.s.import_statement(&hdfc, &file, true).unwrap();
    assert_eq!((again.added, again.known), (0, 3));
    let lines = x.s.statement_lines(&hdfc, true, 50).unwrap();
    assert_eq!(lines.len(), 3);
    for l in &lines {
        match &l.suggestion {
            Some(s) => {
                assert!(l.details.contains(&s.reference));
                x.s.match_line(&l.id, std::slice::from_ref(&s.id)).unwrap();
            }
            None => {
                assert_eq!(l.amount_paise, -1_770);
                x.s.book_line(&l.id, &id_of(&x, "6090"), "").unwrap();
            }
        }
    }
    let state = x.s.bank_state(&hdfc).unwrap();
    assert_eq!(
        (state.book_balance, state.open_lines, state.open_entries),
        (98_230, 0, 0)
    );
    assert_eq!(x.balance("6090"), 1_770);
    // Money on the statement cannot be cancelled before it is released.
    let first = x.s.payments(None, None, 5).unwrap()[0].id.clone();
    assert_eq!(code(x.s.cancel_payment(&first, "mistake")), "on_statement");
    let line =
        x.s.statement_lines(&hdfc, false, 50)
            .unwrap()
            .into_iter()
            .find(|l| l.matched.iter().any(|e| e.kind == "payment"))
            .unwrap();
    x.s.unmatch_line(&line.id).unwrap();
    assert_eq!(x.s.bank_state(&hdfc).unwrap().open_lines, 1);
    assert_eq!(code(x.s.match_line(&line.id, &[])), "not_balanced");
    x.assert_sound();
}

#[test]
fn cheque_waits_clears_or_bounces() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    let ram = x.party("Ram", Some("24"));
    let b = x.bill(Some(&ram), &[(&soap, 10, 100)]);
    x.s.finalize_bill(&b).unwrap();
    let cheque = |x: &Shop, rupees: i64, on: &str| PaymentInput {
        method: "cheque".into(),
        cheque_date: Some(day(on)),
        ..cash(&x.s, rupees)
    };
    let (now, later) = (cheque(&x, 400, "2026-12-30"), cheque(&x, 600, "2027-01-05"));
    x.s.record_payment(&b.id, &now).unwrap();
    x.s.record_payment(&b.id, &later).unwrap();
    assert_eq!(x.balance("1040"), 100_000);
    x.s.clear_cheque(&now.id, None, None).unwrap();
    // Post-dated: the bank does not take it before its day.
    assert_eq!(code(x.s.clear_cheque(&later.id, None, None)), "invalid");
    x.set_time(NOON + 7 * DAY);
    assert_eq!(x.s.cheques(true, 10).unwrap().len(), 1);
    x.s.clear_cheque(&later.id, None, None).unwrap();
    assert_eq!((x.balance("1040"), x.balance("1010")), (0, 100_000));
    x.s.cancel_payment(&later.id, "bounced").unwrap();
    assert_eq!(
        (x.balance("1040"), x.balance("1010"), x.balance("1100")),
        (0, 40_000, 60_000)
    );
    assert_eq!(
        x.s.cheques(false, 10)
            .unwrap()
            .iter()
            .filter(|c| c.state == "bounced")
            .count(),
        1
    );
    x.assert_sound();
}

#[test]
fn lock_and_year_end() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    x.s.finalize_bill(&BillInput {
        payments: vec![cash(&x.s, 500)],
        ..x.bill(None, &[(&soap, 5, 100)])
    })
    .unwrap();
    assert_eq!(code(x.s.close_year("26-27")), "year_not_ready");
    // 10 April 2027.
    x.set_time(NOON + 101 * DAY);
    let late = |x: &Shop, on: &str| ExpenseInput {
        payment: cash(&x.s, 30),
        head: "6010".into(),
        date: Some(day(on)),
        ..Default::default()
    };
    x.s.save_expense(&late(&x, "2027-03-20")).unwrap();
    x.s.set_lock(Some(day("2027-02-28")), "").unwrap();
    assert_eq!(
        code(x.s.save_expense(&late(&x, "2027-02-28"))),
        "period_locked"
    );
    x.s.save_expense(&late(&x, "2027-03-01")).unwrap();
    x.s.close_year("26-27").unwrap();
    // Profit 500 - 125 - 60 = 315 moved on, and nothing can be entered in the year.
    assert_eq!(
        (x.balance("3100"), x.balance("4000"), x.balance("6010")),
        (-31_500, 0, 0)
    );
    assert_eq!(x.s.locked_until().unwrap(), Some(day("2027-03-31")));
    assert_eq!(
        code(x.s.save_expense(&late(&x, "2027-03-31"))),
        "period_locked"
    );
    assert_eq!(code(x.s.set_lock(None, "please")), "has_follower");
    // The profit report of the closed year still shows the year.
    let r =
        x.s.report("profit-loss", day("2026-04-01"), day("2027-03-31"), false)
            .unwrap();
    assert_eq!(r.totals.last(), Some(&bos_reports::Cell::Money(31_500)));
    x.s.reopen_year("26-27", "accountant found a bill").unwrap();
    assert_eq!((x.balance("3100"), x.balance("4000")), (0, -50_000));
    x.s.save_expense(&late(&x, "2027-03-31")).unwrap();
    x.s.close_year("26-27").unwrap();
    assert_eq!(x.balance("3100"), -28_500);
    x.assert_sound();
}

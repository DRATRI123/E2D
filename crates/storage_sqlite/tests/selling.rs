//! R3: price lists, free goods, coupons, credit limit and the till.
mod common;
use bos_domain::{Discount, RateBp};
use bos_storage_sqlite::*;
use common::*;

#[test]
fn price_list_quantity_steps_and_units() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 40, 25, 500, "GST18");
    x.change(&soap, |p| {
        p.units = vec![UnitRow {
            unit: "BOX".into(),
            base_qty_e3: 12_000,
            selling_price_e4: Some(4_500_000),
            ..Default::default()
        }]
    })
    .unwrap();
    let dealer = x.party("Dealer", Some("24"));
    let list = PriceList {
        id: x.s.new_id(),
        name: "Dealers".into(),
        percent_off_bp: 1000,
        ..Default::default()
    };
    x.s.save_price_list(&list).unwrap();
    let mut p = x.s.party(&dealer).unwrap().party;
    p.price_list_id = Some(list.id.clone());
    x.s.save_party(&p).unwrap();
    let price = |x: &Shop, unit: &str, qty: i64, who: Option<&str>| {
        x.s.offer(&soap, unit, qty * 1000, who).unwrap()
    };
    // Without a price of its own the product gets 10% off.
    assert_eq!(price(&x, "", 1, None).unit_price_e4, 400_000);
    let o = price(&x, "", 1, Some(&dealer));
    assert_eq!(
        (o.unit_price_e4, o.price_list.as_str()),
        (360_000, "Dealers")
    );
    assert_eq!(price(&x, "BOX", 1, Some(&dealer)).unit_price_e4, 4_050_000);
    // Own prices: 35 from 1 piece, 30 from 50 pieces. 5 boxes are 60 pieces.
    let at = |min: i64, rupees: i64| ListPrice {
        min_qty_e3: min * 1000,
        price_e4: rupees * 10_000,
        ..Default::default()
    };
    x.s.set_list_prices(&list.id, &soap, &[at(0, 35), at(50, 30)])
        .unwrap();
    assert_eq!(price(&x, "", 49, Some(&dealer)).unit_price_e4, 350_000);
    assert_eq!(price(&x, "", 50, Some(&dealer)).unit_price_e4, 300_000);
    assert_eq!(price(&x, "BOX", 5, Some(&dealer)).unit_price_e4, 3_600_000);
    assert_eq!(
        code(x.s.set_list_prices(&list.id, &soap, &[at(0, 35), at(0, 30)])),
        "invalid"
    );
    // A list that is over is not used. The usual list of the branch serves everybody else.
    x.s.save_price_list(&PriceList {
        valid_to: Some(day("2026-12-29")),
        ..list.clone()
    })
    .unwrap();
    assert_eq!(price(&x, "", 50, Some(&dealer)).unit_price_e4, 400_000);
    x.s.save_price_list(&PriceList {
        usual: true,
        ..list.clone()
    })
    .unwrap();
    assert_eq!(price(&x, "", 50, None).unit_price_e4, 300_000);
    assert!(x.s.price_lists().unwrap()[0].usual);
    x.s.archive_price_list(&list.id).unwrap();
    assert_eq!(price(&x, "", 50, None).unit_price_e4, 400_000);
    x.assert_sound();
}

#[test]
fn buy_ten_get_one() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 40, 25, 500, "GST18");
    let s = |x: &Shop, buy: i64, free: i64| Scheme {
        id: x.s.new_id(),
        product_id: soap.clone(),
        buy_qty_e3: buy * 1000,
        free_qty_e3: free * 1000,
        ..Default::default()
    };
    let (small, big) = (s(&x, 10, 1), s(&x, 50, 7));
    x.s.save_scheme(&small).unwrap();
    x.s.save_scheme(&big).unwrap();
    let free = |x: &Shop, qty: i64| x.s.offer(&soap, "", qty * 1000, None).unwrap().free_qty_e3;
    assert_eq!(
        [free(&x, 9), free(&x, 10), free(&x, 25), free(&x, 50)],
        [0, 1000, 2000, 7000]
    );
    let mut b = x.bill(None, &[(&soap, 20, 40)]);
    b.lines[0].free_qty_e3 = free(&x, 20);
    x.s.finalize_bill(&b).unwrap();
    assert_eq!(x.stock(&soap), 478);
    x.s.archive_scheme(&small.id).unwrap();
    assert_eq!(free(&x, 20), 0);
    assert_eq!(x.s.schemes().unwrap().len(), 1);
    x.assert_sound();
}

#[test]
fn coupon_is_checked_and_counted() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    let c = Coupon {
        id: x.s.new_id(),
        code: "diwali".into(),
        percent_bp: Some(1000),
        min_bill_paise: 50_000,
        max_uses: Some(1),
        ..Default::default()
    };
    x.s.save_coupon(&c).unwrap();
    let with = |x: &Shop, qty: i64| BillInput {
        coupon: " Diwali ".into(),
        ..x.bill(None, &[(&soap, qty, 100)])
    };
    assert_eq!(
        code(x.s.preview_bill(&with(&x, 4)).map(|_| ())),
        "coupon_not_valid"
    );
    let mut both = with(&x, 6);
    both.discount = Discount::Percent(RateBp(100));
    assert_eq!(code(x.s.finalize_bill(&both).map(|_| ())), "invalid");
    let first = with(&x, 6);
    let done = x.s.finalize_bill(&first).unwrap();
    assert_eq!(done.row.payable_paise, 54_000);
    // It is used up, and free again when that bill is cancelled.
    assert_eq!(
        code(x.s.finalize_bill(&with(&x, 6)).map(|_| ())),
        "coupon_not_valid"
    );
    x.s.cancel_bill(&first.id, "mistake", None).unwrap();
    x.s.finalize_bill(&with(&x, 6)).unwrap();
    assert_eq!(x.s.coupons().unwrap()[0].uses, 1);
    let same = Coupon {
        id: x.s.new_id(),
        ..c
    };
    assert_eq!(code(x.s.save_coupon(&same)), "already_exists");
    x.assert_sound();
}

#[test]
fn credit_limit_warns_or_stops() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    let ram = x.party("Ram", Some("24"));
    let mut p = x.s.party(&ram).unwrap().party;
    p.credit_limit_paise = Some(100_000);
    x.s.save_party(&p).unwrap();
    x.s.finalize_bill(&x.bill(Some(&ram), &[(&soap, 8, 100)]))
        .unwrap();
    let mut b = x.bill(Some(&ram), &[(&soap, 5, 100)]);
    assert_eq!(x.s.preview_bill(&b).unwrap().over_limit, 30_000);
    assert_eq!(code(x.s.finalize_bill(&b).map(|_| ())), "over_limit");
    // Paid at once is no credit.
    let paid = BillInput {
        payments: vec![cash(&x.s, 500)],
        ..x.bill(Some(&ram), &[(&soap, 5, 100)])
    };
    x.s.finalize_bill(&paid).unwrap();
    b.limit_reason = Some("owner agreed".into());
    let mut s = x.s.doc_settings().unwrap();
    s.stop_over_limit = true;
    x.s.set_doc_settings(&s).unwrap();
    assert_eq!(code(x.s.finalize_bill(&b).map(|_| ())), "over_limit");
    s.stop_over_limit = false;
    x.s.set_doc_settings(&s).unwrap();
    x.s.finalize_bill(&b).unwrap();
    x.assert_sound();
}

#[test]
fn shift_counts_the_till() {
    let mut x = shop("regular");
    let soap = x.product("Neem soap", 100, 25, 500, "EXEMPT");
    let id = x.s.new_id();
    x.s.start_shift(&id, 200_000).unwrap();
    assert_eq!(code(x.s.start_shift(&x.s.new_id(), 0)), "shift_open");
    let sale = BillInput {
        payments: vec![cash(&x.s, 500)],
        ..x.bill(None, &[(&soap, 5, 100)])
    };
    x.s.finalize_bill(&sale).unwrap();
    let tea = ExpenseInput {
        payment: cash(&x.s, 50),
        head: "6080".into(),
        ..Default::default()
    };
    x.s.save_expense(&tea).unwrap();
    assert_eq!(x.s.open_shift().unwrap().unwrap().expected_paise, 245_000);
    let s = x.s.close_shift(244_000, "ten rupees missing").unwrap();
    assert_eq!(
        (s.expected_paise, s.counted_paise),
        (245_000, Some(244_000))
    );
    assert_eq!(x.balance("5060"), 1_000);
    assert_eq!(x.balance("1000"), 44_000);
    assert!(x.s.open_shift().unwrap().is_none());
    // What happens after closing does not change the closed shift.
    x.s.finalize_bill(&BillInput {
        payments: vec![cash(&x.s, 100)],
        ..x.bill(None, &[(&soap, 1, 100)])
    })
    .unwrap();
    assert_eq!(x.s.shifts(5).unwrap()[0].expected_paise, 245_000);
    x.assert_sound();
}

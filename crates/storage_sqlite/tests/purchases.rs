//! Buying: order in parts, receipt, bill, reverse charge, return, payment. Sections 14 and 29 of the spec.
mod common;
use bos_documents::{DocStatus, DocType};
use bos_domain::Discount;
use bos_storage_sqlite::*;
use common::*;

/// Gujarat, like the test shop, and Maharashtra.
const GUJARAT: &str = "24AAACC1206D1ZM";
const MAHARASHTRA: &str = "27AAPFU0939F1ZV";

fn list(x: &Shop, group: Group) -> Vec<BillRow> {
    let f = BillFilter {
        group,
        ..Default::default()
    };
    x.s.bills(&f, None, 100).unwrap()
}

#[test]
fn a_bill_fills_the_shelf_and_the_books() {
    let mut x = shop("regular");
    let (p, sup) = (
        x.product("Ashwagandha", 200, 0, 0, "GST5"),
        x.supplier("Dabur Agency", GUJARAT, None),
    );
    let mut b = x.buy(&sup, "DA/101", &[(&p, 10, 100)]);
    // 1,000 less 5% discount, freight 50: taxed 5% = 1,047.50; printed total 1,048.
    b.lines[0].discount = Discount::Percent(bos_domain::RateBp(500));
    b.lines[0].free_qty_e3 = 2_000;
    b.charges = vec![ChargeLine {
        name: "Freight".into(),
        amount_paise: 5_000,
        ..Default::default()
    }];
    b.supplier_total = Some(105_000);
    let seen = x.s.preview_purchase(&b).unwrap();
    assert_eq!((seen.calc.total, seen.claimable), (105_000, 5_000));
    b.payments = vec![cash(&x.s, 400)];
    let d = x.s.save_purchase(&b).unwrap();
    assert_eq!(d.row.doc_type, DocType::PurchaseInvoice);
    assert_eq!((d.row.payable_paise, d.row.paid_paise), (105_000, 40_000));
    assert_eq!(
        (d.row.party_name.as_str(), d.row.ref_number.as_str()),
        ("Dabur Agency", "DA/101")
    );
    assert_eq!(x.stock(&p), 12);
    // Freight is part of the cost: 950 + 50 for 12 pieces.
    assert_eq!(x.balance("1200"), 100_000);
    assert_eq!((x.balance("1400"), x.balance("1410")), (2_500, 2_500));
    assert_eq!((x.balance("2010"), x.balance("2020")), (-65_000, 0));
    assert_eq!(x.s.product(&p).unwrap().purchase_price_e4, 833_333);
    let m = x.s.party(&sup).unwrap();
    assert_eq!(
        (m.payable_paise, m.due_paise, m.paid_ahead_paise),
        (65_000, 0, 0)
    );
    x.assert_sound();

    // The same paper twice is refused, also in small letters; another supplier may use the number.
    let twice = x.buy(&sup, "da/101", &[(&p, 1, 100)]);
    assert_eq!(code(x.s.save_purchase(&twice)), "bill_entered");
    let other = x.supplier("Other", MAHARASHTRA, None);
    let b2 = x.buy(&other, "DA/101", &[(&p, 1, 100)]);
    x.s.save_purchase(&b2).unwrap();
    assert_eq!((x.balance("1420"), x.balance("1400")), (500, 2_500));
    // A total that is far away is a typing mistake.
    let mut wrong = x.buy(&other, "X-9", &[(&p, 1, 100)]);
    wrong.supplier_total = Some(20_000);
    assert_eq!(code(x.s.save_purchase(&wrong)), "total_differs");
    assert_eq!(list(&x, Group::Purchases).len(), 2);
    x.assert_sound();
}

#[test]
fn an_order_arrives_in_two_parts() {
    let mut x = shop("regular");
    let (p, q) = (
        x.product("Triphala", 90, 0, 0, "GST5"),
        x.product("Honey", 200, 0, 0, "GST5"),
    );
    let sup = x.supplier("Agency", GUJARAT, None);
    let mut order = x.buy(&sup, "", &[(&p, 100, 50), (&q, 10, 120)]);
    order.doc_type = DocType::PurchaseOrder;
    let order = x.s.save_purchase(&order).unwrap();
    assert_eq!((order.row.status, x.stock(&p)), (DocStatus::Open, 0));
    assert_eq!(
        order.next,
        [DocType::GoodsReceipt, DocType::PurchaseInvoice]
    );
    assert_eq!(count(&x.raw(), "journal_entries"), 0);

    // First part: 60 good, 5 broken, 35 missing.
    let mut first =
        x.s.convert_purchase(&order.row.id, Some(DocType::GoodsReceipt))
            .unwrap();
    first.lines[0].qty_e3 = 60_000;
    first.lines[0].damaged_e3 = 5_000;
    first.lines[0].short_e3 = 35_000;
    let first = x.s.save_purchase(&first).unwrap();
    assert_eq!((x.stock(&p), x.stock(&q)), (60, 10));
    assert_eq!(x.balance("2020"), -(300_000 + 120_000));
    assert_eq!(
        list(&x, Group::PurchaseOrders)[0].status,
        DocStatus::PartlyDone
    );
    x.assert_sound();
    // Second part: the rest.
    let second =
        x.s.convert_purchase(&order.row.id, Some(DocType::GoodsReceipt))
            .unwrap();
    assert_eq!((second.lines.len(), second.lines[0].qty_e3), (1, 40_000));
    let second = x.s.save_purchase(&second).unwrap();
    assert_eq!(
        (x.stock(&p), list(&x, Group::PurchaseOrders)[0].status),
        (100, DocStatus::Done)
    );
    assert_eq!(
        code(x.s.convert_purchase(&order.row.id, Some(DocType::GoodsReceipt))),
        "bill_empty"
    );

    // The bill for the first part is two rupees dearer for each piece and says one piece more.
    let mut bill =
        x.s.convert_purchase(&first.row.id, Some(DocType::PurchaseInvoice))
            .unwrap();
    bill.ref_number = "55".into();
    bill.lines[0].unit_price_e4 = 520_000;
    bill.lines[0].qty_e3 = 61_000;
    let kinds: Vec<_> =
        x.s.preview_purchase(&bill)
            .unwrap()
            .differences
            .iter()
            .map(|d| d.kind)
            .collect();
    assert_eq!(kinds, [Mismatch::Quantity, Mismatch::Price]);
    assert_eq!(code(x.s.save_purchase(&bill)), "more_than_left");
    bill.lines[0].qty_e3 = 60_000;
    let bill = x.s.save_purchase(&bill).unwrap();
    assert_eq!((x.stock(&p), x.balance("5030")), (100, 12_000));
    assert_eq!(x.balance("2020"), -200_000);
    x.assert_sound();
    // The order cannot be cancelled while goods hang on it.
    assert_eq!(
        code(x.s.cancel_bill(&order.row.id, "no", None)),
        "has_follower"
    );
    // Without a second bill the receipt can be closed: the goods were a gift.
    x.s.close_document(&second.row.id, "free of charge")
        .unwrap();
    assert_eq!(
        (x.balance("2020"), x.balance("5030")),
        (0, 12_000 - 200_000)
    );
    x.assert_sound();
    x.s.cancel_bill(&bill.row.id, "wrong", None).unwrap();
    assert_eq!(
        (x.balance("2020"), x.balance("2010")),
        (-(300_000 + 120_000), 0)
    );
    x.assert_sound();
    x.s.cancel_bill(&first.row.id, "wrong", None).unwrap();
    assert_eq!((x.stock(&p), x.stock(&q), x.balance("2020")), (40, 0, 0));
    x.assert_sound();
}

#[test]
fn reverse_charge_is_owed_and_claimed() {
    let mut x = shop("regular");
    let (herb, freight) = (
        x.product("Raw herb", 90, 0, 0, "GST5"),
        x.product("Transport", 0, 0, 0, "GST5"),
    );
    x.change(&freight, |p| p.track_stock = false).unwrap();
    let farmer = x.supplier("Farmer", "", Some("24"));
    let mut b = x.buy(&farmer, "1", &[(&herb, 100, 10), (&freight, 1, 200)]);
    b.reverse_charge = true;
    let seen = x.s.preview_purchase(&b).unwrap();
    assert_eq!(
        (seen.calc.payable, seen.reverse_tax.cgst, seen.claimable),
        (120_000, 3_000, 6_000)
    );
    let d = x.s.save_purchase(&b).unwrap();
    // The supplier gets no tax; the government does, and the business claims it.
    assert_eq!(d.row.payable_paise, 120_000);
    let own = &list(&x, Group::ReverseCharge)[0];
    assert_eq!(
        (own.doc_type, own.status),
        (DocType::SelfInvoice, DocStatus::Final)
    );
    assert_eq!(
        (x.balance("2130"), x.balance("2140"), x.balance("1400")),
        (-3_000, -3_000, 3_000)
    );
    assert_eq!((x.balance("5040"), x.balance("1200")), (20_000, 100_000));
    x.assert_sound();
    let back = NoteInput {
        id: x.s.new_id(),
        bill_id: d.row.id.clone(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(&d.row.id).unwrap()[0].item_id.clone(),
            qty_e3: 1_000,
            restock: true,
            ..Default::default()
        }],
        reason: "bad".into(),
        ..Default::default()
    };
    assert_eq!(code(x.s.save_note(&back)), "invalid");
    // Cancelling takes both papers back.
    x.s.cancel_bill(&d.row.id, "wrong", None).unwrap();
    assert_eq!(
        (x.balance("2130"), x.balance("1400"), x.stock(&herb)),
        (0, 0, 0)
    );
    assert_eq!(
        list(&x, Group::ReverseCharge)[0].status,
        DocStatus::Cancelled
    );
    x.assert_sound();

    // A registered supplier keeps his own number: only a record is made. An unregistered shop cannot.
    let gta = x.supplier("Transport Co", MAHARASHTRA, None);
    let mut b = x.buy(&gta, "77", &[(&freight, 1, 1_000)]);
    b.reverse_charge = true;
    x.s.save_purchase(&b).unwrap();
    assert_eq!(
        (
            list(&x, Group::ReverseCharge)[0].doc_type,
            x.balance("2150")
        ),
        (DocType::ReverseCharge, -5_000)
    );
    x.assert_sound();
    let mut y = shop("unregistered");
    let (p, s) = (
        y.product("Herb", 90, 0, 0, "GST5"),
        y.supplier("Farmer", "", None),
    );
    let mut b = y.buy(&s, "1", &[(&p, 1, 10)]);
    b.reverse_charge = true;
    assert_eq!(code(y.s.save_purchase(&b)), "invalid");
}

#[test]
fn old_rates_and_tax_that_cannot_be_claimed() {
    // On 22 September 2025 the rate of medicine went from 12% to 5%. A bill from before keeps it, entered the same week.
    let mut x = shop("composition");
    let (p, sup) = (
        x.product("Churna", 100, 0, 0, "MEDICINE"),
        x.supplier("Agency", GUJARAT, None),
    );
    let rates: Vec<_> = ["2025-09-10", "2025-10-10"]
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let mut b = x.buy(&sup, &format!("A{i}"), &[(&p, 10, 100)]);
            (b.ref_date, b.date) = (Some(day(d)), Some(day("2026-12-01")));
            x.s.preview_purchase(&b)
                .map(|v| v.calc.sum.cgst)
                .map_err(|e| e.code().0)
        })
        .collect();
    assert_eq!(rates[0], Ok(6_000));
    assert_eq!(rates[1], Ok(2_500));
    let mut b = x.buy(&sup, "A1", &[(&p, 10, 100)]);
    (b.ref_date, b.date) = (Some(day("2025-09-10")), Some(day("2026-12-01")));
    x.s.save_purchase(&b).unwrap();
    // A shop under the composition scheme pays the tax as part of the price.
    assert_eq!(
        (x.balance("1200"), x.balance("1400"), x.balance("2010")),
        (112_000, 0, -112_000)
    );
    let row = &list(&x, Group::Purchases)[0];
    assert_eq!(row.date, day("2026-12-01"));
    let mut late = x.buy(&sup, "A2", &[(&p, 1, 100)]);
    late.date = Some(day("2027-01-05"));
    assert_eq!(code(x.s.save_purchase(&late)), "invalid");
    x.assert_sound();
}

#[test]
fn goods_go_back_and_money_follows() {
    let mut x = shop("regular");
    let (p, sup) = (
        x.product("Oil", 200, 0, 0, "GST5"),
        x.supplier("Agency", GUJARAT, None),
    );
    let b = x.buy(&sup, "1", &[(&p, 10, 100)]);
    let d = x.s.save_purchase(&b).unwrap();
    // A dearer second lot moves the average cost to 110.
    let b2 = x.buy(&sup, "2", &[(&p, 10, 120)]);
    let d2 = x.s.save_purchase(&b2).unwrap();
    let mut n = NoteInput {
        id: x.s.new_id(),
        bill_id: d.row.id.clone(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(&d.row.id).unwrap()[0].item_id.clone(),
            qty_e3: 4_000,
            restock: true,
            ..Default::default()
        }],
        reason: "leaking".into(),
        ..Default::default()
    };
    let r = x.s.save_note(&n).unwrap();
    assert_eq!(
        (r.row.doc_type, r.row.payable_paise),
        (DocType::PurchaseReturn, 42_000)
    );
    assert_eq!(
        (x.stock(&p), x.balance("1200"), x.balance("5030")),
        (16, 176_000, 4_000)
    );
    // It lowered the bill it belongs to.
    assert_eq!(x.s.bill(&d.row.id).unwrap().row.paid_paise, 42_000);
    assert_eq!(x.balance("2010"), -(105_000 - 42_000 + 126_000));
    assert_eq!(x.balance("1400"), 5_500 - 1_000);
    x.assert_sound();

    // One payment for both bills, more than is due: the rest is paid ahead.
    x.s.receive_payment(&ReceiptInput {
        side: Side::Supplier,
        party_id: sup.clone(),
        payment: cash(&x.s, 2_000),
        oldest_first: true,
        ..Default::default()
    })
    .unwrap();
    let m = x.s.party(&sup).unwrap();
    assert_eq!(
        (m.payable_paise, m.paid_ahead_paise),
        (0, 200_000 - 189_000)
    );
    assert_eq!(x.balance("1000"), -200_000);
    x.assert_sound();
    // A return of a paid bill is an open claim; the supplier pays it back.
    n.id = x.s.new_id();
    n.bill_id = d2.row.id.clone();
    n.lines[0].item_id = x.s.returnable(&d2.row.id).unwrap()[0].item_id.clone();
    n.lines[0].qty_e3 = 1_000;
    let r2 = x.s.save_note(&n).unwrap();
    assert_eq!(r2.row.status, DocStatus::CreditLeft);
    x.s.refund(Side::Supplier, &sup, &cash(&x.s, 236), "")
        .unwrap();
    assert_eq!(x.s.party(&sup).unwrap().paid_ahead_paise, 0);
    assert_eq!(x.balance("1000"), -200_000 + 23_600);
    assert_eq!(
        code(x.s.cancel_bill(&r2.row.id, "no", None)),
        "payment_refunded"
    );
    x.assert_sound();
    // Opening balance of a supplier, both ways, apart from the customer side of the same party.
    let two = x.party("Both", None);
    x.s.set_opening_balance(Side::Supplier, &two, 50_000)
        .unwrap();
    x.s.set_opening_balance(Side::Customer, &two, 30_000)
        .unwrap();
    let m = x.s.party(&two).unwrap();
    assert_eq!((m.payable_paise, m.due_paise), (50_000, 30_000));
    x.s.set_opening_balance(Side::Supplier, &two, -7_000)
        .unwrap();
    let m = x.s.party(&two).unwrap();
    assert_eq!(
        (m.payable_paise, m.paid_ahead_paise, m.due_paise),
        (0, 7_000, 30_000)
    );
    assert!(m.party.is_supplier && m.party.is_customer);
    x.assert_sound();
}

#[test]
fn an_unfinished_purchase_is_kept() {
    let mut x = shop("regular");
    let p = x.product("Triphala", 90, 0, 0, "GST5");
    let sup = x.supplier("Agency", GUJARAT, None);
    assert!(x.s.kept_purchase().unwrap().is_none());
    let typed = x.buy(&sup, "A-1", &[(&p, 100, 50)]);
    x.s.keep_purchase(Some(&typed)).unwrap();
    let kept = x.s.kept_purchase().unwrap().unwrap();
    assert_eq!((kept.id, kept.ref_number), (typed.id, "A-1".to_string()));
    assert_eq!(kept.lines[0].qty_e3, 100_000);
    x.s.keep_purchase(None).unwrap();
    assert!(x.s.kept_purchase().unwrap().is_none());
}

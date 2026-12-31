//! Business scenarios of R2: returns, advances, orders, challans, refunds, expenses.
mod common;
use bos_compliance_in::SupplyReason;
use bos_documents::{DocStatus, DocType};
use bos_domain::*;
use bos_storage_sqlite::*;
use common::*;

fn code<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().code().0
}

fn pay(s: &Store, method: &str, paise: i64) -> PaymentInput {
    PaymentInput {
        id: s.new_id(),
        method: method.into(),
        amount_paise: paise,
        ..Default::default()
    }
}

fn note(x: &Shop, bill: &str, pick: &[(usize, i64)]) -> NoteInput {
    let lines = x.s.returnable(bill).unwrap();
    NoteInput {
        id: x.s.new_id(),
        bill_id: bill.into(),
        lines: pick
            .iter()
            .map(|(i, qty)| NoteLine {
                item_id: lines[*i].item_id.clone(),
                qty_e3: qty * 1000,
                restock: true,
                ..Default::default()
            })
            .collect(),
        reason: "returned".into(),
        ..Default::default()
    }
}

/// SPEC scenario 4 with test value V6: V1 returned one piece at a time.
#[test]
fn scenario_4_part_returns_add_up_to_the_bill() {
    let mut x = shop("regular");
    let p = x.product("Ashwagandha", 199, 120, 10, "MEDICINE");
    let c = x.party("Ramesh", Some("24"));
    let mut bill = x.bill(Some(&c), &[(&p, 3, 199)]);
    bill.lines[0].discount = Discount::Percent(RateBp(1000));
    x.s.finalize_bill(&bill).unwrap();
    let mut cgst = vec![];
    for left in [2, 1, 0] {
        let n = note(&x, &bill.id, &[(0, 1)]);
        let shown = x.s.preview_note(&n).unwrap();
        let done = x.s.save_note(&n).unwrap();
        assert_eq!(done.row.payable_paise, shown.payable);
        assert_eq!(done.print.doc_type, DocType::CreditNote);
        assert_eq!(done.print.against.unwrap().0, "A1/26-27/00001");
        cgst.push(done.print.cgst);
        assert_eq!(x.stock(&p), 10 - left);
        x.assert_sound();
    }
    assert_eq!(cgst, [448, 448, 447]);
    let raw = x.raw();
    // Sales and returns cancel out, tax and dues are zero, stock value is back.
    assert_eq!(account(&raw, "4000"), -53_730);
    assert_eq!(account(&raw, "4020"), 53_730);
    for zero in ["1100", "2000", "2100", "2110", "5000", "5900"] {
        assert_eq!(account(&raw, zero), 0, "{zero}");
    }
    assert_eq!(account(&raw, "1200"), 120_000);
    let end = x.s.bill(&bill.id).unwrap();
    assert_eq!((end.row.status, end.print.left), (DocStatus::Settled, 0));
    assert_eq!(x.s.party_money(&c).unwrap(), PartyMoney::default());
    let again = x.s.returnable(&bill.id).unwrap();
    assert_eq!((again[0].qty_left_e3, again[0].value_left), (0, 0));
    let mut n = note(&x, &bill.id, &[(0, 1)]);
    assert_eq!(code(x.s.save_note(&n)), "more_than_left");
    n.lines.clear();
    assert_eq!(code(x.s.save_note(&n)), "bill_empty");
    // The bill cannot be cancelled while its credit notes count.
    assert_eq!(code(x.s.cancel_bill(&bill.id, "x", None)), "has_follower");
}

#[test]
fn return_of_a_paid_bill_waits_as_credit_and_can_be_refunded() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.party("Ramesh", None);
    let mut b = x.bill(Some(&c), &[(&p, 4, 100)]);
    b.payments = vec![pay(&x.s, "cash", 20_000), pay(&x.s, "upi", 22_000)];
    assert_eq!(x.s.finalize_bill(&b).unwrap().row.status, DocStatus::Paid);

    // Damaged goods: money back, but nothing goes on the shelf.
    let mut n = note(&x, &b.id, &[(0, 1)]);
    n.lines[0].restock = false;
    let done = x.s.save_note(&n).unwrap();
    assert_eq!(
        (done.row.status, done.row.payable_paise),
        (DocStatus::CreditLeft, 10_500)
    );
    assert_eq!(x.stock(&p), 6);
    assert_eq!(x.s.party(&c).unwrap().advance_paise, 10_500);

    let too_much = pay(&x.s, "cash", 10_501);
    assert_eq!(
        code(x.s.refund(Side::Customer, &c, &too_much, "")),
        "payment_too_large"
    );
    let back = pay(&x.s, "cash", 500);
    x.s.refund(Side::Customer, &c, &back, "").unwrap();
    assert_eq!(account(&x.raw(), "1000"), 20_000 - 500);
    assert_eq!(code(x.s.cancel_bill(&n.id, "x", None)), "payment_refunded");
    // The rest pays the next bill.
    let mut next = x.bill(Some(&c), &[(&p, 1, 100)]);
    next.use_credit_paise = 10_000;
    let row = x.s.finalize_bill(&next).unwrap();
    assert_eq!(
        (row.row.status, row.row.paid_paise),
        (DocStatus::PartlyPaid, 10_000)
    );
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 0);
    x.assert_sound();

    // Undo everything, newest first. The credit comes back each time.
    x.s.cancel_bill(&next.id, "x", None).unwrap();
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 10_000);
    x.s.cancel_payment(&back.id, "wrong").unwrap();
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 10_500);
    x.s.cancel_bill(&n.id, "wrong", None).unwrap();
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 0);
    x.assert_sound();
}

#[test]
fn walk_in_returns_need_a_refund() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let mut b = x.bill(None, &[(&p, 2, 100)]);
    b.payments = vec![pay(&x.s, "cash", 21_000)];
    x.s.finalize_bill(&b).unwrap();
    let mut n = note(&x, &b.id, &[(0, 1)]);
    assert_eq!(code(x.s.save_note(&n)), "refund_needed");
    n.refund = Some(pay(&x.s, "cash", 10_500));
    x.s.save_note(&n).unwrap();
    assert_eq!(account(&x.raw(), "1000"), 10_500);
    x.assert_sound();
    // Cancelling the return also cancels its refund.
    x.s.cancel_bill(&n.id, "wrong", None).unwrap();
    assert_eq!((account(&x.raw(), "1000"), x.stock(&p)), (21_000, 8));
    x.assert_sound();
    assert_eq!(code(x.s.cancel_bill(&b.id, "x", None)), "refund_needed");
    let all = pay(&x.s, "cash", 21_000);
    x.s.cancel_bill(&b.id, "x", Some(&all)).unwrap();
    assert_eq!((account(&x.raw(), "1000"), x.stock(&p)), (0, 10));
    x.assert_sound();
}

/// SPEC scenario 3.
#[test]
fn scenario_3_advance_then_adjust() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 50, "GST5");
    let c = x.party("Ramesh", None);
    let advance = ReceiptInput {
        payment: pay(&x.s, "upi", 30_000),
        party_id: c.clone(),
        ..Default::default()
    };
    x.s.receive_payment(&advance).unwrap();
    x.s.receive_payment(&advance).unwrap();
    // An advance is money we owe, not income.
    let raw = x.raw();
    assert_eq!((account(&raw, "2000"), account(&raw, "4000")), (-30_000, 0));
    assert_eq!(
        x.s.payments(None, None, 9).unwrap()[0].number,
        "A1R/26-27/00001"
    );
    let mut b = x.bill(Some(&c), &[(&p, 2, 100)]);
    b.use_credit_paise = 21_000;
    assert_eq!(x.s.finalize_bill(&b).unwrap().row.status, DocStatus::Paid);
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 9_000);

    // Two more bills, then one payment that covers the oldest first.
    let (b1, b2) = (
        x.bill(Some(&c), &[(&p, 1, 100)]),
        x.bill(Some(&c), &[(&p, 1, 100)]),
    );
    x.s.finalize_bill(&b1).unwrap();
    x.s.finalize_bill(&b2).unwrap();
    x.s.receive_payment(&ReceiptInput {
        payment: pay(&x.s, "cash", 15_000),
        party_id: c.clone(),
        oldest_first: true,
        ..Default::default()
    })
    .unwrap();
    let status = |x: &Shop, id: &str| x.s.bill(id).unwrap().row.status;
    assert_eq!(
        (status(&x, &b1.id), status(&x, &b2.id)),
        (DocStatus::Paid, DocStatus::PartlyPaid)
    );
    // The code on a second print asks only for the rest.
    let print = x.s.bill(&b2.id).unwrap().print;
    assert_eq!(print.left, 6_000);
    x.s.use_advance(&b2.id, 6_000).unwrap();
    assert_eq!(status(&x, &b2.id), DocStatus::Paid);
    x.assert_sound();

    // A bounced payment makes the bill unpaid again.
    let paid = x.s.bill(&b1.id).unwrap().payments[0].id.clone();
    assert_eq!(code(x.s.cancel_payment(&paid, "")), "required");
    x.s.cancel_payment(&paid, "cheque bounced").unwrap();
    assert_eq!(
        code(x.s.cancel_payment(&paid, "again")),
        "payment_cancelled"
    );
    assert_eq!(status(&x, &b1.id), DocStatus::Unpaid);
    x.assert_sound();
    let mut card = pay(&x.s, "card", 100);
    card.reference = "4111 1111 1111 1111".into();
    assert_eq!(code(x.s.record_payment(&b1.id, &card)), "card_number");
}

/// SPEC scenario 6.
#[test]
fn scenario_6_order_reserves_stock_until_cancelled() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.party("Ramesh", None);
    let mut o = x.bill(Some(&c), &[(&p, 6, 100)]);
    o.doc_type = DocType::SalesOrder;
    let done = x.s.finalize_bill(&o).unwrap();
    assert_eq!(
        (done.row.number.as_str(), done.row.status),
        ("A1S/26-27/00001", DocStatus::Open)
    );
    let reserved = |x: &Shop| x.s.product(&p).unwrap().reserved_e3 / 1000;
    // Reserved, but still on the shelf and nothing in the ledger.
    assert_eq!((x.stock(&p), reserved(&x)), (10, 6));
    assert_eq!(count(&x.raw(), "journal_entries"), 1);

    let mut b = x.s.convert(&o.id, DocType::TaxInvoice).unwrap();
    b.lines[0].qty_e3 = 2_000;
    x.s.finalize_bill(&b).unwrap();
    assert_eq!((x.stock(&p), reserved(&x)), (8, 4));
    assert_eq!(x.s.bill(&o.id).unwrap().row.status, DocStatus::PartlyDone);
    assert_eq!(x.s.bill(&o.id).unwrap().linked[0].id, b.id);
    assert_eq!(code(x.s.cancel_bill(&o.id, "x", None)), "has_follower");
    x.assert_sound();
    x.s.cancel_bill(&b.id, "x", None).unwrap();
    assert_eq!((x.stock(&p), reserved(&x)), (10, 6));
    x.s.cancel_bill(&o.id, "customer changed his mind", None)
        .unwrap();
    assert_eq!((x.stock(&p), reserved(&x)), (10, 0));
    x.assert_sound();
}

#[test]
fn quotation_to_order_to_challan_to_bill_with_part_quantities() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.party("Ramesh", None);
    let mut q = x.bill(Some(&c), &[(&p, 7, 100)]);
    q.doc_type = DocType::Quotation;
    q.due_date = Some(x.s.today().add_days(7));
    q.discount = Discount::Amount(7_000);
    q.charges = vec![ChargeLine {
        name: "Packing".into(),
        amount_paise: 5_000,
        ..Default::default()
    }];
    x.s.finalize_bill(&q).unwrap();
    let o = x.s.convert(&q.id, DocType::SalesOrder).unwrap();
    x.s.finalize_bill(&o).unwrap();
    assert_eq!(x.s.bill(&q.id).unwrap().row.status, DocStatus::Done);
    let mut d = x.s.convert(&o.id, DocType::DeliveryChallan).unwrap();
    assert_eq!(d.discount, Discount::Amount(7_000));
    d.lines[0].qty_e3 = 5_000;
    x.s.finalize_bill(&d).unwrap();
    let raw = x.raw();
    // Goods left the shelf at cost, but there is no sale yet.
    assert_eq!(x.stock(&p), 5);
    assert_eq!(
        ["1200", "1210", "4000", "5000"].map(|a| account(&raw, a)),
        [30_000, 30_000, 0, 0]
    );
    x.assert_sound();

    let mut b = x.s.convert(&d.id, DocType::TaxInvoice).unwrap();
    assert_eq!(b.charges.len(), 1);
    b.lines[0].qty_e3 = 6_000;
    assert_eq!(code(x.s.finalize_bill(&b)), "more_than_left");
    b.lines[0].qty_e3 = 3_000;
    x.s.finalize_bill(&b).unwrap();
    // Billing a challan does not take the goods a second time.
    assert_eq!(x.stock(&p), 5);
    assert_eq!(["1210", "5000"].map(|a| account(&raw, a)), [12_000, 18_000]);
    x.assert_sound();
    // The other two pieces come back.
    x.s.close_document(&d.id, "not needed").unwrap();
    assert_eq!((x.stock(&p), account(&raw, "1210")), (7, 0));
    assert_eq!(x.s.bill(&d.id).unwrap().row.status, DocStatus::Closed);
    assert_eq!(code(x.s.close_document(&d.id, "again")), "not_open");
    x.assert_sound();
    // Cancelling the bill after that puts its goods on the shelf too.
    x.s.cancel_bill(&b.id, "x", None).unwrap();
    assert_eq!((x.stock(&p), account(&raw, "5000")), (10, 0));
    x.assert_sound();
    assert_eq!(code(x.s.convert(&b.id, DocType::SalesOrder)), "invalid");
}

/// A bill below 50 paise rounds to zero, but its tax entries still need their opposite.
#[test]
fn a_bill_that_rounds_to_zero_can_be_cancelled() {
    let mut x = shop("regular");
    let p = x.product("Neem", 1, 1, 10, "GST18");
    let mut b = x.bill(None, &[(&p, 1, 0)]);
    b.lines[0].unit_price_e4 = 3_500;
    assert_eq!(x.s.finalize_bill(&b).unwrap().row.payable_paise, 0);
    x.assert_sound();
    x.s.cancel_bill(&b.id, "x", None).unwrap();
    assert_eq!(account(&x.raw(), "4000"), 0);
    x.assert_sound();
}

#[test]
fn price_notes_change_money_but_not_stock() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST18");
    let c = x.party("Ramesh", Some("27"));
    let b = x.bill(Some(&c), &[(&p, 3, 100)]);
    x.s.finalize_bill(&b).unwrap();
    let mut n = note(&x, &b.id, &[(0, 3)]);
    n.kind = NoteKind::PriceCut;
    n.lines[0].change_e4 = 101 * 10_000;
    assert_eq!(code(x.s.save_note(&n)), "invalid");
    n.lines[0].change_e4 = 10 * 10_000;
    let cut = x.s.save_note(&n).unwrap();
    assert_eq!((cut.print.taxable, cut.print.igst), (3_000, 540));
    // A return after the price cut gives back only what was really paid.
    let ret = note(&x, &b.id, &[(0, 1)]);
    assert_eq!(x.s.save_note(&ret).unwrap().print.taxable, 9_000);
    let mut rise = note(&x, &b.id, &[(0, 2)]);
    rise.kind = NoteKind::PriceRise;
    rise.lines[0].change_e4 = 5 * 10_000;
    let up = x.s.save_note(&rise).unwrap();
    assert_eq!(
        (up.print.doc_type, up.row.payable_paise),
        (DocType::SalesDebitNote, 1_200)
    );
    assert_eq!(x.stock(&p), 8);
    x.assert_sound();
    x.s.cancel_bill(&up.row.id, "x", None).unwrap();
    x.s.cancel_bill(&ret.id, "x", None).unwrap();
    assert_eq!(x.stock(&p), 7);
    x.s.cancel_bill(&cut.row.id, "x", None).unwrap();
    x.s.cancel_bill(&b.id, "x", None).unwrap();
    assert_eq!(x.s.party_money(&c).unwrap(), PartyMoney::default());
    x.assert_sound();
}

#[test]
fn charges_split_payments_and_dues() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.party("Ramesh", None);
    x.s.set_opening_balance(Side::Customer, &c, 50_000).unwrap();
    let settings = DocSettings {
        upi_id: "asha@okaxis".into(),
        terms: "No return after 7 days".into(),
        due_days: Some(15),
        show_earlier_due: true,
        ..Default::default()
    };
    x.s.set_doc_settings(&settings).unwrap();
    let mut b = x.bill(Some(&c), &[(&p, 1, 100)]);
    b.charges = vec![
        ChargeLine {
            name: "Courier".into(),
            amount_paise: 5_000,
            ..Default::default()
        },
        ChargeLine {
            name: "Gift box".into(),
            amount_paise: 1_180,
            includes_tax: true,
            tax_category: "GST18".into(),
        },
    ];
    b.payments = vec![pay(&x.s, "cash", 10_000), pay(&x.s, "upi", 100)];
    let done = x.s.finalize_bill(&b).unwrap();
    // 100 + 50 at 5%, 10 at 18%.
    assert_eq!(
        (done.print.taxable, done.print.cgst, done.row.payable_paise),
        (16_000, 250 + 125 + 90, 16_900)
    );
    assert_eq!(account(&x.raw(), "4010"), -6_000);
    assert_eq!(done.print.extras.earlier_due, Some(50_000));
    assert_eq!(done.print.extras.upi_id, "asha@okaxis");
    assert_eq!(done.print.terms, "No return after 7 days");
    assert_eq!(done.row.due_date, Some(x.s.today().add_days(15)));
    assert_eq!(done.payments.len(), 2);
    // New settings do not change an old bill.
    x.s.set_doc_settings(&DocSettings::default()).unwrap();
    assert_eq!(x.s.bill(&b.id).unwrap().print, done.print);
    x.set_time(NOON + 16 * 86_400_000);
    assert_eq!(x.s.bill(&b.id).unwrap().row.status, DocStatus::Overdue);

    // The opening balance is the oldest due, and can only be changed while unused.
    x.s.set_opening_balance(Side::Customer, &c, 40_000).unwrap();
    assert_eq!(x.s.opening_balance(Side::Customer, &c).unwrap(), 40_000);
    assert_eq!(
        x.s.unpaid_bills(Side::Customer, &c).unwrap()[0].doc_type,
        DocType::OpeningDue
    );
    x.s.receive_payment(&ReceiptInput {
        payment: pay(&x.s, "bank", 41_000),
        party_id: c.clone(),
        oldest_first: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        code(x.s.set_opening_balance(Side::Customer, &c, 0)),
        "opening_used"
    );
    // The last rupees are given up.
    x.s.write_off(&b.id, "small rest").unwrap();
    assert_eq!(x.s.party_money(&c).unwrap(), PartyMoney::default());
    assert_eq!(account(&x.raw(), "5020"), 5_800);
    x.assert_sound();
    // Cancelling the bill also takes the write-off back; the money stays as advance.
    x.s.cancel_bill(&b.id, "x", None).unwrap();
    assert_eq!(account(&x.raw(), "5020"), 0);
    assert_eq!(x.s.party_money(&c).unwrap().advance_paise, 11_100);
    x.assert_sound();
}

#[test]
fn drafts_have_no_number_and_no_effect() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.party("Ramesh", None);
    let mut b = x.bill(Some(&c), &[(&p, 2, 100)]);
    b.payments = vec![pay(&x.s, "cash", 100)];
    let before = count(&x.raw(), "audit_logs");
    x.s.save_draft(&b).unwrap();
    b.lines[0].qty_e3 = 3_000;
    x.s.save_draft(&b).unwrap();
    let rows = x.s.drafts().unwrap();
    assert_eq!(
        (rows.len(), rows[0].title.as_str(), rows[0].payable_paise),
        (1, "Ramesh", 31_500)
    );
    assert_eq!((x.stock(&p), count(&x.raw(), "documents")), (10, 0));
    assert_eq!(count(&x.raw(), "audit_logs"), before);
    let back = x.s.draft(&b.id).unwrap();
    assert!(back.payments.is_empty());
    x.s.finalize_bill(&back).unwrap();
    assert!(x.s.drafts().unwrap().is_empty());
    assert_eq!(code(x.s.save_draft(&back)), "invalid");
    let copy = x.s.duplicate(&b.id).unwrap();
    assert_ne!(copy.id, b.id);
    assert_eq!((copy.lines[0].qty_e3, copy.party_id), (3_000, Some(c)));
}

#[test]
fn sez_and_export() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let c = x.s.new_id();
    x.s.save_party(&PartyInput {
        id: c.clone(),
        name: "Dubai Herbs".into(),
        gst_treatment: "export".into(),
        ..Default::default()
    })
    .unwrap();
    let mut b = x.bill(Some(&c), &[(&p, 1, 100)]);
    assert_eq!(code(x.s.finalize_bill(&b)), "required");
    b.zero_rated_with_tax = true;
    let done = x.s.finalize_bill(&b).unwrap();
    assert_eq!(
        (done.print.igst, done.print.zero_rated.as_str()),
        (500, "export_with_tax")
    );
    let mut shop = business("regular");
    shop.lut = "AD240326000001X".into();
    x.s.update_business(&shop).unwrap();
    let b = x.bill(Some(&c), &[(&p, 1, 100)]);
    assert_eq!(
        x.s.preview_bill(&b).unwrap().reason,
        SupplyReason::ExportWithoutTax
    );
    let done = x.s.finalize_bill(&b).unwrap();
    // Zero-rated without tax is still a tax invoice.
    assert_eq!(
        (
            done.print.doc_type,
            done.print.igst,
            done.print.place_of_supply.as_str()
        ),
        (DocType::TaxInvoice, 0, "96")
    );
    x.assert_sound();
}

#[test]
fn second_gstin_has_its_own_numbers_and_stock() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    let b = x.bill(None, &[(&p, 1, 100)]);
    x.s.finalize_bill(&b).unwrap();
    let mut place = business("regular");
    place.name = "Mumbai".into();
    assert_eq!(code(x.s.add_branch(&place)), "required");
    place.gstin = "27AAPFU0939F1ZV".into();
    place.state_code = None;
    place.address = "Dadar".into();
    let id = x.s.add_branch(&place).unwrap();
    assert_eq!(code(x.s.add_branch(&place)), "gstin_exists");
    let first = x.s.branches().unwrap()[0].id.clone();
    x.s.switch_branch(&id).unwrap();
    assert_eq!(x.stock(&p), 0);
    x.s.adjust_stock(&p, Qty::whole(4), "sent from Surat")
        .unwrap();
    let m = x.bill(None, &[(&p, 1, 100)]);
    let done = x.s.finalize_bill(&m).unwrap();
    assert_eq!(done.row.number, "A1/26-27/00001");
    assert_eq!(
        (
            done.print.seller.gstin.as_str(),
            done.print.seller.address.as_str()
        ),
        ("27AAPFU0939F1ZV", "Dadar")
    );
    assert_eq!(x.s.bills(&BillFilter::default(), None, 9).unwrap().len(), 1);
    assert_eq!(code(x.s.cancel_bill(&b.id, "x", None)), "other_branch");
    x.s = open(&x.path, &x.env);
    assert_eq!(x.stock(&p), 3);
    x.s.switch_branch(&first).unwrap();
    assert_eq!(x.stock(&p), 9);
    x.assert_sound();
}

#[test]
fn expenses_post_and_cancel() {
    let mut x = shop("regular");
    let head = x.s.add_expense_head("Vaidya fees").unwrap();
    assert_eq!(x.s.add_expense_head("vaidya fees").unwrap(), head);
    let e = ExpenseInput {
        payment: pay(&x.s, "cash", 25_000),
        head: head.clone(),
        paid_to: "Dr. Mehta".into(),
        date: Some(x.s.today().add_days(-2)),
        ..Default::default()
    };
    x.s.save_expense(&e).unwrap();
    x.s.save_expense(&e).unwrap();
    let raw = x.raw();
    assert_eq!(
        (account(&raw, &head), account(&raw, "1000")),
        (25_000, -25_000)
    );
    let mut future = e.clone();
    future.payment.id = x.s.new_id();
    future.date = Some(x.s.today().add_days(1));
    assert_eq!(code(x.s.save_expense(&future)), "invalid");
    x.s.cancel_expense(&e.payment.id, "twice").unwrap();
    assert_eq!(
        code(x.s.cancel_expense(&e.payment.id, "twice")),
        "not_found"
    );
    assert_eq!(account(&raw, &head), 0);
    assert!(x.s.expenses(None, 9).unwrap()[0].cancelled);
    x.assert_sound();
}

/// A crash or full disk at any table must leave no trace of the action.
#[test]
fn a_failure_at_any_step_of_the_new_actions_saves_nothing() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 500, "GST5");
    let c = x.party("Ramesh", None);
    let other = x.party("Meena", None);
    let raw = x.raw();
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let all =
        |raw: &rusqlite::Connection| -> Vec<i64> { tables.iter().map(|t| count(raw, t)).collect() };
    let mut hits = 0;
    for table in &tables {
        // A paid bill and a challan to work on.
        let mut b = x.bill(Some(&c), &[(&p, 3, 100)]);
        b.payments = vec![pay(&x.s, "cash", 31_500)];
        x.s.finalize_bill(&b).unwrap();
        let mut d = x.bill(Some(&c), &[(&p, 2, 100)]);
        d.doc_type = DocType::DeliveryChallan;
        x.s.finalize_bill(&d).unwrap();
        for action in 0..6 {
            let mut n = note(&x, &b.id, &[(0, 1)]);
            n.refund = Some(pay(&x.s, "cash", 10_500));
            let next = x.s.convert(&d.id, DocType::TaxInvoice);
            let receipt = ReceiptInput {
                payment: pay(&x.s, "upi", 500),
                party_id: c.clone(),
                oldest_first: true,
                ..Default::default()
            };
            let spent = ExpenseInput {
                payment: pay(&x.s, "cash", 700),
                head: "6010".into(),
                ..Default::default()
            };
            let run = |x: &mut Shop| match action {
                0 => x.s.finalize_bill(next.as_ref().unwrap()).map(|_| ()),
                1 => x.s.receive_payment(&receipt),
                2 => x.s.save_note(&n).map(|_| ()),
                3 => x.s.save_expense(&spent),
                4 => x.s.set_opening_balance(Side::Customer, &other, 1_000),
                _ => {
                    let id = &next.as_ref().map_or(b.id.clone(), |b| b.id.clone());
                    x.s.cancel_bill(id, "test", None)
                }
            };
            let (before, stock) = (all(&raw), x.stock(&p));
            raw.execute_batch(&format!(
                "CREATE TRIGGER boom BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'boom'); END;"
            ))
            .unwrap();
            let result = run(&mut x);
            raw.execute_batch("DROP TRIGGER boom").unwrap();
            if let Err(e) = result {
                assert!(
                    e.to_string().contains("boom") || action == 5,
                    "{table} {action}: {e}"
                );
                assert_eq!(
                    (all(&raw), x.stock(&p)),
                    (before, stock),
                    "{table} {action}"
                );
                hits += 1;
                if action < 5 {
                    run(&mut x).unwrap();
                }
            }
        }
        x.assert_sound();
    }
    assert!(hits > 40, "only {hits} failures were tried");
}

/// The books still agree after thousands of random actions on every kind of document.
#[test]
fn random_documents_keep_the_books_right() {
    let mut x = shop("regular");
    let products: Vec<String> = (0..8)
        .map(|i| {
            x.product(
                &format!("P{i}"),
                50 + i * 37,
                21 + i * 17,
                500,
                ["GST5", "GST18", "EXEMPT", "GST3"][i as usize % 4],
            )
        })
        .collect();
    let parties: Vec<String> = (0..4)
        .map(|i| x.party(&format!("C{i}"), [None, Some("24"), Some("27")][i % 3]))
        .collect();
    let mut seed = 7u64;
    let mut r = move |n: i64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as i64) % n
    };
    use DocType::*;
    let (mut docs, mut bills, mut moneys): (Vec<String>, Vec<String>, Vec<String>) =
        (vec![], vec![], vec![]);
    let (mut done, mut refused) = (0, std::collections::BTreeMap::<&str, i32>::new());
    for step in 0..6_000 {
        let any = |v: &[String], n: i64| v[n as usize % v.len()].clone();
        let method = ["cash", "upi", "bank", "cheque"][r(4) as usize];
        let result: Result<()> = match r(12) {
            0..=3 => {
                let items: Vec<_> = (0..1 + r(3))
                    .map(|_| (products[r(8) as usize].as_str(), 1 + r(6), 1 + r(300)))
                    .collect();
                let mut b = x.bill(parties.get(r(5) as usize).map(String::as_str), &items);
                b.doc_type = [
                    TaxInvoice,
                    TaxInvoice,
                    Quotation,
                    SalesOrder,
                    DeliveryChallan,
                ][r(5) as usize];
                for l in &mut b.lines {
                    l.free_qty_e3 = r(2) * 500;
                    l.price_includes_tax = r(2) == 0;
                    l.discount = Discount::Percent(RateBp(r(3) * 700));
                }
                if r(3) == 0 {
                    b.charges.push(ChargeLine {
                        name: "Courier".into(),
                        amount_paise: 1 + r(9_000),
                        ..Default::default()
                    });
                }
                if b.doc_type == TaxInvoice && r(2) == 0 {
                    b.payments = vec![pay(&x.s, method, 1 + r(20_000))];
                }
                let res = x.s.finalize_bill(&b).map(|_| ());
                if res.is_ok() {
                    if b.doc_type == TaxInvoice {
                        bills.push(b.id)
                    } else {
                        docs.push(b.id)
                    }
                }
                res
            }
            4 | 5 if !docs.is_empty() => {
                x.s.convert(
                    &any(&docs, r(1 << 20)),
                    [SalesOrder, DeliveryChallan, TaxInvoice][r(3) as usize],
                )
                .and_then(|mut b| {
                    if r(2) == 0 {
                        b.lines[0].qty_e3 = (b.lines[0].qty_e3 / 2).max(1);
                        b.lines[0].discount = Discount::None;
                    }
                    x.s.finalize_bill(&b)?;
                    if b.doc_type == TaxInvoice {
                        bills.push(b.id)
                    } else {
                        docs.push(b.id)
                    }
                    Ok(())
                })
            }
            6 | 7 if !bills.is_empty() => {
                let bill = any(&bills, r(1 << 20));
                let lines = x.s.returnable(&bill).unwrap();
                let l = &lines[r(lines.len() as i64) as usize];
                let mut n = NoteInput {
                    id: x.s.new_id(),
                    kind: [
                        NoteKind::Return,
                        NoteKind::Return,
                        NoteKind::PriceCut,
                        NoteKind::PriceRise,
                    ][r(4) as usize],
                    lines: vec![NoteLine {
                        item_id: l.item_id.clone(),
                        qty_e3: if r(2) == 0 {
                            l.qty_left_e3
                        } else {
                            1 + r(l.qty_left_e3.max(1))
                        },
                        free_qty_e3: l.free_left_e3 * r(2),
                        change_e4: 1 + r(200_000),
                        restock: r(4) > 0,
                        ..Default::default()
                    }],
                    with_charges: r(3) == 0,
                    bill_id: bill.clone(),
                    reason: "random".into(),
                    refund: None,
                };
                if n.kind != NoteKind::PriceRise
                    && let Ok(t) = x.s.preview_note(&n)
                {
                    let open = t.payable - t.against_bill;
                    if open > 0 && (r(2) == 0 || x.s.bill(&bill).unwrap().party_id.is_none()) {
                        n.refund = Some(pay(&x.s, method, open));
                    }
                }
                let res = x.s.save_note(&n).map(|_| ());
                if res.is_ok() {
                    docs.push(n.id)
                }
                res
            }
            8 => {
                let p = pay(&x.s, method, 1 + r(40_000));
                let id = p.id.clone();
                let res = x.s.receive_payment(&ReceiptInput {
                    payment: p,
                    party_id: any(&parties, r(9)),
                    oldest_first: r(3) > 0,
                    ..Default::default()
                });
                if res.is_ok() {
                    moneys.push(id)
                }
                res
            }
            9 => {
                let p = pay(&x.s, method, 1 + r(3_000));
                let id = p.id.clone();
                let res = x.s.refund(Side::Customer, &any(&parties, r(9)), &p, "");
                if res.is_ok() {
                    moneys.push(id)
                }
                res
            }
            10 if !moneys.is_empty() => x.s.cancel_payment(&any(&moneys, r(1 << 20)), "random"),
            _ if !docs.is_empty() && !bills.is_empty() => {
                let id = if r(2) == 0 {
                    any(&docs, r(1 << 20))
                } else {
                    any(&bills, r(1 << 20))
                };
                match r(4) {
                    0 => x.s.close_document(&id, "random"),
                    1 => x.s.write_off(&id, "random"),
                    _ => {
                        let row = x.s.bill(&id).unwrap();
                        let paid: i64 = row
                            .payments
                            .iter()
                            .filter(|p| p.kind == ReceiptVoucher)
                            .map(|p| p.amount_paise)
                            .sum();
                        let refund =
                            (row.party_id.is_none() && paid > 0 && !row.row.doc_type.is_credit())
                                .then(|| pay(&x.s, method, paid));
                        x.s.cancel_bill(&id, "random", refund.as_ref())
                    }
                }
            }
            _ => Ok(()),
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => {
                assert_ne!(e.code().0, "internal", "step {step}: {e}");
                *refused.entry(e.code().0).or_default() += 1;
            }
        }
        if step % 1_000 == 999 {
            x.assert_sound();
        }
    }
    assert!(done > 3_500, "{done} done, refused: {refused:?}");
    x.assert_sound();
    reports_agree(&x, &parties);
}

/// Sum of a column, found by its title.
fn sum(r: &bos_reports::Report, column: &str) -> i64 {
    let i = r.columns.iter().position(|c| c.key == column).unwrap();
    let value = |c: &bos_reports::Cell| match c {
        bos_reports::Cell::Money(v) | bos_reports::Cell::Count(v) => *v,
        _ => 0,
    };
    let sum = r.rows.iter().map(|r| value(&r.cells[i])).sum();
    if !r.totals.is_empty() {
        assert_eq!(value(&r.totals[i]), sum, "{} {column}", r.key);
    }
    sum
}

/// Every report is another view of the same ledger.
fn reports_agree(x: &Shop, parties: &[String]) {
    let today = x.s.today();
    let get = |key: &str| x.s.report(key, today.add_days(-30), today, true).unwrap();
    let raw = x.raw();
    let ledger = |codes: &[&str]| -codes.iter().map(|c| account(&raw, c)).sum::<i64>();
    // Reports about other subjects are empty here, but they must run.
    for r in report_list() {
        let may_be_empty = !["sales", "gst"].contains(&r.group) || r.key == "gst-inward";
        assert!(
            !get(r.key).rows.is_empty() || may_be_empty,
            "{} is empty",
            r.key
        );
    }
    let register = get("sales-register");
    let income = ["4000", "4010", "4020"];
    assert_eq!(sum(&register, "taxable"), ledger(&income));
    assert_eq!(sum(&register, "cgst"), ledger(&["2100"]));
    assert_eq!(sum(&register, "igst"), ledger(&["2120"]));
    let days = get("day-summary");
    assert_eq!(
        sum(&days, "sales") - sum(&days, "returns"),
        sum(&register, "total")
    );
    assert_eq!(sum(&days, "cash-change"), -ledger(&["1000"]));
    assert_eq!(sum(&get("month-summary"), "sales"), sum(&days, "sales"));
    let bills = get("profit-by-bill");
    assert_eq!(sum(&bills, "taxable"), ledger(&income));
    let customers = get("sales-by-customer");
    assert_eq!(sum(&customers, "total"), sum(&register, "total"));
    let rates = get("gst-rates");
    assert_eq!(sum(&rates, "taxable"), ledger(&income));
    assert_eq!(sum(&rates, "tax"), ledger(&["2100", "2110", "2120"]));
    let products = get("sales-by-product");
    assert_eq!(sum(&products, "taxable"), sum(&get("hsn"), "taxable"));
    assert_eq!(sum(&products, "cost"), sum(&bills, "cost"));
    assert_eq!(sum(&get("stock"), "stock-value"), -ledger(&["1200"]));
    let dues = get("dues");
    assert_eq!(
        (sum(&dues, "due"), sum(&dues, "advance")),
        (-ledger(&["1100"]), ledger(&["2000"]))
    );
    let money = get("payments");
    assert_eq!(
        sum(&money, "amount"),
        -ledger(&["1000", "1010", "1020", "1030", "1040"])
    );
    let month = x.s.month().unwrap();
    let net = sum(&get("profit-loss"), "amount");
    assert_eq!(month.net_profit, Some(net));
    let home = x.s.home().unwrap();
    assert_eq!(
        (home.receivable, home.advances),
        (sum(&dues, "due"), sum(&dues, "advance"))
    );
    assert_eq!(home.sales_today, sum(&register, "total"));
    for p in parties {
        let r = x.s.statement(Side::Customer, p, today, today).unwrap();
        let m = x.s.party_money(p).unwrap();
        let closing = r.totals.last().unwrap();
        assert_eq!(
            *closing,
            bos_reports::Cell::Money(m.due_paise - m.advance_paise)
        );
    }
    let all = x.s.export_tables().unwrap();
    let ledger = all.iter().find(|r| r.key == "ledger").unwrap();
    assert_eq!(sum(ledger, "debit"), sum(ledger, "credit"));
    bos_reports::to_xlsx(&all, &|k| k.to_string()).unwrap();
}

#[test]
fn statement_and_periods() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 50, "GST5");
    let c = x.party("Ramesh", None);
    let day = 86_400_000;
    for (ago, qty) in [(40, 1), (20, 2), (0, 3)] {
        x.set_time(NOON - ago * day);
        let b = x.bill(Some(&c), &[(&p, qty, 100)]);
        x.s.finalize_bill(&b).unwrap();
    }
    x.s.receive_payment(&ReceiptInput {
        payment: pay(&x.s, "cash", 20_000),
        party_id: c.clone(),
        oldest_first: true,
        ..Default::default()
    })
    .unwrap();
    let today = x.s.today();
    let r =
        x.s.statement(Side::Customer, &c, today.add_days(-25), today)
            .unwrap();
    let text: Vec<String> = r
        .rows
        .iter()
        .chain([&bos_reports::Row {
            cells: r.totals.clone(),
            id: None,
        }])
        .map(|r| {
            r.cells
                .iter()
                .map(|c| c.show(&|k| k.into()))
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect();
    assert_eq!(
        text,
        [
            "05-12-2026||opening-balance||||105.00",
            "10-12-2026|A1/26-27/00002|tax-invoice||210.00||315.00",
            "30-12-2026|A1/26-27/00003|tax-invoice||315.00||630.00",
            "30-12-2026|A1R/26-27/00001|receipt-voucher|||200.00|430.00",
            "closing-balance||||525.00|200.00|430.00",
        ]
    );
    // The first bill is 40 days old, but the payment covered it.
    let dues = x.s.report("dues", today, today, false).unwrap();
    assert_eq!(
        (sum(&dues, "days-0-30"), sum(&dues, "days-31-60")),
        (43_000, 0)
    );
    let r =
        x.s.report("sales-register", today.add_days(-19), today, true)
            .unwrap();
    assert_eq!(
        (sum(&r, "total"), &r.previous[9]),
        (31_500, &bos_reports::Cell::Money(21_000))
    );
    assert_eq!(
        code(x.s.report("sales-register", today, today.add_days(-1), false)),
        "invalid"
    );
    let m = x.s.month().unwrap();
    assert_eq!(
        (m.sales, m.gross_profit, m.received),
        (52_500, Some(50_000 - 30_000), 20_000)
    );
}

/// Every word of every report has a translation.
#[test]
fn report_words_exist() {
    use bos_render::Language;
    let path = temp_db();
    let env = env(4);
    create_demo(&path, &KEY, Box::new(env.clone())).unwrap();
    let x = Shop {
        s: open(&path, &env),
        env,
        path,
    };
    let today = x.s.today();
    let party = x.s.parties(Side::Customer, "", None, 1).unwrap()[0]
        .party
        .id
        .clone();
    let mut all = x.s.export_tables().unwrap();
    all.push(x.s.statement(Side::Customer, &party, today, today).unwrap());
    for r in report_list() {
        let report =
            x.s.report(r.key, today.add_days(-40), today, false)
                .unwrap();
        assert!(
            !report.rows.is_empty() || r.key == "dead-stock",
            "{}: no sample",
            r.key
        );
        all.push(report);
    }
    for a in x.s.accounts().unwrap() {
        all.push(
            x.s.account_statement(&a.id, today.add_days(-40), today)
                .unwrap(),
        );
    }
    let mut words: std::collections::BTreeSet<String> = ["cash", "upi", "bank", "card", "cheque"]
        .map(String::from)
        .into();
    for r in &all {
        words.insert(r.key.into());
        words.extend(r.columns.iter().map(|c| c.key.to_string()));
        for c in r.rows.iter().flat_map(|r| &r.cells).chain(&r.totals) {
            if let bos_reports::Cell::Label(k) = c
                && !k.is_empty()
                && !k.starts_with("Demo")
                && !k.starts_with("DEMO")
            {
                words.insert(k.clone());
            }
        }
    }
    words.extend(bos_ledger::CHART.iter().map(|c| format!("account-{}", c.1)));
    words.extend(report_list().iter().map(|r| r.group.to_string()));
    words.extend(
        bos_ledger::BOOK_HEADS
            .iter()
            .map(|c| format!("account-{}", c.0)),
    );
    words.extend(
        bos_ledger::EXPENSE_HEADS
            .iter()
            .map(|c| format!("account-{}", c.0)),
    );
    let missing: Vec<_> = words
        .iter()
        .filter(|w| {
            (Language::English.text(w) == **w && **w != "free") || Language::HINDI.text(w) == **w
        })
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

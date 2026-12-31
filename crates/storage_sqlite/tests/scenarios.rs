//! Business scenarios from SPEC section 29 that belong to R1.
mod common;
use bos_compliance_in::SupplyReason;
use bos_documents::{DocStatus, DocType};
use bos_domain::*;
use bos_storage_sqlite::*;
use common::*;

fn code<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().code().0
}

#[test]
fn scenario_1_invoice_changes_stock_ledger_and_dues_once() {
    let mut x = shop("regular");
    let p = x.product("Ashwagandha", 199, 120, 10, "MEDICINE");
    let c = x.party("Ramesh", Some("24"));
    let mut bill = x.bill(Some(&c), &[(&p, 3, 199)]);
    bill.lines[0].discount = Discount::Percent(RateBp(1000));

    let preview = x.s.preview_bill(&bill).unwrap();
    assert_eq!(
        (preview.calc.payable, preview.reason),
        (56_400, SupplyReason::SameState)
    );
    let done = x.s.finalize_bill(&bill).unwrap();
    // A second tap on Save sends the same id.
    assert_eq!(
        x.s.finalize_bill(&bill).unwrap().row.number,
        done.row.number
    );

    assert_eq!(done.row.number, "A1/26-27/00001");
    assert_eq!(done.row.date.to_string(), "2026-12-30");
    assert_eq!(done.print.doc_type, DocType::TaxInvoice);
    assert_eq!(x.stock(&p), 7);
    assert_eq!(x.s.party(&c).unwrap().due_paise, 56_400);
    let raw = x.raw();
    assert_eq!(count(&raw, "documents"), 1);
    let accounts = [
        "1100", "5900", "4000", "2100", "2110", "2120", "5000", "1200", "3000",
    ];
    assert_eq!(
        accounts.map(|a| account(&raw, a)),
        [
            56_400, 16, -53_730, -1_343, -1_343, 0, 36_000, 84_000, -120_000
        ]
    );
    let events: Vec<String> = raw
        .prepare("SELECT a.action FROM sync_outbox o JOIN audit_logs a ON a.id=o.event_id ORDER BY o.seq")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        events,
        [
            "business.created",
            "product.created",
            "party.created",
            "document.finalized"
        ]
    );
    assert_eq!(count(&raw, "audit_logs"), 4);
    x.assert_sound();

    // Close and open again: everything is still there.
    drop(raw);
    let again = open(&x.path, &x.env);
    assert_eq!(again.bill(&bill.id).unwrap().print, done.print);
}

#[test]
fn scenario_2_part_payment_then_full() {
    let mut x = shop("regular");
    let p = x.product("Triphala", 100, 60, 10, "GST5");
    let c = x.party("Meena", None);
    let bill = x.bill(Some(&c), &[(&p, 1, 100)]);
    x.s.finalize_bill(&bill).unwrap();
    let first = cash(&x.s, 40);
    x.s.record_payment(&bill.id, &first).unwrap();
    x.s.record_payment(&bill.id, &first).unwrap(); // double tap
    let d = x.s.bill(&bill.id).unwrap();
    assert_eq!(
        (d.row.status, d.row.paid_paise, d.payments.len()),
        (DocStatus::PartlyPaid, 4_000, 1)
    );
    assert_eq!(
        code(x.s.record_payment(&bill.id, &cash(&x.s, 66))),
        "payment_too_large"
    );
    let upi = PaymentInput {
        method: "upi".into(),
        ..cash(&x.s, 65)
    };
    x.s.record_payment(&bill.id, &upi).unwrap();
    assert_eq!(x.s.bill(&bill.id).unwrap().row.status, DocStatus::Paid);
    assert_eq!(x.s.party(&c).unwrap().due_paise, 0);
    assert_eq!(
        (account(&x.raw(), "1000"), account(&x.raw(), "1020")),
        (4_000, 6_500)
    );
    let h = x.s.home().unwrap();
    assert_eq!(
        (h.sales_today, h.received_today, h.receivable, h.bills_today),
        (10_500, 10_500, 0, 1)
    );
    x.assert_sound();
}

#[test]
fn scenario_5_cancel_keeps_number_and_reverses_everything() {
    let mut x = shop("regular");
    let p = x.product("Triphala", 100, 60, 10, "GST5");
    let c = x.party("Meena", None);
    let bill = x.bill(Some(&c), &[(&p, 4, 100)]);
    x.s.finalize_bill(&bill).unwrap();
    assert_eq!(code(x.s.cancel_bill(&bill.id, " ", None)), "required");
    x.s.cancel_bill(&bill.id, "wrong customer", None).unwrap();
    assert_eq!(
        code(x.s.cancel_bill(&bill.id, "again", None)),
        "bill_cancelled"
    );
    assert_eq!(
        code(x.s.record_payment(&bill.id, &cash(&x.s, 1))),
        "bill_cancelled"
    );
    let d = x.s.bill(&bill.id).unwrap();
    assert_eq!(
        (d.row.status, d.row.number.as_str()),
        (DocStatus::Cancelled, "A1/26-27/00001")
    );
    assert_eq!((x.stock(&p), x.s.party(&c).unwrap().due_paise), (10, 0));
    let raw = x.raw();
    for a in ["1100", "4000", "2100", "2110", "5000"] {
        assert_eq!(account(&raw, a), 0, "{a}");
    }
    x.assert_sound();
    let next = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(
        x.s.finalize_bill(&next).unwrap().row.number,
        "A1/26-27/00002"
    );

    let mut paid = x.bill(None, &[(&p, 1, 100)]);
    paid.payments = vec![cash(&x.s, 105)];
    x.s.finalize_bill(&paid).unwrap();
    assert_eq!(
        code(x.s.cancel_bill(&paid.id, "mistake", None)),
        "refund_needed"
    );
}

#[test]
fn scenario_13_tax_types() {
    let mut x = shop("regular");
    let med = x.product("Chyawanprash", 1000, 1, 100, "MEDICINE");
    let milk = x.product("Fresh herbs", 100, 1, 100, "EXEMPT");
    let far = x.party("Mumbai Traders", Some("27"));
    let inter = x.bill(Some(&far), &[(&med, 1, 1000)]);
    let d = x.s.finalize_bill(&inter).unwrap().print;
    assert_eq!(
        (d.igst, d.cgst, d.place_of_supply.as_str()),
        (5_000, 0, "27")
    );

    let mut incl = x.bill(None, &[(&med, 1, 525)]);
    incl.lines[0].price_includes_tax = true;
    let d = x.s.finalize_bill(&incl).unwrap().print;
    assert_eq!((d.taxable, d.cgst, d.sgst), (50_000, 1_250, 1_250));

    let exempt = x.bill(None, &[(&milk, 2, 100)]);
    let d = x.s.finalize_bill(&exempt).unwrap();
    assert_eq!(
        (d.print.doc_type, d.row.number.as_str()),
        (DocType::BillOfSupply, "A1B/26-27/00001")
    );
    let mixed = x.bill(None, &[(&milk, 1, 100), (&med, 1, 100)]);
    let d = x.s.finalize_bill(&mixed).unwrap().print;
    assert_eq!(
        (d.doc_type, d.taxable, d.cgst),
        (DocType::TaxInvoice, 20_000, 250)
    );
    x.assert_sound();

    let mut y = shop("composition");
    let p = y.product("Oil", 100, 1, 100, "GST18");
    let near = y.bill(None, &[(&p, 1, 100)]);
    let d = y.s.finalize_bill(&near).unwrap().print;
    assert!(d.composition && d.doc_type == DocType::BillOfSupply && d.payable == 10_000);
    let far = y.party("Mumbai Traders", Some("27"));
    let b = y.bill(Some(&far), &[(&p, 1, 100)]);
    assert_eq!(code(y.s.finalize_bill(&b)), "composition_inter_state");
}

#[test]
fn old_rate_applies_until_its_last_day() {
    let mut x = shop("regular");
    // 21 September 2025, 23:59 in India, then two minutes later.
    let last_minute = Date::new(2025, 9, 22).unwrap().days() * 86_400_000 - 330 * 60_000 - 60_000;
    x.set_time(last_minute);
    let p = x.product("Kwath", 100, 50, 10, "MEDICINE");
    let b = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(x.s.finalize_bill(&b).unwrap().print.cgst, 600);
    x.set_time(last_minute + 120_000);
    let b = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(x.s.finalize_bill(&b).unwrap().print.cgst, 250);
}

#[test]
fn scenario_19_financial_year_changes_at_midnight() {
    let mut x = shop("regular");
    let p = x.product("Kwath", 100, 50, 10, "GST5");
    let midnight = Date::new(2027, 4, 1).unwrap().days() * 86_400_000 - 330 * 60_000;
    x.set_time(midnight - 60_000);
    let b = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(x.s.finalize_bill(&b).unwrap().row.number, "A1/26-27/00001");
    x.set_time(midnight);
    let b = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(x.s.finalize_bill(&b).unwrap().row.number, "A1/27-28/00001");
    // The clock goes back into the old year.
    x.set_time(midnight - 60_000);
    let b = x.bill(None, &[(&p, 1, 100)]);
    assert_eq!(code(x.s.finalize_bill(&b)), "date_before_last_bill");
    assert_eq!(x.stock(&p), 8);
}

#[test]
fn stock_cannot_go_negative_without_a_reason() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 2, "GST5");
    let mut b = x.bill(None, &[(&p, 1, 50), (&p, 2, 50)]);
    assert_eq!(x.s.preview_bill(&b).unwrap().short, ["Neem"]);
    assert_eq!(code(x.s.finalize_bill(&b)), "not_enough_stock");
    assert_eq!(count(&x.raw(), "documents"), 0);
    b.oversell_reason = Some("counted by hand".into());
    x.s.finalize_bill(&b).unwrap();
    assert_eq!(x.stock(&p), -1);
    x.assert_sound();
    x.s.adjust_stock(&p, Qty::whole(5), "found in store room")
        .unwrap();
    assert_eq!(x.stock(&p), 4);
    x.s.cancel_bill(&b.id, "returned", None).unwrap();
    assert_eq!(x.stock(&p), 7);
    x.assert_sound();
    assert_eq!(
        code(x.s.adjust_stock(&p, Qty::whole(-8), "broken")),
        "not_enough_stock"
    );
}

#[test]
fn old_bills_keep_old_names_and_prices() {
    let mut x = shop("regular");
    let p = x.product("Neem", 50, 30, 5, "GST5");
    let c = x.party("Ramesh", None);
    let b = x.bill(Some(&c), &[(&p, 1, 50)]);
    let before = x.s.finalize_bill(&b).unwrap().print;
    x.s.save_product(&ProductInput {
        id: p.clone(),
        name: "Neem new".into(),
        unit: "BOX".into(),
        tax_category: "GST18".into(),
        track_stock: true,
        selling_price_e4: 990_000,
        ..Default::default()
    })
    .unwrap();
    x.s.save_party(&PartyInput {
        id: c.clone(),
        name: "Ramesh Patel".into(),
        ..Default::default()
    })
    .unwrap();
    x.s.update_business(&BusinessInput {
        name: "New name".into(),
        ..business("composition")
    })
    .unwrap();
    x.s.archive_product(&p).unwrap();
    assert_eq!(x.s.bill(&b.id).unwrap().print, before);
    assert!(x.s.products("neem", None, 10).unwrap().is_empty());
}

#[test]
fn checks_on_input() {
    let mut x = shop("regular");
    let id = x.s.new_id();
    let good = ProductInput {
        id,
        name: "Honey".into(),
        unit: "PCS".into(),
        tax_category: "GST5".into(),
        selling_price_e4: 1_000_000,
        mrp_paise: Some(10_500),
        barcode: "890123".into(),
        ..Default::default()
    };
    x.s.save_product(&good).unwrap();
    // 100 + 5% = 105 is allowed at MRP 105, not at MRP 104.
    let low = ProductInput {
        mrp_paise: Some(10_400),
        ..good.clone()
    };
    assert_eq!(code(x.s.save_product(&low)), "above_mrp");
    let twin = ProductInput {
        id: x.s.new_id(),
        ..good.clone()
    };
    assert_eq!(code(x.s.save_product(&twin)), "barcode_exists");
    let old = ProductInput {
        tax_category: "GST12".into(),
        ..good.clone()
    };
    assert_eq!(code(x.s.save_product(&old)), "no_tax_rate");
    assert_eq!(
        code(x.s.save_product(&ProductInput {
            name: " ".into(),
            ..good
        })),
        "required"
    );
    let mut b = x.bill(None, &[]);
    assert_eq!(code(x.s.finalize_bill(&b)), "bill_empty");
    b.party_id = Some("nobody".into());
    assert_eq!(code(x.s.finalize_bill(&b)), "not_found");

    let p = PartyInput {
        id: x.s.new_id(),
        name: "A".into(),
        phone: "+91 98250 12345".into(),
        ..Default::default()
    };
    x.s.save_party(&p).unwrap();
    assert_eq!(x.s.party(&p.id).unwrap().party.phone, "9825012345");
    let twin = PartyInput {
        id: x.s.new_id(),
        phone: "098250-12345".into(),
        ..p.clone()
    };
    assert_eq!(code(x.s.save_party(&twin)), "phone_exists");
    let bad = PartyInput {
        gstin: "27AAPFU0939F1ZW".into(),
        ..p
    };
    assert_eq!(code(x.s.save_party(&bad)), "gstin_checksum");
    assert_eq!(
        code(x.s.setup_business(&business("regular"))),
        "already_set_up"
    );
}

#[test]
fn search_and_paging() {
    let mut x = shop("regular");
    for i in 0..45 {
        x.product(&format!("Item {i:02}"), 10, 5, 1, "GST5");
    }
    let id = x.s.new_id();
    x.s.save_product(&ProductInput {
        id,
        name: "Turmeric 100g_50%".into(),
        name_alt: "हल्दी".into(),
        unit: "PCS".into(),
        tax_category: "GST5".into(),
        barcode: "8901".into(),
        ..Default::default()
    })
    .unwrap();
    for q in [
        "haldi",
        "HALDEE",
        "हल्दी",
        "tumeric".replace("tum", "turm").as_str(),
        "8901",
        "g_50%",
        "turm hal",
    ] {
        let r = x.s.products(q, None, 10).unwrap();
        assert_eq!(r.len(), 1, "{q}");
    }
    assert!(x.s.products("g%50", None, 10).unwrap().is_empty());
    assert_eq!(
        x.s.product_by_barcode("8901").unwrap().unwrap().0.name_alt,
        "हल्दी"
    );
    let (mut seen, mut last) = (0, None::<(String, String)>);
    loop {
        let page =
            x.s.products("", last.as_ref().map(|l| (l.0.as_str(), l.1.as_str())), 20)
                .unwrap();
        let Some(end) = page.last() else { break };
        seen += page.len();
        last = Some((end.name.clone(), end.id.clone()));
    }
    assert_eq!(seen, 46);
}

#[test]
fn pin_lock_counts_tries_across_restarts() {
    let mut x = shop("regular");
    x.s.set_pin("", "1234").unwrap();
    assert_eq!(code(x.s.set_pin("9999", "")), "wrong_pin");
    for _ in 0..4 {
        let _ = x.s.check_pin("0000");
    }
    let mut s = open(&x.path, &x.env);
    let Err(Error::WrongPin { wait_seconds }) = s.check_pin("1234") else {
        panic!("must wait")
    };
    assert!(wait_seconds > 0);
    x.env
        .now
        .fetch_add(31_000, std::sync::atomic::Ordering::SeqCst);
    s.check_pin("1234").unwrap();
    s.set_pin("1234", "").unwrap();
    assert!(!s.has_pin().unwrap());
}

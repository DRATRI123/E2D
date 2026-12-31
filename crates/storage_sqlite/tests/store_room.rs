//! Batches, expiry, units, sets, serial numbers, store rooms and counting.
mod common;
use bos_documents::DocType;
use bos_storage_sqlite::*;
use common::*;

/// Buys `qty` of a product in one batch at `rupees` each.
fn batch(x: &mut Shop, p: &str, no: &str, expires: Option<&str>, qty: i64, rupees: i64) {
    let sup = match x.s.parties(Side::Supplier, "", None, 1).unwrap().first() {
        Some(s) => s.party.id.clone(),
        None => x.supplier("Agency", "24AAACC1206D1ZM", None),
    };
    let mut b = x.buy(&sup, &format!("{no}-{}", x.s.new_id()), &[(p, qty, rupees)]);
    b.lines[0].batch = BatchInput {
        batch_no: no.into(),
        expires_on: expires.map(day),
        ..Default::default()
    };
    x.s.save_purchase(&b).unwrap();
}

fn left(x: &Shop, p: &str) -> Vec<(String, i64)> {
    let rows = x.s.batches(p, false).unwrap();
    rows.into_iter()
        .map(|b| (b.batch_no, b.qty_e3 / 1000))
        .collect()
}

#[test]
fn first_to_expire_is_sold_first() {
    let mut x = shop("regular");
    let p = x.product("Tablet", 10, 0, 0, "GST5");
    x.change(&p, |p| p.tracking = "expiry".into()).unwrap();
    let sup = x.supplier("Agency", "24AAACC1206D1ZM", None);
    let mut none = x.buy(&sup, "0", &[(&p, 1, 1)]);
    assert_eq!(code(x.s.save_purchase(&none)), "required");
    none.lines[0].batch.batch_no = "A".into();
    assert_eq!(code(x.s.save_purchase(&none)), "required");
    batch(&mut x, &p, "late", Some("2028-01-31"), 10, 5);
    batch(&mut x, &p, "soon", Some("2027-02-28"), 10, 5);
    batch(&mut x, &p, "old", Some("2026-12-29"), 10, 5);
    // The same number with another date is a mistake.
    none.lines[0].batch = BatchInput {
        batch_no: " LATE".into(),
        expires_on: Some(day("2027-01-31")),
        ..Default::default()
    };
    assert_eq!(code(x.s.save_purchase(&none)), "batch_differs");

    let b = x.bill(None, &[(&p, 12, 10)]);
    let mut paid = b.clone();
    paid.payments = vec![PaymentInput {
        amount_paise: x.s.preview_bill(&b).unwrap().calc.payable,
        ..cash(&x.s, 0)
    }];
    let sold = x.s.finalize_bill(&paid).unwrap();
    assert_eq!(left(&x, &p), [("OLD".into(), 10), ("LATE".into(), 8)]);
    // Expired goods are not sold, and a pharmacy has no way around it.
    let party = x.party("Ravi", None);
    let mut b = x.bill(Some(&party), &[(&p, 9, 10)]);
    assert_eq!(x.s.preview_bill(&b).unwrap().expired, ["Tablet"]);
    assert_eq!(code(x.s.finalize_bill(&b)), "expired");
    b.expired_reason = Some("he insists".into());
    assert_eq!(code(x.s.finalize_bill(&b)), "expired");
    b.expired_reason = None;
    // A chosen batch, and one that was stopped.
    let rows = x.s.batches(&p, false).unwrap();
    let (old, late) = (rows[0].id.clone(), rows[1].id.clone());
    b.lines[0].qty_e3 = 1_000;
    b.lines[0].batch_id = Some(old.clone());
    assert_eq!(code(x.s.finalize_bill(&b)), "expired");
    let keep = BatchInput {
        batch_no: "LATE".into(),
        expires_on: Some(day("2028-01-31")),
        ..Default::default()
    };
    x.s.save_batch(&late, &keep, true).unwrap();
    b.lines[0].batch_id = None;
    assert_eq!(code(x.s.finalize_bill(&b)), "batch_blocked");
    x.s.save_batch(&late, &keep, false).unwrap();
    x.s.finalize_bill(&b).unwrap();
    assert_eq!(left(&x, &p)[1].1, 7);
    x.assert_sound();

    // A return goes back into the batches it came from, and cancelling too.
    let line = x.s.returnable(&sold.row.id).unwrap()[0].item_id.clone();
    let mut n = NoteInput {
        id: x.s.new_id(),
        bill_id: sold.row.id.clone(),
        lines: vec![NoteLine {
            item_id: line,
            qty_e3: 11_000,
            restock: true,
            ..Default::default()
        }],
        reason: "back".into(),
        ..Default::default()
    };
    n.refund = Some(PaymentInput {
        amount_paise: x.s.preview_note(&n).unwrap().payable,
        ..cash(&x.s, 0)
    });
    let note = x.s.save_note(&n).unwrap();
    assert_eq!(
        left(&x, &p),
        [("OLD".into(), 10), ("SOON".into(), 10), ("LATE".into(), 8)]
    );
    x.s.cancel_bill(&note.row.id, "no", None).unwrap();
    assert_eq!(left(&x, &p), [("OLD".into(), 10), ("LATE".into(), 7)]);
    x.assert_sound();

    // Expired goods leave the books as a loss.
    assert_eq!(x.s.expiring(30).unwrap().len(), 1);
    x.s.change_stock(&StockChange {
        product_id: p.clone(),
        change_e3: -10_000,
        why: StockReason::Expiry,
        reason: "expired".into(),
        batch_id: Some(old),
        ..Default::default()
    })
    .unwrap();
    assert_eq!((x.balance("5050"), x.stock(&p)), (5_000, 7));
    x.assert_sound();
}

#[test]
fn a_strip_is_ten_tablets_and_a_set_is_its_parts() {
    let mut x = shop("regular");
    let (tab, oil) = (
        x.product("Tablet", 2, 1, 100, "GST5"),
        x.product("Oil", 100, 60, 5, "GST5"),
    );
    x.change(&tab, |p| {
        p.units = vec![UnitRow {
            unit: "STRIP".into(),
            base_qty_e3: 10_000,
            barcode: "777".into(),
            selling_price_e4: Some(180_000),
        }];
        (p.mrp_paise, p.pack_base_e3) = (Some(2_100), 10_000);
    })
    .unwrap();
    let (found, unit) = x.s.product_by_barcode("777").unwrap().unwrap();
    assert_eq!((found.id.as_str(), unit.as_str()), (tab.as_str(), "STRIP"));
    let c = x.party("Ravi", None);
    let mut b = x.bill(Some(&c), &[(&tab, 3, 18), (&tab, 4, 2)]);
    b.lines[0].unit = "STRIP".into();
    let d = x.s.finalize_bill(&b).unwrap();
    assert_eq!(
        (x.stock(&tab), d.print.lines[0].unit.as_str()),
        (66, "STRIP")
    );
    // The MRP is printed on the strip: 21 with tax. 2.01 for one tablet is already above.
    b.id = x.s.new_id();
    b.lines[1].unit_price_e4 = 20_100;
    assert_eq!(code(x.s.finalize_bill(&b)), "above_mrp");
    b.lines[1].unit_price_e4 = 20_000;
    b.lines[0].qty_e3 = 7_000;
    assert_eq!(x.s.preview_bill(&b).unwrap().short, ["Tablet"]);
    // Order, challan and return keep the unit.
    let mut order = x.bill(Some(&c), &[(&tab, 2, 18)]);
    (order.doc_type, order.lines[0].unit) = (DocType::SalesOrder, "STRIP".into());
    let order = x.s.finalize_bill(&order).unwrap();
    assert_eq!(x.s.product(&tab).unwrap().reserved_e3, 20_000);
    let go =
        x.s.convert(&order.row.id, DocType::DeliveryChallan)
            .unwrap();
    let go = x.s.finalize_bill(&go).unwrap();
    assert_eq!(
        (x.stock(&tab), x.s.product(&tab).unwrap().reserved_e3),
        (46, 0)
    );
    x.assert_sound();
    x.s.close_document(&go.row.id, "not wanted").unwrap();
    assert_eq!(x.stock(&tab), 66);
    x.assert_sound();

    // A gift box: 20 tablets and one oil.
    let set = x.product("Gift box", 150, 0, 0, "GST5");
    x.change(&set, |p| {
        p.parts = vec![
            ComboPart {
                product_id: tab.clone(),
                qty_e3: 20_000,
                ..Default::default()
            },
            ComboPart {
                product_id: oil.clone(),
                qty_e3: 1_000,
                ..Default::default()
            },
        ];
    })
    .unwrap();
    let b = x.bill(Some(&c), &[(&set, 2, 150)]);
    let d = x.s.finalize_bill(&b).unwrap();
    assert_eq!((x.stock(&tab), x.stock(&oil)), (26, 3));
    assert_eq!(d.profit_paise, Some(30_000 - 2 * 8_000));
    x.assert_sound();
    let n = NoteInput {
        id: x.s.new_id(),
        bill_id: d.row.id.clone(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(&d.row.id).unwrap()[0].item_id.clone(),
            qty_e3: 1_000,
            restock: true,
            ..Default::default()
        }],
        reason: "back".into(),
        ..Default::default()
    };
    let note = x.s.save_note(&n).unwrap();
    assert_eq!((x.stock(&tab), x.stock(&oil)), (46, 4));
    x.s.cancel_bill(&note.row.id, "no", None).unwrap();
    x.s.cancel_bill(&d.row.id, "no", None).unwrap();
    assert_eq!((x.stock(&tab), x.stock(&oil)), (66, 5));
    x.assert_sound();
}

#[test]
fn every_piece_has_its_number() {
    let mut x = shop("regular");
    let p = x.product("Machine", 5_000, 0, 0, "GST5");
    x.change(&p, |p| p.tracking = "serial".into()).unwrap();
    let sup = x.supplier("Agency", "24AAACC1206D1ZM", None);
    let mut b = x.buy(&sup, "1", &[(&p, 2, 3_000)]);
    b.lines[0].serials = vec!["s1".into(), "S1".into()];
    assert_eq!(code(x.s.save_purchase(&b)), "serials_needed");
    b.lines[0].serials = vec!["s1".into(), "s2".into()];
    let bought = x.s.save_purchase(&b).unwrap();
    assert_eq!(x.s.serials(&p).unwrap(), ["S1", "S2"]);
    let c = x.party("Ravi", None);
    let mut b = x.bill(Some(&c), &[(&p, 1, 5_000)]);
    b.lines[0].serials = vec!["S9".into()];
    assert_eq!(code(x.s.finalize_bill(&b)), "not_enough_stock");
    b.lines[0].serials = vec!["s2".into()];
    let sold = x.s.finalize_bill(&b).unwrap();
    assert_eq!(x.s.serials(&p).unwrap(), ["S1"]);
    // Of both papers only the piece that can really come back is offered.
    let back = |id: &str| x.s.returnable(id).unwrap()[0].serials.clone();
    assert_eq!(back(&sold.row.id), ["S2"]);
    assert_eq!(back(&bought.row.id), ["S1"]);
    assert_eq!(
        code(x.s.cancel_bill(&bought.row.id, "no", None)),
        "not_enough_stock"
    );
    x.s.cancel_bill(&sold.row.id, "no", None).unwrap();
    assert_eq!(x.s.serials(&p).unwrap().len(), 2);
    x.s.cancel_bill(&bought.row.id, "no", None).unwrap();
    assert_eq!((x.s.serials(&p).unwrap().len(), x.stock(&p)), (0, 0));
    x.assert_sound();
}

#[test]
fn goods_move_between_rooms_and_are_counted() {
    let mut x = shop("regular");
    let p = x.product("Tablet", 10, 0, 0, "GST5");
    x.change(&p, |p| p.tracking = "batch".into()).unwrap();
    batch(&mut x, &p, "A", None, 10, 5);
    batch(&mut x, &p, "B", None, 10, 7);
    let shop_room = x.s.warehouses().unwrap()[0].id.clone();
    let godown = x.s.new_id();
    x.s.save_warehouse(&godown, "Godown").unwrap();
    let line = TransferLine {
        product_id: p.clone(),
        qty_e3: 12_000,
        ..Default::default()
    };
    let id = x.s.new_id();
    x.s.transfer(&id, &godown, std::slice::from_ref(&line), "", false)
        .unwrap();
    // On the way: in neither room, but still ours.
    assert_eq!(
        (x.stock(&p), x.balance("1200"), x.balance("1220")),
        (8, 4_800, 7_200)
    );
    x.assert_sound();
    x.s.receive_transfer(&id).unwrap();
    assert_eq!(code(x.s.receive_transfer(&id)), "not_found");
    assert_eq!((x.balance("1200"), x.balance("1220")), (12_000, 0));
    x.assert_sound();
    assert_eq!(left(&x, &p), [("B".into(), 8)]);
    x.s.switch_warehouse(&godown).unwrap();
    assert_eq!(left(&x, &p), [("A".into(), 10), ("B".into(), 2)]);
    // A bill from this room; cancelled from the other one, the goods return to where they were.
    let c = x.party("Ravi", None);
    let b = x.bill(Some(&c), &[(&p, 11, 10)]);
    let d = x.s.finalize_bill(&b).unwrap();
    assert_eq!(left(&x, &p), [("B".into(), 1)]);
    x.s.switch_warehouse(&shop_room).unwrap();
    x.s.cancel_bill(&d.row.id, "no", None).unwrap();
    assert_eq!(left(&x, &p), [("B".into(), 8)]);
    x.s.switch_warehouse(&godown).unwrap();
    assert_eq!(x.stock(&p), 12);
    x.assert_sound();

    // Counting: A has 9, B was not counted. A sale in between is not lost.
    let id = x.s.new_id();
    x.s.start_count(&id, "December").unwrap();
    let a = x.s.batches(&p, false).unwrap()[0].id.clone();
    x.s.count_item(&id, &p, &a, 4_000, true).unwrap();
    x.s.count_item(&id, &p, &a, 5_000, true).unwrap();
    let sheet = x.s.count_lines(&id).unwrap();
    assert_eq!(
        (sheet.len(), sheet[0].expected_e3, sheet[0].counted_e3),
        (2, 10_000, Some(9_000))
    );
    x.s.finish_count(&id).unwrap();
    assert_eq!(code(x.s.finish_count(&id)), "not_open");
    assert_eq!(left(&x, &p), [("A".into(), 9), ("B".into(), 2)]);
    x.assert_sound();
}

#[test]
fn first_in_first_out() {
    let mut x = shop("regular");
    x.s.set_costing(Costing::Fifo).unwrap();
    let p = x.product("Oil", 200, 0, 0, "GST5");
    let sup = x.supplier("Agency", "24AAACC1206D1ZM", None);
    for (n, cost) in [100, 120].iter().enumerate() {
        let b = x.buy(&sup, &n.to_string(), &[(&p, 10, *cost)]);
        x.s.save_purchase(&b).unwrap();
    }
    let c = x.party("Ravi", None);
    let d =
        x.s.finalize_bill(&x.bill(Some(&c), &[(&p, 12, 200)]))
            .unwrap();
    assert_eq!(d.profit_paise, Some(240_000 - 100_000 - 24_000));
    assert_eq!(x.balance("1200"), 96_000);
    x.assert_sound();
    x.s.cancel_bill(&d.row.id, "no", None).unwrap();
    x.assert_sound();
    // Locked until the next financial year.
    assert_eq!(code(x.s.set_costing(Costing::Average)), "costing_locked");
    x.set_time(NOON + 100 * 86_400_000);
    x.s.set_costing(Costing::Average).unwrap();
    x.assert_sound();
}

//! Bills from a table, pictures with records, scanning and own barcodes.
mod common;
use bos_reports::read::read;
use bos_storage_sqlite::*;
use common::*;

const FILE: &str = "Bill No,Customer,Item,Qty,Rate,Disc %,Paid by\n\
    1,Asha Stores,Neem Soap,2,,,\n\
    1,,Honey,1,150,10,\n\
    2,,neem soap,1,,,cash\n\
    3,Nobody,Honey,1,,,\n\
    4,98250 12345,Honey,0,,,\n\
    5,,Honey,99,,,upi\n\
    6,,Honey,3,,,upi\n";

fn options(t: &bos_reports::read::Table) -> ImportOptions {
    ImportOptions {
        columns: guess_columns(ImportKind::Bills, &t.headers),
        ..Default::default()
    }
}

#[test]
fn bills_from_a_table() {
    let mut x = shop("regular");
    x.product("Neem Soap", 50, 20, 10, "GST5");
    x.product("Honey", 160, 100, 5, "GST5");
    let asha = x.party("Asha Stores", None);
    let t = read(FILE.as_bytes()).unwrap();
    let o = options(&t);
    let missing: Vec<_> = import_fields(ImportKind::Bills)
        .into_iter()
        .zip(&o.columns)
        .filter(|c| c.1.is_none())
        .map(|c| c.0)
        .collect();
    assert_eq!(missing, ["unit"]);
    let seen = x.s.bulk_bills(&t, &o, false).unwrap();
    let errors: Vec<_> = seen.errors.iter().map(|e| (e.row, e.code)).collect();
    assert_eq!(
        errors,
        [(3, "not_found"), (4, "not_found"), (5, "not_enough_stock")]
    );
    // 1 + 3 pieces of honey fit into 5.
    let bills: Vec<_> = seen.bills.iter().map(|b| (b.row, b.lines)).collect();
    assert_eq!(bills, [(0, 2), (2, 1), (6, 1)]);
    assert!(seen.bills.iter().all(|b| b.number.is_empty()));
    assert_eq!(
        x.s.bills(&BillFilter::default(), None, 9).unwrap().len(),
        0,
        "a preview saves nothing"
    );

    let made = x.s.bulk_bills(&t, &o, true).unwrap();
    assert_eq!(made.bills.len(), 3);
    for (a, b) in seen.bills.iter().zip(&made.bills) {
        assert_eq!(a.payable, b.payable);
        assert!(!b.number.is_empty() && !b.already);
    }
    // The first bill is owed, the others are paid.
    assert_eq!(x.s.party(&asha).unwrap().due_paise, made.bills[0].payable);
    // The same file again makes nothing new.
    let again = x.s.bulk_bills(&t, &o, true).unwrap();
    assert!(again.bills.iter().all(|b| b.already));
    let numbers = |r: &BulkResult| r.bills.iter().map(|b| b.number.clone()).collect::<Vec<_>>();
    assert_eq!(numbers(&again), numbers(&made));
    x.assert_sound();
}

#[test]
fn pictures_with_records() {
    let mut x = shop("regular");
    let p = x.product("Honey", 160, 100, 5, "GST5");
    let d = x.s.finalize_bill(&x.bill(None, &[(&p, 1, 160)])).unwrap();
    let png = [&[0x89, b'P', b'N', b'G'][..], &[7; 50]].concat();
    let id =
        x.s.attach("document", &d.row.id, "delivery proof", &png)
            .unwrap();
    assert_eq!(
        x.s.attachments("document", &d.row.id).unwrap()[0].name,
        "delivery proof"
    );
    assert_eq!(x.s.attachment(&id).unwrap(), png);
    assert_eq!(
        code(x.s.attach("document", "nothing", "", &png)),
        "not_found"
    );
    assert_eq!(code(x.s.attach("users", &d.row.id, "", &png)), "invalid");
    assert_eq!(
        code(x.s.attach("document", &d.row.id, "", b"%PDF")),
        "invalid"
    );
    x.s.remove_attachment(&id).unwrap();
    assert!(x.s.attachments("document", &d.row.id).unwrap().is_empty());
}

#[test]
fn scale_labels_and_own_barcodes() {
    let mut x = shop("regular");
    let rice = x.product("Rice", 80, 50, 100, "GST5");
    let salt = x.product("Salt", 20, 10, 100, "GST5");
    x.change(&rice, |p| {
        p.barcode = "00042".into();
        p.unit = "kg".into();
    })
    .unwrap();
    // 21 + 00042 + 01250 + check digit: 1.250 kg.
    let label = "2100042012509";
    assert!(x.s.scan(label).unwrap().is_none(), "no scale is set up");
    let mut s = ScaleSettings {
        prefix: "21".into(),
        ..Default::default()
    };
    x.s.set_scale_settings(&s).unwrap();
    let hit = x.s.scan(label).unwrap().unwrap();
    assert_eq!(
        (hit.product.name.as_str(), hit.qty_e3),
        ("Rice", Some(1_250))
    );
    assert!(
        x.s.scan("2100042012508").unwrap().is_none(),
        "wrong check digit"
    );
    // The same digits as a price: 12.50 at 80.00 for a kilo.
    s.holds_price = true;
    x.s.set_scale_settings(&s).unwrap();
    assert_eq!(x.s.scan(label).unwrap().unwrap().qty_e3, Some(156));
    s.prefix = "31".into();
    assert_eq!(code(x.s.set_scale_settings(&s)), "invalid");

    assert_eq!(x.s.give_barcodes(&[rice.clone(), salt.clone()]).unwrap(), 1);
    let own = x.s.product(&salt).unwrap().barcode;
    assert_eq!(own.len(), 8);
    assert_eq!(x.s.scan(&own).unwrap().unwrap().product.id, salt);
    assert_eq!(x.s.products(&own, None, 5).unwrap().len(), 1);
    assert_eq!(x.s.product(&rice).unwrap().barcode, "00042");
}

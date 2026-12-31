//! Import with preview, column matching, error rows and undo.
mod common;
use bos_reports::read::read;
use bos_storage_sqlite::*;
use common::*;

const PRODUCTS: &str = "Item Name,GST %,Sale Price,MRP,Purchase Rate,Opening Stock,Bar code,HSN\n\
    Neem Soap,18%,100,120,60,10,8901,3401\n\
    Tulsi Drops,0.05,85.50,,50,2.5,8902,3004\n\
    ,5,10,,,,,\n\
    Bad Price,5,ten,,,,,\n\
    Too Dear,GST5,500,100,,,,\n\
    Same Code,5,10,,,,8901,\n\
    Honey,exempt / no gst,250,,,,,0409\n\
    Strange Tax,17,10,,,,,\n\
    neem soap,18,100,120,,,,\n";

#[test]
fn products_with_preview_errors_and_undo() {
    let mut x = shop("regular");
    let t = read(PRODUCTS.as_bytes()).unwrap();
    let columns = guess_columns(ImportKind::Products, &t.headers);
    let found: Vec<_> = import_fields(ImportKind::Products)
        .into_iter()
        .zip(&columns)
        .filter(|c| c.1.is_none())
        .collect();
    assert_eq!(found, [("name-alt", &None), ("unit", &None)]);
    let o = ImportOptions {
        columns,
        tax_category: "GST5".into(),
        price_includes_tax: false,
    };
    let tables = [
        "products",
        "inventory_movements",
        "audit_logs",
        "import_runs",
    ];
    let before = tables.map(|t| count(&x.raw(), t));
    let seen = x.s.import(ImportKind::Products, &t, &o, None).unwrap();
    assert_eq!(
        tables.map(|t| count(&x.raw(), t)),
        before,
        "a preview saves nothing"
    );
    let errors: Vec<_> = seen
        .errors
        .iter()
        .map(|e| (e.row, e.code, e.detail.as_str()))
        .collect();
    assert_eq!(
        errors,
        [
            (2, "required", "name"),
            (3, "invalid", "price"),
            (4, "above_mrp", "Too Dear"),
            (5, "barcode_exists", "Neem Soap"),
            (7, "invalid", "tax"),
            (8, "already_exists", "neem soap"),
        ]
    );
    assert_eq!(
        x.s.import(ImportKind::Products, &t, &o, Some("shop.csv"))
            .unwrap()
            .added,
        3
    );
    let p = x.s.products("", None, 9).unwrap();
    let rows: Vec<_> = p
        .iter()
        .map(|p| {
            (
                p.name.as_str(),
                p.tax_category.as_str(),
                p.selling_price_e4,
                p.stock_e3,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Honey", "EXEMPT", 2_500_000, 0),
            ("Neem Soap", "GST18", 1_000_000, 10_000),
            ("Tulsi Drops", "GST5", 855_000, 2_500)
        ]
    );
    x.assert_sound();

    // One product is sold, so it stays when the import is undone.
    let b = x.bill(None, &[(&p[1].id, 1, 100)]);
    let mut b = b;
    b.payments = vec![cash(&x.s, 118)];
    x.s.finalize_bill(&b).unwrap();
    let run = x.s.imports().unwrap()[0].clone();
    assert_eq!(
        (run.file_name.as_str(), run.rows, run.undone),
        ("shop.csv", 3, false)
    );
    assert_eq!(x.s.undo_import(&run.id).unwrap(), 1);
    assert_eq!(x.s.products("", None, 9).unwrap().len(), 1);
    assert!(x.s.imports().unwrap()[0].undone);
    assert_eq!(x.s.undo_import(&run.id).unwrap_err().code().0, "not_found");
    x.assert_sound();
}

#[test]
fn customers_with_opening_balance() {
    let mut x = shop("regular");
    let text = "Party Name\tMobile No.\tState\tOpening Balance\n\
        Ramesh\t+91 98250 12345\tGujarat\t1,500.50\nMeena\t\t27-Maharashtra\t-200\n\
        Copy\t9825012345\t\t\nLata\t\tNowhere\t\nRamesh\t\t\t\n";
    let t = read(text.as_bytes()).unwrap();
    let o = ImportOptions {
        columns: guess_columns(ImportKind::Parties, &t.headers),
        ..Default::default()
    };
    let r =
        x.s.import(ImportKind::Parties, &t, &o, Some("customers.txt"))
            .unwrap();
    let errors: Vec<_> = r.errors.iter().map(|e| (e.row, e.code)).collect();
    assert_eq!(
        (r.added, errors),
        (
            2,
            vec![(2, "phone_exists"), (3, "invalid"), (4, "already_exists")]
        )
    );
    let p = x.s.parties(Side::Customer, "", None, 9).unwrap();
    assert_eq!(
        (p[0].party.name.as_str(), p[0].advance_paise),
        ("Meena", 20_000)
    );
    assert_eq!(
        (p[1].party.state_code.as_deref(), p[1].due_paise),
        (Some("24"), 150_050)
    );
    x.assert_sound();
    let run = x.s.imports().unwrap()[0].id.clone();
    assert_eq!(x.s.undo_import(&run).unwrap(), 0);
    assert!(x.s.parties(Side::Customer, "", None, 9).unwrap().is_empty());
    assert_eq!(account(&x.raw(), "1100"), 0);
    x.assert_sound();
}

#[test]
fn ten_thousand_products() {
    let mut x = shop("regular");
    let mut text = String::from("Name,Price,Stock,Barcode\n");
    for i in 0..10_000 {
        text += &format!("Product {i},{},{},{}\n", 10 + i % 90, i % 50, 100_000 + i);
    }
    let t = read(text.as_bytes()).unwrap();
    let o = ImportOptions {
        columns: guess_columns(ImportKind::Products, &t.headers),
        tax_category: "GST5".into(),
        price_includes_tax: true,
    };
    let start = std::time::Instant::now();
    let r =
        x.s.import(ImportKind::Products, &t, &o, Some("big.csv"))
            .unwrap();
    println!("10,000 products in {:?}", start.elapsed());
    assert_eq!((r.added, r.errors.len()), (10_000, 0));
    x.assert_sound();
}

#[test]
fn demo_business_is_complete_and_sound() {
    let path = temp_db();
    let env = env(3);
    create_demo(&path, &KEY, Box::new(env.clone())).unwrap();
    create_demo(&path, &KEY, Box::new(env.clone())).unwrap();
    let x = Shop {
        s: open(&path, &env),
        env,
        path,
    };
    x.assert_sound();
    assert!(x.s.business().unwrap().unwrap().name.starts_with("DEMO"));
    assert_eq!(count(&x.raw(), "documents"), 53);
    let h = x.s.home().unwrap();
    assert!(
        h.sales_today > 0 && h.receivable > 0 && h.low_stock > 0 && h.payable > 0,
        "{h:?}"
    );
    assert!(x.s.month().unwrap().net_profit != Some(0));
}

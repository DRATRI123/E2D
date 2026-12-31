//! Pharmacy and Ayurveda packs.
mod common;
use bos_reports::Cell;
use bos_storage_sqlite::*;
use common::*;

const GUJARAT: &str = "24AAACC1206D1ZM";

/// A medicine with batch and expiry, bought from a supplier.
fn medicine(x: &mut Shop, name: &str, salt: &str, schedule: &str, stock: i64) -> String {
    let id = x.product(name, 20, 10, 0, "MEDICINE");
    x.change(&id, |p| {
        p.tracking = "expiry".into();
        p.manufacturer = "Good Pharma Ltd".into();
    })
    .unwrap();
    let m = MedicineDetails {
        salt: salt.into(),
        schedule: schedule.into(),
        dose_form: "Tablet".into(),
        ..Default::default()
    };
    x.s.save_medicine(&id, &m).unwrap();
    if stock > 0 {
        let sup = match x
            .s
            .parties(Side::Supplier, "Agency", None, 1)
            .unwrap()
            .first()
        {
            Some(p) => p.party.id.clone(),
            None => x.supplier("Agency", GUJARAT, None),
        };
        let mut b = x.buy(&sup, &format!("B-{name}"), &[(&id, stock, 10)]);
        b.lines[0].batch = BatchInput {
            batch_no: "K7".into(),
            expires_on: Some(day("2027-02-28")),
            ..Default::default()
        };
        x.s.save_purchase(&b).unwrap();
    }
    id
}

fn paper() -> Prescription {
    Prescription {
        patient: "Meera Shah".into(),
        prescriber: "Dr A Rao".into(),
        prescriber_reg_no: "G-1234".into(),
        prescriber_address: "Civil Hospital\nSurat".into(),
        prescribed_on: Some(day("2026-12-29")),
        ..Default::default()
    }
}

#[test]
fn scheduled_medicines_need_a_prescription() {
    let mut x = shop("regular");
    let strong = medicine(&mut x, "Strongcillin", "Cefixime 200 mg", "H1", 100);
    let plain = medicine(&mut x, "Paracip", "Paracetamol 500 mg", "", 100);
    let b = x.bill(None, &[(&plain, 2, 20)]);
    assert!(x.s.prescription_needed(&b).unwrap().is_empty());
    x.s.finalize_bill(&b).unwrap();

    let mut b = x.bill(None, &[(&plain, 1, 20), (&strong, 10, 20)]);
    assert_eq!(x.s.prescription_needed(&b).unwrap(), ["Strongcillin"]);
    assert_eq!(code(x.s.finalize_bill(&b)), "required");
    b.prescription = Some(Prescription {
        prescriber_address: " ".into(),
        ..paper()
    });
    assert_eq!(code(x.s.finalize_bill(&b)), "required");
    b.prescription = Some(Prescription {
        prescribed_on: Some(day("2026-12-31")),
        ..paper()
    });
    assert_eq!(code(x.s.finalize_bill(&b)), "invalid");
    b.prescription = Some(paper());
    let d = x.s.finalize_bill(&b).unwrap();
    // The bill on the screen says nothing about the patient; the printed one must.
    assert!(!format!("{:?}", d.print.details).contains("Meera"));
    let print = x.s.bill_to_print(&d.row.id).unwrap();
    assert!(
        print
            .details
            .contains(&("patient".into(), "Meera Shah".into()))
    );
    assert!(print.details.contains(&(
        "doctor".into(),
        "Dr A Rao, G-1234, Civil Hospital, Surat".into()
    )));
    let line = &print.lines[1].details;
    let has = |k: &str, v: &str| line.contains(&(k.into(), v.into()));
    assert!(has("batch", "K7") && has("expiry", "02/2027") && has("maker", "Good Pharma Ltd"));

    // The register holds only Schedule H1, less what came back.
    let n = NoteInput {
        id: x.s.new_id(),
        bill_id: d.row.id.clone(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(&d.row.id).unwrap()[1].item_id.clone(),
            qty_e3: 4_000,
            restock: true,
            ..Default::default()
        }],
        reason: "not used".into(),
        ..Default::default()
    };
    x.s.save_note(&n).unwrap();
    let r =
        x.s.report("h1-register", day("2026-12-01"), day("2026-12-31"), false)
            .unwrap();
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0].cells[2], Cell::Text("Meera Shah".into()));
    assert_eq!(r.rows[0].cells[7], Cell::Qty(6_000));

    // Every look is written down, and nobody can take it out.
    let looks: Vec<_> =
        x.s.health_looks(10)
            .unwrap()
            .iter()
            .map(|l| l.what.clone())
            .collect();
    assert_eq!(
        looks,
        [
            "register 2026-12-01 2026-12-31".to_string(),
            format!("print {}", d.row.number)
        ]
    );
    let raw = x.raw();
    assert!(raw.execute("DELETE FROM health_access_log", []).is_err());
    assert!(
        raw.execute("UPDATE prescriptions SET patient='x'", [])
            .is_err()
    );
    // No name in the event log or the audit log.
    for table in ["sync_outbox", "audit_logs"] {
        let mut st = raw.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let width = st.column_count();
        let mut rows = st.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            for i in 0..width {
                let v = r.get_ref(i).unwrap();
                assert!(
                    !v.as_str_or_null()
                        .ok()
                        .flatten()
                        .unwrap_or("")
                        .contains("Meera")
                );
            }
        }
    }
    x.assert_sound();
}

#[test]
fn a_licensed_buyer_and_other_shops_need_no_prescription() {
    let mut x = shop("regular");
    let strong = medicine(&mut x, "Strongcillin", "Cefixime 200 mg", "H", 100);
    let shop2 = x.party("Clinic", None);
    x.s.save_party(&PartyInput {
        licence_no: "GJ-SUR-20B-77".into(),
        ..x.s.party(&shop2).unwrap().party
    })
    .unwrap();
    x.s.finalize_bill(&x.bill(Some(&shop2), &[(&strong, 5, 20)]))
        .unwrap();
    // Without the pack nothing is asked.
    x.s.set_packs(&PackSettings {
        pharmacy: Some(false),
        ..Default::default()
    })
    .unwrap();
    x.s.finalize_bill(&x.bill(None, &[(&strong, 5, 20)]))
        .unwrap();
    // The kind of business decides until the owner says otherwise.
    x.s.set_packs(&PackSettings::default()).unwrap();
    let p = x.s.packs().unwrap();
    assert_eq!((p.pharmacy, p.ayurveda), (Some(true), Some(false)));
}

#[test]
fn a_scheduled_medicine_needs_batches() {
    let mut x = shop("regular");
    let id = x.product("Loose", 20, 10, 0, "MEDICINE");
    let m = MedicineDetails {
        schedule: "H".into(),
        ..Default::default()
    };
    assert_eq!(code(x.s.save_medicine(&id, &m)), "required");
    let bad = MedicineDetails {
        schedule: "Z".into(),
        ..Default::default()
    };
    assert_eq!(code(x.s.save_medicine(&id, &bad)), "invalid");
}

#[test]
fn same_composition_and_search_by_it() {
    let mut x = shop("regular");
    let a = medicine(&mut x, "Paracip", "Paracetamol 500 mg", "", 0);
    let b = medicine(&mut x, "Calpol", "PARACETAMOL 500MG", "", 50);
    medicine(&mut x, "Dolo", "Paracetamol 650 mg", "", 50);
    let names = |x: &Shop, id: &str| {
        x.s.substitutes(id)
            .unwrap()
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&x, &a), ["Calpol"]);
    assert_eq!(names(&x, &b), ["Paracip"]);
    let found = |x: &Shop, q: &str| x.s.products(q, None, 10).unwrap().len();
    assert_eq!(found(&x, "paracetamol"), 3);
    // A change of the product keeps the composition in the search.
    x.change(&a, |p| p.name = "Paracip 500".into()).unwrap();
    assert_eq!(found(&x, "paracetamol"), 3);
    x.s.save_medicine(&a, &MedicineDetails::default()).unwrap();
    assert_eq!(found(&x, "paracetamol"), 2);
}

#[test]
fn near_expiry_names_the_supplier_and_his_bill() {
    let mut x = shop("regular");
    medicine(&mut x, "Paracip", "Paracetamol 500 mg", "", 30);
    let r =
        x.s.report("expiry-return", x.s.today(), x.s.today(), false)
            .unwrap();
    let text = |i: usize| r.rows[0].cells[i].clone();
    assert_eq!(
        (text(0), text(1)),
        (Cell::Text("Agency".into()), Cell::Text("B-Paracip".into()))
    );
    let bill = x.s.bill(r.rows[0].id.as_ref().unwrap()).unwrap();
    assert_eq!(bill.row.doc_type.as_str(), "purchase_invoice");
}

#[test]
fn licences_stay_on_old_bills() {
    let mut x = shop("regular");
    let p = x.product("Churna", 100, 50, 10, "MEDICINE");
    let packs = |n: &str| PackSettings {
        ayurveda: Some(true),
        drug_licence: n.into(),
        pharmacist: "R Patel".into(),
        pharmacist_reg_no: "4411".into(),
        ayush_licence: "GA/123".into(),
        ..Default::default()
    };
    x.s.set_packs(&packs("20B-1")).unwrap();
    let d = x.s.finalize_bill(&x.bill(None, &[(&p, 1, 100)])).unwrap();
    x.s.set_packs(&packs("20B-2")).unwrap();
    let print = x.s.bill_to_print(&d.row.id).unwrap();
    let want = [
        ("drug-licence", "20B-1"),
        ("pharmacist", "R Patel (4411)"),
        ("ayush-licence", "GA/123"),
    ];
    assert_eq!(
        print.details,
        want.map(|(k, v)| (k.to_string(), v.to_string()))
    );
}

#[test]
fn label_points_of_an_ayurvedic_medicine() {
    let mut x = shop("regular");
    let p = x.product("Triphala Churna", 100, 50, 10, "MEDICINE");
    let m = MedicineDetails {
        ayurveda_kind: "classical".into(),
        ingredients: "Haritaki, Bibhitaki, Amalaki".into(),
        label_seen: vec!["label-words".into()],
        ..Default::default()
    };
    x.s.save_medicine(&p, &m).unwrap();
    let points = x.s.label_check(&p).unwrap();
    let done = |k: &str| points.iter().find(|q| q.key == k).unwrap().done;
    assert!(done("label-ingredients") && done("label-words") && done("label-name"));
    assert!(!done("label-book") && !done("label-batch") && !done("label-care"));
    assert_eq!(x.s.medicine(&p).unwrap(), m);
    // Herbs lose weight while drying. The value leaves the stock.
    x.s.change_stock(&StockChange {
        product_id: p.clone(),
        change_e3: -2_000,
        why: StockReason::Drying,
        reason: "sun".into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(x.stock(&p), 8);
    x.assert_sound();
}

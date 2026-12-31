//! GST files and workings against the books: every rupee of tax in them stands in the ledger too.
mod common;
use bos_documents::DocType;
use bos_reports::{Cell, Report};
use bos_storage_sqlite::*;
use common::*;
use serde_json::Value;

const OURS: &str = "24AAPFU0939F1Z1";
const PUNE: &str = "27AAPFU0939F1ZV";
const GUJARAT: &str = "24AAACC1206D1ZM";

fn regular() -> Shop {
    let mut x = shop("regular");
    x.s.update_business(&BusinessInput {
        gstin: OURS.into(),
        address: "12 Station Road\nNear the clock tower".into(),
        city: "Surat".into(),
        pin: "395 003".into(),
        lut: "AD240426000001A".into(),
        ..business("regular")
    })
    .unwrap();
    x
}

fn customer(x: &mut Shop, name: &str, gstin: &str, state: &str, treatment: &str) -> String {
    let id = x.s.new_id();
    x.s.save_party(&PartyInput {
        id: id.clone(),
        name: name.into(),
        gstin: gstin.into(),
        state_code: (!state.is_empty()).then(|| state.into()),
        address: "4 Market Yard".into(),
        city: "Pune".into(),
        pin: "411001".into(),
        gst_treatment: treatment.into(),
        ..Default::default()
    })
    .unwrap();
    id
}

/// Exact paise of a number in the file.
fn paise(v: &Value) -> i64 {
    let s = v.to_string();
    let (sign, s) = s.strip_prefix('-').map_or((1, s.as_str()), |s| (-1, s));
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let part: i64 = format!("{part:0<2}")[..2].parse().unwrap();
    sign * (whole.parse::<i64>().unwrap() * 100 + part)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], |a| a)
}

/// taxable, IGST, CGST, SGST of a row
fn money(r: &Report, section: &str) -> [i64; 4] {
    let at = |c: &Cell| if let Cell::Money(m) = c { *m } else { 0 };
    let mut sum = [0; 4];
    for row in &r.rows {
        if row.cells[0] == Cell::Label(section.into()) {
            (0..4).for_each(|i| sum[i] += at(&row.cells[i + 2]));
        }
    }
    sum
}

fn give_back(x: &mut Shop, bill: &str, qty: i64) -> BillDetail {
    let n = NoteInput {
        id: x.s.new_id(),
        bill_id: bill.into(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(bill).unwrap()[0].item_id.clone(),
            qty_e3: qty * 1000,
            restock: true,
            ..Default::default()
        }],
        reason: "returned".into(),
        ..Default::default()
    };
    x.s.save_note(&n).unwrap()
}

#[test]
fn gstr1_holds_every_sale_once_and_matches_the_books() {
    let mut x = regular();
    let oil = x.product("Oil \"big\"", 100, 60, 10_000, "GST5");
    let soap = x.product("Soap", 50, 30, 10_000, "GST18");
    let milk = x.product("Milk", 40, 30, 10_000, "NIL");
    let salt = x.product("Salt", 20, 10, 10_000, "EXEMPT");
    let pune = customer(&mut x, "Pune Stores", PUNE, "", "normal");
    let near = customer(&mut x, "Near Stores", GUJARAT, "", "normal");
    let far = customer(&mut x, "Meera", "", "27", "normal");
    let abroad = customer(&mut x, "Dubai Trading", "", "", "export");

    // Registered, other state, two rates and freight.
    let mut b = x.bill(
        Some(&pune),
        &[(&oil, 10, 100), (&soap, 3, 50), (&milk, 2, 40)],
    );
    b.charges = vec![ChargeLine {
        name: "Freight".into(),
        amount_paise: 5_000,
        ..Default::default()
    }];
    let one = x.s.finalize_bill(&b).unwrap();
    x.s.finalize_bill(&x.bill(Some(&near), &[(&oil, 7, 100)]))
        .unwrap();
    // A person in another state above and below the limit for bills listed one by one.
    let large =
        x.s.finalize_bill(&x.bill(Some(&far), &[(&oil, 1_000, 100)]))
            .unwrap();
    let small =
        x.s.finalize_bill(&x.bill(Some(&far), &[(&oil, 9, 100)]))
            .unwrap();
    x.s.finalize_bill(&x.bill(None, &[(&soap, 5, 50), (&salt, 4, 20)]))
        .unwrap();
    x.s.finalize_bill(&x.bill(Some(&abroad), &[(&oil, 2, 100)]))
        .unwrap();
    let gone = x.s.finalize_bill(&x.bill(None, &[(&soap, 1, 50)])).unwrap();
    x.s.cancel_bill(&gone.row.id, "wrong", None).unwrap();
    give_back(&mut x, &one.row.id, 2);
    give_back(&mut x, &large.row.id, 1);
    give_back(&mut x, &small.row.id, 1);

    let f = x.s.gstr1(day("2026-12-01"), day("2026-12-31")).unwrap();
    assert_eq!(f.name, format!("GSTR1_{OURS}_122026.json"));
    let j: Value = serde_json::from_str(&f.json).unwrap();
    assert_eq!(
        (j["gstin"].as_str(), j["fp"].as_str()),
        (Some(OURS), Some("122026"))
    );

    // Tax of all tables together, notes taken off, is the tax in the ledger.
    let mut tax = [0; 3];
    let mut add = |t: &Value, sign: i64| {
        for (i, k) in ["iamt", "camt", "samt"].iter().enumerate() {
            if !t[k].is_null() {
                tax[i] += sign * paise(&t[k]);
            }
        }
    };
    let rows = |v: &Value| list(v, "itms").to_vec();
    for g in list(&j, "b2b").iter().chain(list(&j, "b2cl")) {
        list(g, "inv")
            .iter()
            .flat_map(rows)
            .for_each(|i| add(&i["itm_det"], 1));
    }
    list(&j, "exp")
        .iter()
        .flat_map(|g| list(g, "inv"))
        .flat_map(rows)
        .for_each(|i| add(&i, 1));
    list(&j, "cdnr")
        .iter()
        .flat_map(|g| list(g, "nt"))
        .flat_map(rows)
        .for_each(|i| add(&i["itm_det"], -1));
    list(&j, "cdnur")
        .iter()
        .flat_map(rows)
        .for_each(|i| add(&i["itm_det"], -1));
    list(&j, "b2cs").iter().for_each(|i| add(i, 1));
    let books = [x.balance("2120"), x.balance("2100"), x.balance("2110")].map(|v| -v);
    assert_eq!(tax, books);
    assert!(tax.iter().all(|t| *t > 0));

    // The HSN table is another cut of the same sales, with the untaxed ones.
    let mut hsn = [0; 3];
    for row in list(&j["hsn"], "hsn_b2b")
        .iter()
        .chain(list(&j["hsn"], "hsn_b2c"))
    {
        for (i, k) in ["iamt", "camt", "samt"].iter().enumerate() {
            hsn[i] += paise(&row[k]);
        }
    }
    assert_eq!(hsn, books);

    // Each document in its own table.
    assert_eq!(list(&j, "b2b").len(), 2);
    assert_eq!(j["b2cl"][0]["inv"][0]["inum"], large.row.number.as_str());
    assert_eq!(j["b2cl"][0]["pos"], "27");
    assert_eq!(j["cdnur"][0]["typ"], "B2CL");
    assert_eq!(j["exp"][0]["exp_typ"], "WOPAY");
    let far_small: Vec<_> = list(&j, "b2cs")
        .iter()
        .filter(|r| r["sply_ty"] == "INTER")
        .collect();
    assert_eq!(far_small.len(), 1);
    assert_eq!(paise(&far_small[0]["txval"]), 80_000);
    let nil = |key: &str, v: &str| {
        let row = list(&j["nil"], "inv")
            .iter()
            .find(|r| r["sply_ty"] == key)
            .unwrap();
        paise(&row[v])
    };
    assert_eq!(
        (nil("INTRB2B", "nil_amt"), nil("INTRAB2C", "expt_amt")),
        (8_000, 8_000)
    );

    // Every number given, with the cancelled one.
    let docs = list(&j["doc_issue"], "doc_det");
    assert_eq!(docs[0]["docs"][0]["totnum"], 7);
    assert_eq!(
        (
            &docs[0]["docs"][0]["cancel"],
            &docs[0]["docs"][0]["net_issue"]
        ),
        (&1.into(), &6.into())
    );
    assert_eq!(
        (
            docs[1]["doc_num"].as_i64(),
            docs[1]["docs"][0]["totnum"].as_i64()
        ),
        (Some(5), Some(3))
    );
    assert!(f.problems.is_empty(), "{:?}", f.problems);

    // 3.1 of GSTR-3B says the same.
    let r = x.s.gstr3b(day("2026-12-01"), day("2026-12-31")).unwrap();
    let total = money(&r, "3b-tax");
    assert_eq!([total[1], total[2], total[3]], books);
    assert_eq!(money(&r, "3b-3-exempt")[0], 16_000);
    assert_eq!(money(&r, "3b-2-zero-rated")[0], 20_000);
    // Bills for people in other states: 1,000 + 9 pieces, 2 came back.
    assert_eq!(money(&r, "3b-5-to-unregistered")[0], 1_007 * 10_000);
    x.assert_sound();
}

#[test]
fn hsn_is_asked_for_where_the_law_asks() {
    let mut x = regular();
    let oil = x.product("Oil", 100, 60, 100, "GST5");
    x.change(&oil, |p| p.hsn = String::new()).unwrap();
    let pune = customer(&mut x, "Pune Stores", PUNE, "", "normal");
    let (from, to) = (day("2026-12-01"), day("2026-12-31"));
    // Up to 5 crore a bill for a person needs no HSN.
    x.s.finalize_bill(&x.bill(None, &[(&oil, 1, 100)])).unwrap();
    assert!(x.s.gstr1(from, to).unwrap().problems.is_empty());
    let b =
        x.s.finalize_bill(&x.bill(Some(&pune), &[(&oil, 1, 100)]))
            .unwrap();
    let found = x.s.gstr1(from, to).unwrap().problems;
    assert_eq!(
        (found.len(), found[0].code, &found[0].document),
        (1, "hsn_missing", &b.row.number)
    );
    // Above 5 crore: everybody, and 6 digits.
    x.s.set_gst_settings(&GstSettings {
        over_10_crore: true,
        ..Default::default()
    })
    .unwrap();
    assert!(x.s.gst_settings().unwrap().over_5_crore);
    x.change(&oil, |p| p.hsn = "3004".into()).unwrap();
    x.s.finalize_bill(&x.bill(None, &[(&oil, 1, 100)])).unwrap();
    let codes: Vec<_> =
        x.s.gstr1(from, to)
            .unwrap()
            .problems
            .iter()
            .map(|p| p.code)
            .collect();
    assert_eq!(codes, ["hsn_missing", "hsn_missing", "hsn_short"]);
}

#[test]
fn returns_are_filed_only_with_a_number_of_the_portal() {
    let mut x = regular();
    let (from, to) = (day("2026-11-01"), day("2026-11-30"));
    x.s.return_file_made("gstr1", from, to).unwrap();
    let r = x.s.gst_returns(10).unwrap().remove(0);
    assert!(r.file_made_ms.is_some() && r.ack_number.is_empty() && r.filed_on.is_none());
    assert_eq!(
        code(x.s.return_filed("gstr1", from, to, "", day("2026-12-11"))),
        "invalid"
    );
    assert_eq!(
        code(x.s.return_filed("gstr1", from, to, "AA241126000000Z", day("2027-01-11"))),
        "invalid"
    );
    x.s.return_filed("gstr1", from, to, "aa241126 000000z", day("2026-12-11"))
        .unwrap();
    // Making the file again does not lose the number.
    x.s.return_file_made("gstr1", from, to).unwrap();
    let all = x.s.gst_returns(10).unwrap();
    assert_eq!(
        (all.len(), all[0].ack_number.as_str()),
        (1, "AA241126000000Z")
    );
    // Whole months and quarters only.
    assert!(x.s.gstr1(day("2026-10-01"), day("2026-12-31")).is_ok());
    for (a, b) in [
        ("2026-12-01", "2026-12-30"),
        ("2026-11-01", "2027-01-31"),
        ("2026-12-02", "2026-12-31"),
    ] {
        assert_eq!(code(x.s.gstr1(day(a), day(b))), "invalid");
    }
    assert_eq!(code(shop("composition").s.gstr1(from, to)), "required");
}

#[test]
fn purchases_give_credit_and_reverse_charge() {
    let mut x = regular();
    let oil = x.product("Oil", 100, 60, 0, "GST5");
    let salt = x.product("Salt", 20, 10, 0, "EXEMPT");
    let near = x.supplier("Agency", GUJARAT, None);
    let farm = x.supplier("Farmer", "", Some("24"));
    let b =
        x.s.save_purchase(&x.buy(&near, "A-1", &[(&oil, 100, 60), (&salt, 10, 10)]))
            .unwrap();
    let mut no = x.buy(&near, "A-2", &[(&oil, 10, 60)]);
    no.claim_credit = false;
    x.s.save_purchase(&no).unwrap();
    let mut rc = x.buy(&farm, "K-1", &[(&oil, 50, 60)]);
    rc.reverse_charge = true;
    x.s.save_purchase(&rc).unwrap();
    give_back(&mut x, &b.row.id, 20);

    let r = x.s.gstr3b(day("2026-12-01"), day("2026-12-31")).unwrap();
    let reverse = money(&r, "3b-4-reverse-charge");
    assert_eq!(reverse, [300_000, 0, 7_500, 7_500]);
    assert_eq!(
        [reverse[2], reverse[3]],
        [-x.balance("2130"), -x.balance("2140")]
    );
    assert_eq!(money(&r, "3b-6-credit-reverse"), reverse);
    assert_eq!(money(&r, "3b-7-credit-other"), [600_000, 0, 15_000, 15_000]);
    assert_eq!(money(&r, "3b-8-credit-back"), [-120_000, 0, -3_000, -3_000]);
    let credit = money(&r, "3b-credit");
    assert_eq!(
        [credit[1], credit[2], credit[3]],
        ["1420", "1400", "1410"].map(|c| x.balance(c))
    );
    assert_eq!(money(&r, "3b-9-exempt-in")[0], 10_000);
    // The report by rate: all tax paid, and the part that is claimed.
    let r =
        x.s.report("gst-inward", day("2026-12-01"), day("2026-12-31"), false)
            .unwrap();
    let last = |back: usize| r.totals[r.totals.len() - back].clone();
    let claimed = credit[1] + credit[2] + credit[3];
    assert_eq!(last(1), Cell::Money(claimed));
    assert_eq!(last(2), Cell::Money(claimed + 3_000));
    // The own invoice stands in the list of documents issued.
    let own =
        x.s.number_ranges(day("2026-12-01"), day("2026-12-31"))
            .unwrap();
    assert_eq!(
        own.iter().map(|s| (s.kind, s.total)).collect::<Vec<_>>(),
        [(2, 1)]
    );
}

#[test]
fn einvoice_file_adds_up_and_names_what_is_missing() {
    let mut x = regular();
    let oil = x.product("Oil", 100, 60, 1_000, "GST5");
    let soap = x.product("Soap", 50, 30, 1_000, "GST18");
    let pune = customer(&mut x, "Pune Stores", PUNE, "", "normal");
    let mut b = x.bill(Some(&pune), &[(&oil, 3, 100), (&soap, 7, 50)]);
    b.lines[0].discount = bos_domain::Discount::Percent(bos_domain::RateBp(333));
    b.charges = vec![ChargeLine {
        name: "Freight".into(),
        amount_paise: 4_999,
        ..Default::default()
    }];
    let d = x.s.finalize_bill(&b).unwrap();
    let note = give_back(&mut x, &d.row.id, 1);
    let made =
        x.s.einvoice_file(&[d.row.id.clone(), note.row.id.clone()])
            .unwrap()
            .unwrap();
    let j: Value = serde_json::from_str(&made).unwrap();
    assert_eq!(
        (
            &j[0]["Version"],
            &j[0]["DocDtls"]["Typ"],
            &j[1]["DocDtls"]["Typ"]
        ),
        (&"1.1".into(), &"INV".into(), &"CRN".into())
    );
    assert_eq!(j[0]["DocDtls"]["Dt"], "30/12/2026");
    assert_eq!(
        (&j[0]["SellerDtls"]["Pin"], &j[0]["BuyerDtls"]["Pos"]),
        (&395003.into(), &"27".into())
    );
    assert_eq!(
        j[1]["RefDtls"]["PrecDocDtls"][0]["InvNo"],
        d.row.number.as_str()
    );
    for bill in j.as_array().unwrap() {
        let v = &bill["ValDtls"];
        let sum = |k: &str| {
            list(bill, "ItemList")
                .iter()
                .map(|i| paise(&i[k]))
                .sum::<i64>()
        };
        assert_eq!(sum("AssAmt"), paise(&v["AssVal"]));
        assert_eq!(sum("IgstAmt"), paise(&v["IgstVal"]));
        assert_eq!(
            sum("TotItemVal") + paise(&v["RndOffAmt"]),
            paise(&v["TotInvVal"])
        );
        for i in list(bill, "ItemList") {
            assert_eq!(
                paise(&i["TotAmt"]) - paise(&i["Discount"]),
                paise(&i["AssAmt"])
            );
        }
    }
    let total = paise(&j[0]["ValDtls"]["TotInvVal"]);
    assert_eq!(total, d.row.payable_paise);

    // From 1 January 2027 the new version.
    x.set_time(NOON + 3 * 86_400_000);
    let later =
        x.s.finalize_bill(&x.bill(Some(&pune), &[(&oil, 1, 100)]))
            .unwrap();
    let j: Value =
        serde_json::from_str(&x.s.einvoice_file(&[later.row.id]).unwrap().unwrap()).unwrap();
    assert_eq!(j[0]["Version"], "1.2");

    // A person gets none. A party without town or PIN is named.
    let cash = x.s.finalize_bill(&x.bill(None, &[(&oil, 1, 100)])).unwrap();
    assert!(!x.s.gst_papers(&cash.row.id).unwrap().einvoice_possible);
    assert_eq!(
        x.s.einvoice_file(&[cash.row.id]).unwrap().unwrap_err()[0].code,
        "einvoice_not_needed"
    );
    let bare = x.supplier("Bare", GUJARAT, None);
    x.s.save_party(&PartyInput {
        is_customer: true,
        ..x.s.party(&bare).unwrap().party
    })
    .unwrap();
    let d =
        x.s.finalize_bill(&x.bill(Some(&bare), &[(&oil, 1, 100)]))
            .unwrap();
    let bad: Vec<_> =
        x.s.einvoice_file(&[d.row.id])
            .unwrap()
            .unwrap_err()
            .iter()
            .map(|p| p.code)
            .collect();
    assert_eq!(bad, ["address_missing", "city_missing", "pin_missing"]);
}

#[test]
fn eway_file_and_the_numbers_of_the_portals() {
    let mut x = regular();
    let oil = x.product("Oil", 100, 60, 10_000, "GST5");
    let pune = customer(&mut x, "Pune Stores", PUNE, "", "normal");
    let d =
        x.s.finalize_bill(&x.bill(Some(&pune), &[(&oil, 600, 100)]))
            .unwrap();
    let id = d.row.id.clone();
    let p = x.s.gst_papers(&id).unwrap();
    assert!(p.eway_likely && p.eway_possible && p.numbers.is_empty());
    let bad = x.s.eway_file(&id).unwrap().unwrap_err();
    assert_eq!(bad[0].code, "vehicle_missing");
    let mut t = TransportInput {
        purpose: "supply".into(),
        mode: "road".into(),
        vehicle_no: "gj 05 ab 1234".into(),
        distance_km: 420,
        ..Default::default()
    };
    assert_eq!(
        code(x.s.save_transport(
            &id,
            &TransportInput {
                vehicle_no: "GJ5".into(),
                ..t.clone()
            }
        )),
        "invalid"
    );
    x.s.save_transport(&id, &t).unwrap();
    let j: Value = serde_json::from_str(&x.s.eway_file(&id).unwrap().unwrap()).unwrap();
    let b = &j["billLists"][0];
    assert_eq!(
        (&b["vehicleNo"], &b["transType"], &b["docType"]),
        (&"GJ05AB1234".into(), &1.into(), &"INV".into())
    );
    let parts = [
        "totalValue",
        "cgstValue",
        "sgstValue",
        "igstValue",
        "OthValue",
    ];
    assert_eq!(
        parts.iter().map(|k| paise(&b[k])).sum::<i64>(),
        d.row.payable_paise
    );
    t.ship_to = Some(ShipTo {
        name: "Godown".into(),
        address: "Plot 9".into(),
        city: "Nashik".into(),
        pin: "422001".into(),
        state_code: "27".into(),
    });
    x.s.save_transport(&id, &t).unwrap();
    let j: Value = serde_json::from_str(&x.s.eway_file(&id).unwrap().unwrap()).unwrap();
    let b = &j["billLists"][0];
    assert_eq!(
        (&b["transType"], &b["toPlace"], &b["toPincode"]),
        (&2.into(), &"Nashik".into(), &422001.into())
    );

    // 12 digits today, 14 from 2027: both are text and both are taken.
    let mut n = GovernmentNumber {
        kind: "eway_bill".into(),
        number: "3410 0012 3456".into(),
        ..Default::default()
    };
    x.s.save_government_number(&id, &n).unwrap();
    n.number = "34100012345678".into();
    assert_eq!(code(x.s.save_government_number(&id, &n)), "already_exists");
    let old = GovernmentNumber {
        number: "341000123456".into(),
        cancelled: true,
        ..n.clone()
    };
    x.s.save_government_number(&id, &old).unwrap();
    x.s.save_government_number(&id, &n).unwrap();
    let irn = GovernmentNumber {
        kind: "irn".into(),
        number: "a1".repeat(32),
        ..Default::default()
    };
    assert_eq!(
        code(x.s.save_government_number(
            &id,
            &GovernmentNumber {
                number: "a1".into(),
                ..irn.clone()
            }
        )),
        "invalid"
    );
    x.s.save_government_number(&id, &irn).unwrap();
    assert_eq!(x.s.government_numbers(&id).unwrap().len(), 3);
    // A challan moves goods too.
    let mut c = x.bill(Some(&pune), &[(&oil, 1, 100)]);
    c.doc_type = DocType::DeliveryChallan;
    let c = x.s.finalize_bill(&c).unwrap();
    let p = x.s.gst_papers(&c.row.id).unwrap();
    assert!(p.eway_possible && !p.eway_likely && !p.einvoice_possible);
}

#[test]
fn a_late_credit_note_is_pointed_out() {
    let mut x = regular();
    let oil = x.product("Oil", 100, 60, 100, "GST5");
    let d = x.s.finalize_bill(&x.bill(None, &[(&oil, 2, 100)])).unwrap();
    let note = NoteInput {
        bill_id: d.row.id.clone(),
        lines: vec![NoteLine {
            item_id: x.s.returnable(&d.row.id).unwrap()[0].item_id.clone(),
            qty_e3: 1_000,
            ..Default::default()
        }],
        ..Default::default()
    };
    let days = |to: &str| day(to).days() - day("2026-12-30").days();
    x.set_time(NOON + days("2027-11-30") * 86_400_000);
    assert_eq!(x.s.preview_note(&note).unwrap().late_for_gst, None);
    x.set_time(NOON + days("2027-12-01") * 86_400_000);
    assert_eq!(
        x.s.preview_note(&note).unwrap().late_for_gst,
        Some(day("2027-11-30"))
    );
}

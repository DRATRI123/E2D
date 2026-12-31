//! E-way bill as JSON for the bulk upload of the e-way bill portal.
//! Field names: samples of the bulk format; limits and codes: NIC e-way bill API 1.03 (docs/FACTS.md).
use crate::json::{J, int, percent, quantity, rupees, slashes, text};
use crate::papers::{Paper, PaperKind, Place, Problem, address, is_pin, plain, problem};
use crate::{OTHER_COUNTRY, SupplyReason, limit, uqc};
use bos_domain::{Date, Paise};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transport {
    /// supply, export, job_work, own_use, not_known, exhibition, line_sales or others
    pub purpose: String,
    /// road, rail, air or ship. Empty when a transporter adds the vehicle later.
    pub mode: String,
    pub transporter_id: String,
    pub transporter_name: String,
    pub doc_no: String,
    pub doc_date: Option<Date>,
    pub vehicle_no: String,
    /// 0 lets the portal find the distance from the PIN codes.
    pub distance_km: i64,
    /// Where the goods go when that is not the address of the buyer.
    pub ship_to: Option<Place>,
}

const PURPOSES: [(&str, i64); 8] = [
    ("supply", 1),
    ("export", 3),
    ("job_work", 4),
    ("own_use", 5),
    ("others", 8),
    ("line_sales", 10),
    ("not_known", 11),
    ("exhibition", 12),
];

const MODES: [(&str, &str); 4] = [("road", "1"), ("rail", "2"), ("air", "3"), ("ship", "4")];

fn code_of<T: Copy>(list: &[(&str, T)], key: &str) -> Option<T> {
    list.iter().find(|c| c.0 == key).map(|c| c.1)
}

/// Letters and digits only, 7 to 15 of them.
pub fn clean_vehicle(s: &str) -> Option<String> {
    let v: String = s.chars().filter(char::is_ascii_alphanumeric).collect();
    let ok = (7..=15).contains(&v.len())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || " -".contains(c));
    ok.then(|| v.to_uppercase())
}

/// The value that counts for the limit: goods with tax.
pub fn needed(p: &Paper) -> bool {
    limit("eway_bill", p.date).is_some_and(|l| p.payable > l)
}

pub fn build(p: &Paper, t: &Transport) -> Result<String, Vec<Problem>> {
    let mut bad = vec![];
    let mut need = |ok: bool, code, detail: &str| {
        if !ok {
            bad.push(problem(code, p, detail));
        }
    };
    let export = matches!(
        p.reason,
        SupplyReason::ExportWithTax | SupplyReason::ExportWithoutTax
    );
    let doc_type = match p.kind {
        PaperKind::Invoice {
            bill_of_supply: false,
        } => "INV",
        PaperKind::Invoice {
            bill_of_supply: true,
        } => "BIL",
        PaperKind::Challan => "CHL",
        _ => {
            return Err(vec![problem("eway_not_possible", p, "")]);
        }
    };
    let ship = t.ship_to.as_ref().unwrap_or(&p.buyer);
    need(!p.seller.gstin.is_empty(), "gstin_missing", "seller");
    need(is_pin(&p.seller.pin), "pin_missing", "seller");
    need(!p.seller.state.is_empty(), "state_missing", "seller");
    need(is_pin(&ship.pin), "pin_missing", "buyer");
    need(
        export || !p.buyer.state.is_empty(),
        "state_missing",
        "buyer",
    );
    need(!ship.state.is_empty(), "state_missing", "buyer");
    let purpose = code_of(&PURPOSES, &t.purpose);
    need(purpose.is_some(), "purpose_missing", "");
    let max = limit("eway_max_km", p.date).unwrap_or(4000);
    need((0..=max).contains(&t.distance_km), "distance_wrong", "");
    let mode = code_of(&MODES, &t.mode).unwrap_or("");
    need(
        !mode.is_empty() || !t.transporter_id.is_empty(),
        "transport_missing",
        "",
    );
    if mode == "1" {
        need(
            clean_vehicle(&t.vehicle_no).is_some() || !t.transporter_id.is_empty(),
            "vehicle_missing",
            &t.vehicle_no,
        );
    } else if !mode.is_empty() {
        need(
            !t.doc_no.is_empty() && t.doc_date.is_some(),
            "transport_paper_missing",
            "",
        );
    }
    // At least one line must be goods. Services alone are not transported.
    let goods: Vec<_> = p
        .lines
        .iter()
        .filter(|l| !p.hsn(l).starts_with("99"))
        .collect();
    need(!goods.is_empty(), "eway_not_possible", "");
    for l in &goods {
        need(p.hsn(l).len() >= 4, "hsn_missing", &l.name);
    }
    if !bad.is_empty() {
        return Err(bad);
    }

    let (from1, from2) = address(&p.seller.address, 120);
    let (to1, to2) = address(&ship.address, 120);
    // 1 regular, 2 the goods go to another address than the bill.
    let kind = if t.ship_to.is_some() { 2 } else { 1 };
    let sum = |f: fn(&crate::papers::TaxLine) -> Paise| p.lines.iter().map(f).sum::<Paise>();
    let taxes = sum(|l| l.total());
    let state = |s: &str| int(s.parse().unwrap_or(0));
    let pin = |s: &str| int(s.parse().unwrap_or(0));
    let buyer_state = if export {
        OTHER_COUNTRY
    } else {
        &p.buyer.state
    };
    let main = p.main_hsn();
    let items = p.lines.iter().enumerate().map(|(i, l)| {
        J::Object(vec![
            ("itemNo", int(i as i64 + 1)),
            ("productName", text(plain(&l.name, 100))),
            ("productDesc", text(plain(&l.name, 100))),
            ("hsnCode", int(p.hsn(l).parse().unwrap_or(0))),
            ("quantity", quantity(l.qty_e3 + l.free_e3)),
            ("qtyUnit", text(uqc(&l.unit))),
            ("taxableAmount", rupees(l.taxable)),
            (
                "sgstRate",
                percent(if l.sgst != 0 { l.rate_bp / 2 } else { 0 }),
            ),
            (
                "cgstRate",
                percent(if l.cgst != 0 { l.rate_bp / 2 } else { 0 }),
            ),
            ("igstRate", percent(if l.igst != 0 { l.rate_bp } else { 0 })),
            ("cessRate", int(0)),
            ("cessNonAdvol", int(0)),
        ])
    });
    let bill = J::Object(vec![
        ("userGstin", text(&p.seller.gstin)),
        ("supplyType", text("O")),
        ("subSupplyType", int(purpose.unwrap_or(1))),
        (
            "subSupplyDesc",
            text(if t.purpose == "others" { "Others" } else { "" }),
        ),
        ("docType", text(doc_type)),
        ("docNo", text(&p.number)),
        ("docDate", slashes(p.date)),
        ("transType", int(kind)),
        ("fromGstin", text(&p.seller.gstin)),
        ("fromTrdName", text(plain(&p.seller.name, 100))),
        ("fromAddr1", text(from1)),
        ("fromAddr2", text(from2)),
        ("fromPlace", text(plain(&p.seller.city, 50))),
        ("fromPincode", pin(&p.seller.pin)),
        ("fromStateCode", state(&p.seller.state)),
        ("actualFromStateCode", state(&p.seller.state)),
        (
            "toGstin",
            text(if p.buyer.gstin.is_empty() {
                "URP"
            } else {
                &p.buyer.gstin
            }),
        ),
        ("toTrdName", text(plain(&p.buyer.name, 100))),
        ("toAddr1", text(to1)),
        ("toAddr2", text(to2)),
        ("toPlace", text(plain(&ship.city, 50))),
        ("toPincode", pin(&ship.pin)),
        ("toStateCode", state(buyer_state)),
        ("actualToStateCode", state(&ship.state)),
        ("totalValue", rupees(sum(|l| l.taxable))),
        ("cgstValue", rupees(sum(|l| l.cgst))),
        ("sgstValue", rupees(sum(|l| l.sgst))),
        ("igstValue", rupees(sum(|l| l.igst))),
        ("cessValue", int(0)),
        ("TotNonAdvolVal", int(0)),
        // Round-off. The parts must add up to the total.
        ("OthValue", rupees(p.payable - taxes)),
        ("totInvValue", rupees(p.payable)),
        ("transMode", text(mode)),
        ("transDistance", int(t.distance_km)),
        ("transporterName", text(plain(&t.transporter_name, 100))),
        ("transporterId", text(&t.transporter_id)),
        ("transDocNo", text(plain(&t.doc_no, 15))),
        ("transDocDate", t.doc_date.map_or(text(""), slashes)),
        (
            "vehicleNo",
            text(clean_vehicle(&t.vehicle_no).unwrap_or_default()),
        ),
        ("vehicleType", text(if mode == "1" { "R" } else { "" })),
        ("mainHsnCode", int(main.parse().unwrap_or(0))),
        ("itemList", J::List(items.collect())),
    ]);
    let file = vec![
        ("version", text("1.0.1118")),
        ("billLists", J::List(vec![bill])),
    ];
    Ok(J::Object(file).write())
}

#[cfg(test)]
mod tests {
    #[test]
    fn vehicle_numbers() {
        for (typed, clean) in [
            ("gj 05 ab 1234", Some("GJ05AB1234")),
            ("GJ-5-1234", Some("GJ51234")),
            ("GJ5", None),
            ("GJ05/AB/1234", None),
        ] {
            assert_eq!(super::clean_vehicle(typed).as_deref(), clean, "{typed}");
        }
    }
}

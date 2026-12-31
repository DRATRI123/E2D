//! E-invoice (INV-01) as JSON for upload by hand. The portal gives the IRN; the app never invents one.
//! Fields and limits: NIC e-invoice API 1.03 (docs/FACTS.md).
use crate::json::{J, int, percent, quantity, rupees, slashes, text};
use crate::papers::{Paper, PaperKind, Place, Problem, TaxLine, address, is_pin, plain, problem};
use crate::{OTHER_COUNTRY, SupplyReason, limit, uqc};
use bos_domain::{Paise, div_round};

/// The kind of supply, or why this document gets no e-invoice.
fn supply_type(p: &Paper) -> Result<&'static str, &'static str> {
    match (p.kind, p.reason) {
        (PaperKind::Challan, _)
        | (
            PaperKind::Invoice {
                bill_of_supply: true,
            },
            _,
        ) => Err("einvoice_not_needed"),
        (PaperKind::SelfInvoice, _) => match limit("einvoice_reverse_charge", p.date) {
            Some(_) => Ok("RCMDOM"),
            None => Err("einvoice_not_needed"),
        },
        (_, SupplyReason::SezWithTax) => Ok("SEZWP"),
        (_, SupplyReason::SezWithoutTax) => Ok("SEZWOP"),
        (_, SupplyReason::ExportWithTax) => Ok("EXPWP"),
        (_, SupplyReason::ExportWithoutTax) => Ok("EXPWOP"),
        _ if p.buyer.gstin.is_empty() => Err("einvoice_not_needed"),
        _ => Ok("B2B"),
    }
}

pub fn needed(p: &Paper) -> bool {
    supply_type(p).is_ok()
}

/// Unit price without tax, total and discount that fit together: the portal checks
/// quantity x price = total within one rupee, also for thousands of pieces.
fn price(l: &TaxLine) -> (i64, Paise, Paise) {
    let qty = l.qty_e3.max(1);
    // Rounded up to 3 decimals, so that the difference is never below zero.
    let unit_e3 = (i128::from(l.taxable) * 10_000 + i128::from(qty) - 1).div_euclid(qty.into());
    let total = div_round(unit_e3 * i128::from(qty), 10_000);
    (unit_e3 as i64, total, total - l.taxable)
}

fn contact(p: &Place, urp: &str, foreign: bool) -> Vec<(&'static str, J)> {
    let (one, two) = address(&p.address, 100);
    let mut o = vec![
        (
            "Gstin",
            text(if p.gstin.is_empty() { urp } else { &p.gstin }),
        ),
        ("LglNm", text(plain(&p.name, 100))),
        ("Addr1", text(one)),
    ];
    if two.chars().count() >= 3 {
        o.push(("Addr2", text(two)));
    }
    o.push(("Loc", text(plain(&p.city, 50))));
    let (pin, state) = if foreign {
        ("999999", OTHER_COUNTRY)
    } else {
        (p.pin.as_str(), p.state.as_str())
    };
    o.push(("Pin", int(pin.parse().unwrap_or(0))));
    o.push(("Stcd", text(state)));
    o
}

/// Checks what the portal would refuse for a place. `who` names it in the app.
fn check_place(p: &Paper, place: &Place, who: &str, foreign: bool, out: &mut Vec<Problem>) {
    let mut need = |ok: bool, code| {
        if !ok {
            out.push(problem(code, p, who));
        }
    };
    need(place.name.trim().chars().count() >= 3, "name_short");
    need(
        plain(&place.address, 100).chars().count() >= 3,
        "address_missing",
    );
    need(place.city.trim().chars().count() >= 3, "city_missing");
    need(foreign || is_pin(&place.pin), "pin_missing");
    need(foreign || !place.state.is_empty(), "state_missing");
}

fn item(p: &Paper, n: usize, l: &TaxLine) -> J {
    let (unit, total, discount) = price(l);
    let code = p.hsn(l);
    let mut o = vec![
        ("SlNo", text((n + 1).to_string())),
        ("PrdDesc", text(plain(&l.name, 300))),
        (
            "IsServc",
            text(if code.starts_with("99") { "Y" } else { "N" }),
        ),
        ("HsnCd", text(code)),
        ("Qty", quantity(l.qty_e3)),
    ];
    if l.free_e3 > 0 {
        o.push(("FreeQty", quantity(l.free_e3)));
    }
    o.extend([
        ("Unit", text(uqc(&l.unit))),
        ("UnitPrice", quantity(unit)),
        ("TotAmt", rupees(total)),
        ("Discount", rupees(discount)),
        ("AssAmt", rupees(l.taxable)),
        ("GstRt", percent(l.rate_bp)),
        ("IgstAmt", rupees(l.igst)),
        ("CgstAmt", rupees(l.cgst)),
        ("SgstAmt", rupees(l.sgst)),
        ("TotItemVal", rupees(l.total())),
    ]);
    if let Some((number, expiry)) = &l.batch {
        let number = plain(number, 20);
        if number.chars().count() >= 3 {
            let mut b = vec![("Nm", text(number))];
            if let Some(d) = expiry {
                b.push(("ExpDt", slashes(*d)));
            }
            o.push(("BchDtls", J::Object(b)));
        }
    }
    J::Object(o)
}

fn one(p: &Paper) -> Result<J, Vec<Problem>> {
    let kind = supply_type(p).map_err(|code| vec![problem(code, p, "")])?;
    let export = kind.starts_with("EXP");
    let own_invoice = p.kind == PaperKind::SelfInvoice;
    let mut bad = vec![];
    check_place(p, &p.seller, "seller", false, &mut bad);
    check_place(p, &p.buyer, "buyer", export, &mut bad);
    let mut start = p.number.chars();
    if !start
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() && c != '0')
    {
        bad.push(problem("number_not_allowed", p, &p.number));
    }
    for l in &p.lines {
        let code = p.hsn(l);
        if ![4, 6, 8].contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
            bad.push(problem("hsn_missing", p, &l.name));
        }
    }
    if p.lines.is_empty() || p.lines.len() > 1000 {
        bad.push(problem("too_many_lines", p, ""));
    }
    if !bad.is_empty() {
        bad.sort();
        bad.dedup();
        return Err(bad);
    }
    let sum = |f: fn(&TaxLine) -> Paise| rupees(p.lines.iter().map(f).sum());
    let version = match limit("einvoice_version", p.date) {
        Some(v) => format!("{}.{}", v / 10, v % 10),
        None => "1.1".into(),
    };
    let mut buyer = contact(&p.buyer, "URP", export);
    let pos = if export {
        OTHER_COUNTRY
    } else {
        &p.place_of_supply
    };
    let pos = if pos.is_empty() { &p.buyer.state } else { pos };
    buyer.insert(2, ("Pos", text(pos)));
    let doc_type = match p.kind {
        PaperKind::CreditNote => "CRN",
        PaperKind::DebitNote => "DBN",
        _ => "INV",
    };
    let mut o = vec![
        ("Version", text(version)),
        (
            "TranDtls",
            J::Object(vec![
                ("TaxSch", text("GST")),
                ("SupTyp", text(kind)),
                ("RegRev", text(if own_invoice { "Y" } else { "N" })),
                ("EcmGstin", J::Null),
                ("IgstOnIntra", text("N")),
            ]),
        ),
        (
            "DocDtls",
            J::Object(vec![
                ("Typ", text(doc_type)),
                ("No", text(&p.number)),
                ("Dt", slashes(p.date)),
            ]),
        ),
        ("SellerDtls", J::Object(contact(&p.seller, "URP", false))),
        ("BuyerDtls", J::Object(buyer)),
        (
            "ItemList",
            J::List(
                p.lines
                    .iter()
                    .enumerate()
                    .map(|(i, l)| item(p, i, l))
                    .collect(),
            ),
        ),
        (
            "ValDtls",
            J::Object(vec![
                ("AssVal", sum(|l| l.taxable)),
                ("CgstVal", sum(|l| l.cgst)),
                ("SgstVal", sum(|l| l.sgst)),
                ("IgstVal", sum(|l| l.igst)),
                ("RndOffAmt", rupees(p.round_off)),
                ("TotInvVal", rupees(p.payable)),
            ]),
        ),
    ];
    if let Some(b) = &p.original {
        let bill = J::Object(vec![("InvNo", text(&b.number)), ("InvDt", slashes(b.date))]);
        o.push((
            "RefDtls",
            J::Object(vec![("PrecDocDtls", J::List(vec![bill]))]),
        ));
    }
    Ok(J::Object(o))
}

/// One file for all these documents. When one of them is not complete there is no file.
pub fn build(papers: &[Paper]) -> Result<String, Vec<Problem>> {
    let (mut done, mut bad) = (vec![], vec![]);
    for p in papers {
        match one(p) {
            Ok(j) => done.push(j),
            Err(b) => bad.extend(b),
        }
    }
    if bad.is_empty() {
        Ok(J::List(done).write())
    } else {
        Err(bad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_and_quantity_give_the_total() {
        for (taxable, qty_e3) in [
            (17_059, 3_000),
            (1, 7_000),
            (99_999_999, 123_456),
            (1_000, 333),
            (50_000_001, 9_999_999),
        ] {
            let l = TaxLine {
                taxable,
                qty_e3,
                ..Default::default()
            };
            let (unit, total, discount) = price(&l);
            assert!(discount >= 0, "{taxable} {qty_e3} {discount}");
            assert_eq!(total - discount, taxable);
            // What the portal calculates from the rounded numbers in the file.
            let again = i128::from(unit) * i128::from(qty_e3) / 10_000;
            assert!((again - i128::from(total)).abs() <= 1);
        }
    }
}

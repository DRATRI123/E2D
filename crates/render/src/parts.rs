//! Texts that every paper size shows in the same way.
use crate::Language;
use bos_compliance_in::state;
use bos_documents::{DocType, PrintBill};
use bos_domain::format::money;

/// 199.00, or 0.1234 when the price has more places.
pub fn unit_price(e4: i64) -> String {
    let paise = money(e4 / 100);
    match e4 % 100 {
        0 => paise,
        rest => format!("{paise}{rest:02}")
            .trim_end_matches('0')
            .to_string(),
    }
}

pub fn both_names(name: &str, alt: &str, lang: Language) -> (String, String) {
    match lang {
        _ if alt.is_empty() || alt == name => (name.into(), String::new()),
        Language::English => (name.into(), String::new()),
        Language::Local(_) => (alt.into(), String::new()),
        Language::Beside(_) => (name.into(), alt.into()),
    }
}

pub fn state_name(code: &str, lang: Language) -> String {
    state(code).map_or(String::new(), |s| {
        let name = if lang == Language::HINDI { &s.2 } else { &s.1 };
        format!("{} ({name})", s.0)
    })
}

pub fn title(t: DocType, lang: Language) -> String {
    lang.text(&t.as_str().replace('_', "-"))
}

/// Shows tax columns. A quotation of an unregistered shop has none.
pub fn taxed(b: &PrintBill) -> bool {
    b.doc_type == DocType::TaxInvoice || b.cgst + b.sgst + b.igst != 0
}

/// Label and value of the lines beside the title.
pub fn facts(b: &PrintBill, lang: Language) -> Vec<(String, String)> {
    let number = if b.doc_type.is_bill() {
        "bill-no"
    } else {
        "number"
    };
    let mut out = vec![
        (lang.text(number), b.number.clone()),
        (lang.text("date"), b.date.indian()),
    ];
    if let Some(d) = b.due_date {
        let key = if b.doc_type.is_offer() {
            "valid-until"
        } else {
            "due-date"
        };
        out.push((lang.text(key), d.indian()));
    }
    if let Some((number, date)) = &b.against {
        out.push((
            lang.text("against-bill"),
            format!("{number}, {}", date.indian()),
        ));
    }
    out
}

/// "Batch: A12 · Expiry: 05/2027"
pub fn details(list: &[(String, String)], lang: Language) -> String {
    let one = |(key, value): &(String, String)| format!("{}: {value}", lang.text(key));
    list.iter().map(one).collect::<Vec<_>>().join(" · ")
}

/// Sentences that the law asks for, and warnings.
pub fn remarks(b: &PrintBill, lang: Language) -> Vec<String> {
    let mut keys = vec![];
    if b.composition && b.doc_type.is_bill() {
        keys.push("composition-note".to_string());
    }
    if !b.zero_rated.is_empty() {
        keys.push(b.zero_rated.replace('_', "-"));
    }
    if matches!(
        b.doc_type,
        DocType::Quotation | DocType::Estimate | DocType::ProForma
    ) {
        keys.push("not-an-invoice".into());
    }
    keys.iter().map(|k| lang.text(k)).collect()
}

/// Rows between the items and the total.
pub fn sums(b: &PrintBill, lang: Language) -> Vec<(String, i64)> {
    let mut rows = vec![];
    if b.discount_total != 0 {
        rows.push(("total-discount", b.discount_total));
    }
    if taxed(b) {
        rows.push(("taxable", b.taxable));
        if b.inter_state {
            rows.push(("igst", b.igst));
        } else {
            rows.push(("cgst", b.cgst));
            rows.push(("sgst", b.sgst));
        }
    }
    if b.round_off != 0 {
        rows.push(("round-off", b.round_off));
    }
    rows.into_iter().map(|(k, v)| (lang.text(k), v)).collect()
}

/// Amount still to pay for this bill when it was made. The printed bill keeps saying this.
fn due(b: &PrintBill) -> i64 {
    if b.doc_type.is_bill() && !b.cancelled {
        (b.payable - b.extras.paid).max(0)
    } else {
        0
    }
}

/// Rows below the total: received, to pay, earlier dues.
pub fn money_rows(b: &PrintBill, lang: Language) -> Vec<(String, i64)> {
    if !b.doc_type.is_bill() || b.cancelled {
        return vec![];
    }
    let mut rows = vec![];
    if b.extras.paid != 0 {
        rows.push(("received", b.extras.paid));
        rows.push(("balance-due", due(b)));
    }
    if let Some(earlier) = b.extras.earlier_due.filter(|e| *e != 0) {
        rows.push(("earlier-due", earlier));
        rows.push(("total-due", earlier + due(b)));
    }
    rows.into_iter().map(|(k, v)| (lang.text(k), v)).collect()
}

/// Payment request for what is left now, so that a second print never asks for money twice. A scanned code is no proof that the money arrived.
pub fn upi_link(b: &PrintBill) -> Option<String> {
    let e = &b.extras;
    let amount = b.left;
    if e.upi_id.is_empty() || amount <= 0 {
        return None;
    }
    let name = if e.upi_name.is_empty() {
        &b.seller.name
    } else {
        &e.upi_name
    };
    Some(format!(
        "upi://pay?pa={}&pn={}&am={}.{:02}&cu=INR&tn={}",
        escape(&e.upi_id, "@"),
        escape(name, ""),
        amount / 100,
        amount % 100,
        escape(&b.number, ""),
    ))
}

fn escape(s: &str, keep: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || "-_.".contains(c) || (b.is_ascii() && keep.contains(c)) {
            out.push(c);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// Short text for a message.
pub fn share_text(b: &PrintBill, lang: Language) -> String {
    let (seller, _) = both_names(&b.seller.name, &b.seller.name_alt, lang);
    let mut out = vec![seller, format!("{} {}", title(b.doc_type, lang), b.number)];
    out.push(format!("{}: {}", lang.text("date"), b.date.indian()));
    out.push(format!("{}: ₹{}", lang.text("total"), money(b.payable)));
    if b.left > 0 && b.left != b.payable {
        out.push(format!("{}: ₹{}", lang.text("balance-due"), money(b.left)));
    }
    if b.left > 0 && !b.extras.upi_id.is_empty() {
        out.push(format!("UPI: {}", b.extras.upi_id));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_keeps_special_letters_safe() {
        assert_eq!(escape("asha@okaxis", "@"), "asha@okaxis");
        assert_eq!(
            escape("A1/26-27/00042 & नी", ""),
            "A1%2F26-27%2F00042%20%26%20%E0%A4%A8%E0%A5%80"
        );
        assert_eq!(unit_price(1_234_567), "123.4567");
        assert_eq!(unit_price(1_990_000), "199.00");
    }
}

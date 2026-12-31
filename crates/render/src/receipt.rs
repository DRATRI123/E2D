//! Receipts for 80 mm and 58 mm printers: one long page, black only.
use crate::canvas::{BLACK, Canvas, MM58, MM80, Style};
use crate::labels::Language;
use crate::parts::*;
use crate::text::{drawable, width, wrap};
use crate::{CopyMark, Pictures};
use bos_documents::{Paper, PrintBill, PrintOptions};
use bos_domain::format::{money, percent, quantity};

const TEXT: Style = Style::new(8.0, false, BLACK);
const BOLD: Style = Style::new(8.0, true, BLACK);

pub(crate) struct Receipt {
    pub c: Canvas,
}

impl Receipt {
    pub fn new(paper: Paper) -> Self {
        let mut c = Canvas::new(if paper == Paper::Mm58 { MM58 } else { MM80 });
        c.y += 10.0;
        Self { c }
    }
    fn room(&self) -> f32 {
        self.c.right_edge() - self.c.left_edge()
    }
    pub fn middle(&mut self, s: Style, text: &str) {
        for l in wrap(text, s.size, s.bold, self.room()) {
            let x = self.c.left_edge() + (self.room() - width(&drawable(&l), s.size, s.bold)) / 2.0;
            self.c.left(x, self.c.y, s, &l);
            self.c.y += s.leading();
        }
    }
    pub fn text(&mut self, s: Style, text: &str) {
        self.c.y = self
            .c
            .block(self.c.left_edge(), self.c.y, self.room(), s, text);
    }
    /// Label on the left and amount on the right; a long label wraps before the amount.
    pub fn pair(&mut self, s: Style, label: &str, amount: &str) {
        let w = width(&drawable(amount), s.size, s.bold);
        self.c.right(self.c.right_edge(), self.c.y, s, amount);
        let below = self.c.block(
            self.c.left_edge(),
            self.c.y,
            self.room() - w - 6.0,
            s,
            label,
        );
        self.c.y = below.max(self.c.y + s.leading());
    }
    pub fn rule(&mut self) {
        self.c.rule(
            self.c.left_edge(),
            self.c.right_edge(),
            self.c.y - 6.0,
            BLACK,
        );
        self.c.y += 5.0;
    }
    pub fn picture(&mut self, data: &[u8]) {
        let max = (self.room() * 0.6, 44.0);
        // Measured once off the page to find the centre.
        let (w, _) = Canvas::new(MM80).picture(0.0, 0.0, max, data, false);
        let x = self.c.left_edge() + (self.room() - w) / 2.0;
        let (_, h) = self.c.picture(x, self.c.y - 8.0, max, data, false);
        self.c.y += h + 4.0;
    }
}

pub(crate) fn layout(
    b: &PrintBill,
    lang: Language,
    o: &PrintOptions,
    pictures: &Pictures,
    copy: Option<CopyMark>,
) -> Canvas {
    let t = |key: &str| lang.text(key);
    let mut r = Receipt::new(o.paper);
    if let Some(logo) = pictures.logo.as_ref().filter(|_| o.logo) {
        r.picture(logo);
    }
    let (name, alt) = both_names(&b.seller.name, &b.seller.name_alt, lang);
    r.middle(Style::new(12.0, true, BLACK), &name);
    r.middle(Style::new(10.0, true, BLACK), &alt);
    r.middle(TEXT, &b.seller.address);
    for (key, value) in [("phone", &b.seller.phone), ("gstin", &b.seller.gstin)] {
        if !value.is_empty() {
            r.middle(TEXT, &format!("{}: {value}", t(key)));
        }
    }
    r.rule();
    r.middle(Style::new(10.0, true, BLACK), &title(b.doc_type, lang));
    // Only the second and third copy say so: a receipt has little room.
    match copy {
        Some(CopyMark::Duplicate) => r.middle(TEXT, &t("duplicate")),
        Some(CopyMark::Triplicate) => r.middle(TEXT, &t("triplicate")),
        _ => {}
    }
    if b.cancelled {
        r.middle(Style::new(12.0, true, BLACK), &t("cancelled"));
    }
    for (key, value) in facts(b, lang) {
        r.text(TEXT, &format!("{key}: {value}"));
    }
    let (name, _) = both_names(&b.buyer.name, &b.buyer.name_alt, lang);
    if !name.is_empty() {
        r.text(BOLD, &name);
        for (key, value) in [("phone", &b.buyer.phone), ("gstin", &b.buyer.gstin)] {
            if !value.is_empty() {
                r.text(TEXT, &format!("{}: {value}", t(key)));
            }
        }
    }
    if !b.place_of_supply.is_empty() && (b.inter_state || !b.buyer.gstin.is_empty()) {
        r.text(
            TEXT,
            &format!(
                "{}: {}",
                t("place-of-supply"),
                state_name(&b.place_of_supply, lang)
            ),
        );
    }
    for (key, value) in b.details.iter().chain(&b.irn) {
        r.text(TEXT, &format!("{}: {value}", t(key)));
    }
    if !b.signed_qr.is_empty() {
        let side = r.room().min(150.0);
        let x = r.c.left_edge() + (r.room() - side) / 2.0;
        r.c.qr(x, r.c.y - 8.0, side, &b.signed_qr);
        r.c.y += side + 4.0;
    }
    for remark in remarks(b, lang) {
        r.text(TEXT, &remark);
    }
    r.rule();
    let with_tax = taxed(b);
    for l in &b.lines {
        let (name, alt) = both_names(&l.name, &l.name_alt, lang);
        r.text(BOLD, &name);
        r.text(TEXT, &alt);
        r.text(TEXT, &details(&l.details, lang));
        let mut what = format!(
            "{} {} x {}",
            quantity(l.qty),
            l.unit,
            unit_price(l.unit_price)
        );
        if l.free_qty.0 > 0 {
            what += &format!(" + {} {}", quantity(l.free_qty), t("free"));
        }
        if l.discount != 0 {
            what += &format!(" - {}", money(l.discount));
        }
        if with_tax {
            what += &format!("  {}%", percent(l.rate_bp));
        }
        if o.hsn && !l.hsn.is_empty() {
            what += &format!("  HSN {}", l.hsn);
        }
        r.pair(TEXT, &what, &money(l.total));
    }
    for x in &b.charges {
        r.pair(TEXT, &x.name, &money(x.total));
    }
    r.rule();
    for (key, amount) in sums(b, lang) {
        r.pair(TEXT, &key, &money(amount));
    }
    r.c.y += 4.0;
    r.pair(
        Style::new(12.0, true, BLACK),
        &t("total"),
        &format!("₹{}", money(b.payable)),
    );
    for (key, amount) in money_rows(b, lang) {
        r.pair(BOLD, &key, &money(amount));
    }
    if o.tax_summary && with_tax && b.tax_rows.len() > 1 {
        r.rule();
        for x in &b.tax_rows {
            let tax = x.cgst + x.sgst + x.igst;
            let label = format!("{} {}%  {}", x.hsn, percent(x.rate_bp), money(x.taxable));
            r.pair(TEXT, label.trim(), &money(tax));
        }
    }
    r.rule();
    if let Some(link) = upi_link(b).filter(|_| o.upi_qr) {
        let side = r.room().min(130.0);
        let x = r.c.left_edge() + (r.room() - side) / 2.0;
        let y = r.c.y - 10.0;
        r.c.qr(x, y, side, &link);
        r.c.y = y + side + 8.0;
        r.middle(TEXT, &t("scan-to-pay"));
        r.middle(TEXT, &b.extras.upi_id);
        r.middle(TEXT, &format!("₹{}", money(b.left)));
    }
    if o.bank {
        r.middle(TEXT, &b.extras.bank);
    }
    r.middle(TEXT, &b.notes);
    if o.terms {
        r.middle(TEXT, &b.terms);
    }
    r.c
}

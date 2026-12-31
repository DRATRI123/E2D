//! Bills and all other sales documents on A4 and A5.
use crate::canvas::{A4, A5, BODY, Canvas, INK, LINE, RED, Rgb, SMALL, STRONG, Style};
use crate::labels::Language;
use crate::parts::*;
use crate::text::wrap;
use crate::{CopyMark, Pictures};
use bos_documents::{DocType, Paper, PrintBill, PrintLine, PrintOptions};
use bos_domain::format::{money, percent, quantity};
use bos_domain::words;

pub(crate) struct Column {
    pub title: String,
    /// Left edge of text columns, right edge of number columns.
    pub x: f32,
    pub width: f32,
    pub number: bool,
}

struct Page<'a> {
    b: &'a PrintBill,
    lang: Language,
    o: &'a PrintOptions,
    pictures: &'a Pictures,
    main: Rgb,
    small: bool,
    /// Goods and quantities only, for the person who packs.
    packing: bool,
}

/// rrggbb. Anything else, and colours too light to read, become the normal ink.
pub(crate) fn color(hex: &str) -> Rgb {
    let part = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|p| u8::from_str_radix(p, 16).ok())
    };
    match (part(0), part(2), part(4)) {
        (Some(r), Some(g), Some(b)) if hex.len() == 6 => {
            let light = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
            if light > 150 { INK } else { (r, g, b) }
        }
        _ => INK,
    }
}

pub(crate) fn layout(
    b: &PrintBill,
    lang: Language,
    o: &PrintOptions,
    pictures: &Pictures,
    copy: Option<CopyMark>,
    packing: bool,
) -> Canvas {
    let small = o.paper == Paper::A5;
    let mut c = Canvas::new(if small { A5 } else { A4 });
    let p = Page {
        b,
        lang,
        o,
        pictures,
        main: color(&o.color),
        small,
        packing,
    };
    p.header(&mut c, copy);
    p.items(&mut c);
    if packing {
        p.packed(&mut c);
        return c;
    }
    let texts_done = p.totals(&mut c);
    if o.tax_summary && taxed(b) && !b.tax_rows.is_empty() {
        p.tax_table(&mut c);
    }
    p.ending(&mut c);
    if !texts_done {
        p.texts(&mut c);
    }
    c
}

pub(crate) fn table_head(c: &mut Canvas, cols: &[Column], right: f32) {
    let style = Style::new(8.0, true, INK);
    let titles: Vec<Vec<String>> = cols
        .iter()
        .map(|k| wrap(&k.title, style.size, true, k.width))
        .collect();
    let rows = titles.iter().map(Vec::len).max().unwrap_or(1) as f32;
    let height = rows * style.leading() + 6.0;
    c.shade(c.left_edge(), right, c.y - 2.0, height);
    for (col, lines) in cols.iter().zip(&titles) {
        for (i, l) in lines.iter().enumerate() {
            let y = c.y + 9.0 + i as f32 * style.leading();
            if col.number {
                c.right(col.x, y, style, l)
            } else {
                c.left(col.x, y, style, l)
            }
        }
    }
    c.y += height + 10.0;
}

impl Page<'_> {
    fn t(&self, key: &str) -> String {
        self.lang.text(key)
    }

    /// HSN codes are mandatory on tax invoices of larger shops, so they always stay somewhere.
    fn hsn_column(&self) -> bool {
        self.o.hsn && !self.small && self.b.lines.iter().any(|l| !l.hsn.is_empty())
    }

    fn money_columns(&self, wanted: &mut Vec<(&str, f32)>) {
        wanted.push(("rate", 58.0));
        if self.b.lines.iter().any(|l| l.discount != 0) {
            wanted.push(("discount", 52.0));
        }
        if taxed(self.b) {
            wanted.push(("tax-rate", 40.0));
            if !self.small {
                wanted.push(("taxable", 66.0));
            }
        }
        wanted.push(("amount", 72.0));
    }

    /// Serial and item stand first, the rest is shown only when it is used.
    fn columns(&self, c: &Canvas) -> Vec<Column> {
        let mut wanted: Vec<(&str, f32)> = vec![];
        if self.hsn_column() {
            wanted.push(("hsn", 50.0));
        }
        wanted.push(("quantity", if self.packing { 90.0 } else { 56.0 }));
        if self.packing {
            wanted.push(("packed", 60.0));
        } else {
            self.money_columns(&mut wanted);
        }
        let (left, mut edge) = (c.left_edge(), c.right_edge() - 4.0);
        let mut out = vec![];
        for (key, w) in wanted.into_iter().rev() {
            out.push(Column {
                title: self.t(key),
                x: edge,
                width: w - 6.0,
                number: true,
            });
            edge -= w;
        }
        let item = left + 26.0;
        out.push(Column {
            title: self.t("item"),
            x: item,
            width: edge - item - 4.0,
            number: false,
        });
        out.push(Column {
            title: self.t("serial"),
            x: left + 4.0,
            width: 20.0,
            number: false,
        });
        out.reverse();
        out
    }

    fn cells(&self, l: &PrintLine) -> Vec<String> {
        let b = self.b;
        let mut qty = format!("{} {}", quantity(l.qty), l.unit);
        if l.free_qty.0 > 0 {
            qty += &format!(" + {} {}", quantity(l.free_qty), self.t("free"));
        }
        let mut out = vec![];
        if self.hsn_column() {
            out.push(l.hsn.clone());
        }
        out.push(qty);
        if self.packing {
            out.push("[    ]".into());
            return out;
        }
        out.push(unit_price(l.unit_price));
        if b.lines.iter().any(|l| l.discount != 0) {
            out.push(if l.discount == 0 {
                String::new()
            } else {
                money(l.discount)
            });
        }
        if taxed(b) {
            out.push(percent(l.rate_bp));
            if !self.small {
                out.push(money(l.taxable));
            }
        }
        out.push(money(l.total));
        out
    }

    fn contact_lines(&self, c: &mut Canvas, mut y: f32, max: f32, buyer: bool) -> f32 {
        let who = if buyer { &self.b.buyer } else { &self.b.seller };
        let x = c.left_edge();
        y = c.block(x, y, max, BODY, &who.address);
        for (key, value) in [("phone", &who.phone), ("gstin", &who.gstin)] {
            if !value.is_empty() {
                y = c.block(x, y, max, BODY, &format!("{}: {value}", self.t(key)));
            }
        }
        y
    }

    fn header(&self, c: &mut Canvas, copy: Option<CopyMark>) {
        let (b, lang) = (self.b, self.lang);
        let (left, right) = (c.left_edge(), c.right_edge());
        let half = (right - left) * 0.58;
        let top = c.y;
        let mut y = top + 14.0;
        if let Some(logo) = self.pictures.logo.as_ref().filter(|_| self.o.logo) {
            let (_, h) = c.picture(left, top, (150.0, 52.0), logo, false);
            if h > 0.0 {
                y = top + h + 22.0;
            }
        }
        let big = Style::new(17.0, true, self.main);
        let (name, alt) = both_names(&b.seller.name, &b.seller.name_alt, lang);
        y = c.block(left, y, half, big, &name);
        if !alt.is_empty() {
            y = c.block(left, y - 4.0, half, Style { size: 12.0, ..big }, &alt);
        }
        y = self.contact_lines(c, y - 4.0, half, false);

        let side = right - left - half - 12.0;
        let mut ry = c.block_right(
            right,
            top + 14.0,
            side,
            Style::new(14.0, true, INK),
            &if self.packing {
                self.t("packing-list")
            } else {
                title(b.doc_type, lang)
            },
        );
        ry -= 5.0;
        if let Some(mark) = copy {
            let key = match mark {
                CopyMark::Original => "original",
                CopyMark::Duplicate => "duplicate",
                CopyMark::Triplicate => "triplicate",
            };
            ry = c.block_right(right, ry, side, SMALL, &self.t(key));
        }
        if b.cancelled {
            ry = c.block_right(
                right,
                ry + 7.0,
                side,
                Style::new(14.0, true, RED),
                &self.t("cancelled"),
            );
        }
        ry += 5.0;
        for (key, value) in facts(b, lang) {
            ry = c.block_right(right, ry, side, STRONG, &format!("{key}: {value}"));
        }
        c.y = y.max(ry) + 2.0;
        for r in remarks(b, lang) {
            c.y = c.block(left, c.y + 4.0, right - left, SMALL, &r);
        }
        c.rule(left, right, c.y - 4.0, LINE);
        c.y += 12.0;

        let top = c.y;
        c.left(left, top, SMALL, &self.t("bill-to"));
        let (name, alt) = both_names(&b.buyer.name, &b.buyer.name_alt, lang);
        let name = if name.is_empty() {
            self.t("walk-in")
        } else {
            name
        };
        let mut y = c.block(
            left,
            top + 13.0,
            half,
            Style {
                size: 11.0,
                ..STRONG
            },
            &name,
        );
        y = c.block(left, y, half, BODY, &alt);
        y = self.contact_lines(c, y, half, true);
        if !b.place_of_supply.is_empty() {
            c.right(right, top, SMALL, &self.t("place-of-supply"));
            c.right(
                right,
                top + 13.0,
                BODY,
                &state_name(&b.place_of_supply, lang),
            );
        }
        let mut ry = top + 28.0;
        for (key, value) in &b.details {
            let line = format!("{}: {value}", self.t(key));
            ry = c.block_right(right, ry, right - left - half - 12.0, SMALL, &line);
        }
        c.y = y.max(ry) + 4.0;
        if !self.packing && !(b.signed_qr.is_empty() && b.irn.is_empty()) {
            self.einvoice(c);
        }
    }

    /// Number and signed QR code of the e-invoice portal. The code holds long text, so it is large.
    fn einvoice(&self, c: &mut Canvas) {
        let (left, right, side) = (c.left_edge(), c.right_edge(), 118.0);
        let (top, mut x) = (c.y, left);
        if !self.b.signed_qr.is_empty() {
            c.qr(left - 6.0, top - 8.0, side, &self.b.signed_qr);
            x += side + 4.0;
        }
        let mut y = c.block(x, top + 6.0, right - x, STRONG, &self.t("e-invoice"));
        for (key, value) in &self.b.irn {
            y = c.block(x, y, right - x, SMALL, &format!("{}: {value}", self.t(key)));
        }
        let below = if x > left { top + side } else { y };
        c.y = below.max(y) + 6.0;
    }

    /// Below the packing list: who packed and who checked.
    fn packed(&self, c: &mut Canvas) {
        c.need(50.0);
        let count = self.b.lines.len();
        c.left(
            c.left_edge(),
            c.y + 4.0,
            STRONG,
            &format!("{}: {count}", self.t("items-count")),
        );
        c.y += 34.0;
        c.left(
            c.left_edge(),
            c.y,
            BODY,
            &format!("{}: ______________", self.t("packed-by")),
        );
        c.right(
            c.right_edge(),
            c.y,
            BODY,
            &format!("{}: ______________", self.t("checked-by")),
        );
        c.y += 14.0;
    }

    fn items(&self, c: &mut Canvas) {
        let cols = self.columns(c);
        table_head(c, &cols, c.right_edge());
        for (i, l) in self.b.lines.iter().enumerate() {
            let (name, mut alt) = both_names(&l.name, &l.name_alt, self.lang);
            if self.small && self.o.hsn && !l.hsn.is_empty() {
                alt = format!("{alt}\nHSN {}", l.hsn);
            }
            if !l.details.is_empty() {
                alt = format!("{alt}\n{}", details(&l.details, self.lang));
            }
            let alt = alt.trim_start().to_string();
            self.row(c, &cols, &(i + 1).to_string(), &name, &alt, &self.cells(l));
        }
        for charge in self.b.charges.iter().filter(|_| !self.packing) {
            let mut cells = vec![String::new(); cols.len() - 3];
            cells.push(money(charge.total));
            if taxed(self.b) {
                let at = cells.len() - if self.small { 2 } else { 3 };
                cells[at] = percent(charge.rate_bp);
                if !self.small {
                    cells[at + 1] = money(charge.taxable);
                }
            }
            self.row(c, &cols, "", &charge.name, "", &cells);
        }
    }

    fn row(
        &self,
        c: &mut Canvas,
        cols: &[Column],
        serial: &str,
        name: &str,
        alt: &str,
        cells: &[String],
    ) {
        let names = wrap(name, BODY.size, false, cols[1].width);
        let alts = wrap(alt, SMALL.size, false, cols[1].width);
        let numbers: Vec<Vec<String>> = cells
            .iter()
            .zip(&cols[2..])
            .map(|(t, k)| wrap(t, BODY.size, false, k.width))
            .collect();
        let text_rows = names.len() as f32 * BODY.leading() + alts.len() as f32 * SMALL.leading();
        let number_rows = numbers.iter().map(Vec::len).max().unwrap_or(1) as f32 * BODY.leading();
        let height = text_rows.max(number_rows) + 5.0;
        if c.need(height) {
            table_head(c, cols, c.right_edge());
        }
        let y = c.y;
        c.left(cols[0].x, y, BODY, serial);
        let mut ty = y;
        for (lines, style) in [(&names, BODY), (&alts, SMALL)] {
            for n in lines {
                c.left(cols[1].x, ty, style, n);
                ty += style.leading();
            }
        }
        for (k, lines) in cols[2..].iter().zip(&numbers) {
            for (j, n) in lines.iter().enumerate() {
                c.right(k.x, y + j as f32 * BODY.leading(), BODY, n);
            }
        }
        c.y += height;
        c.rule(c.left_edge(), c.right_edge(), c.y - 11.0, LINE);
        c.y += 2.0;
    }

    fn totals(&self, c: &mut Canvas) -> bool {
        let (b, lang) = (self.b, self.lang);
        let (left, right) = (c.left_edge(), c.right_edge());
        let rows = sums(b, lang);
        let after = money_rows(b, lang);
        c.need(60.0 + (rows.len() + after.len()) as f32 * 14.0);
        c.y += 4.0;
        let label_x = right - 210.0;
        let top = c.y;
        let line = |c: &mut Canvas, (key, amount): &(String, i64), style: Style| {
            c.left(label_x, c.y, style, key);
            c.right(right - 4.0, c.y, style, &money(*amount));
            c.y += 14.0;
        };
        rows.iter().for_each(|r| line(c, r, BODY));
        c.rule(label_x, right, c.y - 8.0, LINE);
        c.y += 7.0;
        let big = Style::new(13.0, true, self.main);
        c.left(label_x, c.y, big, &self.t("total"));
        c.right(right - 4.0, c.y, big, &format!("₹ {}", money(b.payable)));
        c.y += 18.0;
        let last = after.len().saturating_sub(1);
        after
            .iter()
            .enumerate()
            .for_each(|(i, r)| line(c, r, if i == last { STRONG } else { BODY }));

        let room = label_x - left - 20.0;
        c.left(left, top, SMALL, &self.t("in-words"));
        let mut y = top + 13.0;
        if lang != Language::English {
            y = c.block(left, y, room, BODY, &words::hindi(b.payable));
        }
        if lang != Language::Hindi {
            y = c.block(left, y, room, BODY, &words::english(b.payable));
        }
        // Short notes and terms fit in the empty space beside the totals.
        let texts = self.note_texts();
        let size: f32 = texts
            .iter()
            .map(|(_, t)| 16.0 + wrap(t, SMALL.size, false, room).len() as f32 * SMALL.leading())
            .sum();
        let fits = y + size < c.y.max(y + 60.0);
        if fits {
            for (key, text) in texts {
                c.left(left, y + 4.0, STRONG, &self.t(key));
                y = c.block(left, y + 16.0, room, SMALL, text);
            }
        }
        c.y = c.y.max(y) + 6.0;
        fits
    }

    fn note_texts(&self) -> Vec<(&'static str, &str)> {
        let terms = if self.o.terms {
            self.b.terms.as_str()
        } else {
            ""
        };
        [("notes", self.b.notes.as_str()), ("terms", terms)]
            .into_iter()
            .filter(|t| !t.1.is_empty())
            .collect()
    }

    fn tax_table(&self, c: &mut Canvas) {
        let b = self.b;
        let left = c.left_edge();
        let edges = [left + 175.0, left + 265.0, left + 350.0];
        c.need(60.0);
        c.left(left, c.y, SMALL, &self.t("tax-summary"));
        c.y += 8.0;
        let column = |key: &str, x: f32, width: f32, number: bool| Column {
            title: self.t(key),
            x,
            width,
            number,
        };
        let mut cols = vec![
            column("hsn", left + 4.0, 52.0, false),
            column("tax-rate", left + 100.0, 42.0, true),
            column("taxable", edges[0], 70.0, true),
        ];
        let taxes: &[&str] = if b.inter_state {
            &["igst"]
        } else {
            &["cgst", "sgst"]
        };
        cols.extend(
            taxes
                .iter()
                .zip(&edges[1..])
                .map(|(k, x)| column(k, *x, 78.0, true)),
        );
        table_head(c, &cols, edges[taxes.len()] + 4.0);
        for t in &b.tax_rows {
            c.need(13.0);
            c.left(left + 4.0, c.y, BODY, &t.hsn);
            c.right(left + 100.0, c.y, BODY, &percent(t.rate_bp));
            c.right(edges[0], c.y, BODY, &money(t.taxable));
            let values: &[i64] = if b.inter_state {
                &[t.igst]
            } else {
                &[t.cgst, t.sgst]
            };
            for (v, x) in values.iter().zip(&edges[1..]) {
                c.right(*x, c.y, BODY, &money(*v));
            }
            c.y += 13.0;
        }
        c.y += 6.0;
    }

    /// Payment details on the left, signature on the right, then notes and terms.
    fn ending(&self, c: &mut Canvas) {
        let (b, o) = (self.b, self.o);
        let (left, right) = (c.left_edge(), c.right_edge());
        let half = (right - left) * 0.56;
        let link = upi_link(b).filter(|_| o.upi_qr);
        let bank = if o.bank && b.doc_type != DocType::CreditNote {
            b.extras.bank.as_str()
        } else {
            ""
        };
        c.need(if link.is_some() { 100.0 } else { 84.0 });
        let top = c.y + 6.0;
        let (mut y, mut x) = (top, left);
        if let Some(link) = &link {
            c.qr(left - 6.0, top - 6.0, 92.0, link);
            c.left(left, top + 94.0, SMALL, &self.t("scan-to-pay"));
            y = top + 106.0;
            x = left + 96.0;
        }
        let mut by = top + 4.0;
        if !bank.is_empty() || link.is_some() {
            let room = left + half - x;
            if !bank.is_empty() {
                c.left(x, by, SMALL, &self.t("bank-details"));
                by = c.block(x, by + 13.0, room, BODY, bank);
            }
            if !b.extras.upi_id.is_empty() && link.is_some() {
                let text = format!("UPI: {}\n₹{}", b.extras.upi_id, money(b.left));
                by = c.block(x, by, room, BODY, &text);
            }
        }
        let (name, _) = both_names(&b.seller.name, &b.seller.name_alt, self.lang);
        let line = format!("{} {name}", self.t("for-business"));
        let line = wrap(&line, STRONG.size, true, right - left - half - 10.0)
            .into_iter()
            .next()
            .unwrap_or_default();
        c.right(right, top + 4.0, STRONG, &line);
        if let Some(s) = self.pictures.signature.as_ref().filter(|_| o.signature) {
            c.picture(right, top + 9.0, (120.0, 36.0), s, true);
        }
        c.right(right, top + 56.0, SMALL, &self.t("signature"));
        c.y = y.max(by).max(top + 62.0) + 8.0;
    }

    fn texts(&self, c: &mut Canvas) {
        let (left, right) = (c.left_edge(), c.right_edge());
        for (key, text) in self.note_texts() {
            c.need(26.0);
            c.left(left, c.y, STRONG, &self.t(key));
            c.y += 12.0;
            for l in wrap(text, SMALL.size, false, right - left) {
                c.need(SMALL.leading());
                c.left(left, c.y, SMALL, &l);
                c.y += SMALL.leading();
            }
            c.y += 4.0;
        }
    }
}

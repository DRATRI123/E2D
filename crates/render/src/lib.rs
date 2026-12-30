//! A4 bill as PDF. The same bill always gives the same bytes.
mod labels;
mod text;

pub use labels::Language;

use bos_compliance_in::state;
use bos_documents::{DocType, PrintBill, PrintLine};
use bos_domain::format::{money, percent, quantity};
use bos_domain::words;
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Paint, Stroke};
use krilla::text::TextDirection;
use text::{drawable, runs, typeface, width, wrap};

#[derive(Debug, thiserror::Error)]
#[error("the PDF could not be made: {0}")]
pub struct RenderError(String);

const PAGE: (f32, f32) = (595.28, 841.89);
const MARGIN: f32 = 36.0;
const RIGHT: f32 = PAGE.0 - MARGIN;
const BOTTOM: f32 = PAGE.1 - MARGIN - 16.0;

type Rgb = (u8, u8, u8);

fn paint((r, g, b): Rgb) -> Paint {
    rgb::Color::new(r, g, b).into()
}

const INK: Rgb = (20, 32, 27);
const MUTED: Rgb = (91, 102, 96);
const BRAND: Rgb = (11, 110, 79);
const LINE: Rgb = (200, 206, 202);
const SHADE: Rgb = (238, 243, 240);
const RED: Rgb = (179, 38, 30);

enum Op {
    Text {
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        color: Rgb,
        text: String,
    },
    Rule {
        y: f32,
        x0: f32,
        x1: f32,
    },
    Shade {
        y: f32,
        height: f32,
        right: f32,
    },
}

#[derive(Clone, Copy)]
struct Style {
    size: f32,
    bold: bool,
    color: Rgb,
}

const BODY: Style = Style {
    size: 9.0,
    bold: false,
    color: INK,
};
const STRONG: Style = Style {
    size: 9.0,
    bold: true,
    color: INK,
};
const SMALL: Style = Style {
    size: 8.0,
    bold: false,
    color: MUTED,
};

impl Style {
    /// Hindi letters need more height than Latin ones.
    fn leading(self) -> f32 {
        self.size * 1.45
    }
}

/// Positioned drawing steps, page by page, so the page count is known before drawing.
struct Canvas {
    pages: Vec<Vec<Op>>,
    y: f32,
}

impl Canvas {
    fn push(&mut self, op: Op) {
        self.pages.last_mut().expect("a page is open").push(op);
    }
    fn left(&mut self, x: f32, y: f32, s: Style, t: &str) {
        let text = drawable(t);
        self.push(Op::Text {
            x,
            y,
            size: s.size,
            bold: s.bold,
            color: s.color,
            text,
        });
    }
    fn right(&mut self, x: f32, y: f32, s: Style, t: &str) {
        let w = width(&drawable(t), s.size, s.bold);
        self.left(x - w, y, s, t);
    }
    /// Writes wrapped text and returns the y below it.
    fn block(&mut self, x: f32, mut y: f32, max: f32, s: Style, t: &str) -> f32 {
        for l in wrap(t, s.size, s.bold, max) {
            self.left(x, y, s, &l);
            y += s.leading();
        }
        y
    }
    fn new_page(&mut self) {
        self.pages.push(vec![]);
        self.y = MARGIN + 10.0;
    }
}

struct Column {
    title: String,
    /// Left edge for the first two columns, right edge for number columns.
    x: f32,
    width: f32,
    number: bool,
}

/// Amount column, serial and item come first and last; the rest is shown only when used.
fn columns(b: &PrintBill, lang: Language) -> Vec<Column> {
    let taxed = b.doc_type == DocType::TaxInvoice;
    let mut wanted: Vec<(&str, f32)> = vec![];
    if b.lines.iter().any(|l| !l.hsn.is_empty()) {
        wanted.push(("hsn", 50.0));
    }
    wanted.push(("quantity", 56.0));
    wanted.push(("rate", 58.0));
    if b.lines.iter().any(|l| l.discount != 0) {
        wanted.push(("discount", 52.0));
    }
    if taxed {
        wanted.push(("tax-rate", 40.0));
        wanted.push(("taxable", 64.0));
    }
    wanted.push(("amount", 66.0));
    let mut out = vec![];
    let mut edge = RIGHT - 4.0;
    for (key, w) in wanted.into_iter().rev() {
        out.push(Column {
            title: lang.text(key),
            x: edge,
            width: w - 6.0,
            number: true,
        });
        edge -= w;
    }
    let item_x = MARGIN + 24.0;
    out.push(Column {
        title: lang.text("item"),
        x: item_x,
        width: edge - item_x - 4.0,
        number: false,
    });
    out.push(Column {
        title: lang.text("serial"),
        x: MARGIN + 4.0,
        width: 20.0,
        number: false,
    });
    out.reverse();
    out
}

fn unit_price(e4: i64) -> String {
    let paise = money(e4 / 100);
    match e4 % 100 {
        0 => paise,
        rest => format!("{paise}{rest:02}")
            .trim_end_matches('0')
            .to_string(),
    }
}

fn cells(b: &PrintBill, l: &PrintLine, lang: Language) -> Vec<String> {
    let mut qty = format!("{} {}", quantity(l.qty), l.unit);
    if l.free_qty.0 > 0 {
        qty += &format!(" + {} {}", quantity(l.free_qty), lang.text("free"));
    }
    let mut out = vec![];
    if b.lines.iter().any(|l| !l.hsn.is_empty()) {
        out.push(l.hsn.clone());
    }
    out.push(qty);
    out.push(unit_price(l.unit_price));
    if b.lines.iter().any(|l| l.discount != 0) {
        out.push(if l.discount == 0 {
            String::new()
        } else {
            money(l.discount)
        });
    }
    if b.doc_type == DocType::TaxInvoice {
        out.push(percent(l.rate_bp));
        out.push(money(l.taxable));
    }
    out.push(money(l.total));
    out
}

fn both_names(name: &str, alt: &str, lang: Language) -> (String, String) {
    match lang {
        _ if alt.is_empty() || alt == name => (name.into(), String::new()),
        Language::English => (name.into(), String::new()),
        Language::Hindi => (alt.into(), String::new()),
        Language::Both => (name.into(), alt.into()),
    }
}

fn state_name(code: &str, lang: Language) -> String {
    state(code).map_or(String::new(), |s| {
        let name = match lang {
            Language::Hindi => &s.2,
            _ => &s.1,
        };
        format!("{} ({name})", s.0)
    })
}

fn header(c: &mut Canvas, b: &PrintBill, lang: Language) {
    let half = (RIGHT - MARGIN) * 0.58;
    let title = Style {
        size: 17.0,
        bold: true,
        color: BRAND,
    };
    let (name, alt) = both_names(&b.seller.name, &b.seller.name_alt, lang);
    let mut y = c.block(MARGIN, MARGIN + 14.0, half, title, &name);
    if !alt.is_empty() {
        y = c.block(
            MARGIN,
            y - 4.0,
            half,
            Style {
                size: 12.0,
                ..title
            },
            &alt,
        );
    }
    y = c.block(MARGIN, y - 4.0, half, BODY, &b.seller.address);
    for (key, value) in [("phone", &b.seller.phone), ("gstin", &b.seller.gstin)] {
        if !value.is_empty() {
            y = c.block(
                MARGIN,
                y,
                half,
                BODY,
                &format!("{}: {value}", lang.text(key)),
            );
        }
    }
    let kind = match b.doc_type {
        DocType::TaxInvoice => "tax-invoice",
        DocType::BillOfSupply => "bill-of-supply",
    };
    let mut ry = MARGIN + 14.0;
    c.right(
        RIGHT,
        ry,
        Style {
            size: 14.0,
            bold: true,
            color: INK,
        },
        &lang.text(kind),
    );
    ry += 15.0;
    c.right(RIGHT, ry, SMALL, &lang.text("original"));
    if b.cancelled {
        ry += 19.0;
        c.right(
            RIGHT,
            ry,
            Style {
                size: 14.0,
                bold: true,
                color: RED,
            },
            &lang.text("cancelled"),
        );
    }
    ry += 19.0;
    for (key, value) in [("bill-no", b.number.clone()), ("date", b.date.indian())] {
        c.right(RIGHT, ry, STRONG, &format!("{}: {value}", lang.text(key)));
        ry += STRONG.leading();
    }
    c.y = y.max(ry) + 2.0;
    if b.composition {
        c.y = c.block(
            MARGIN,
            c.y + 4.0,
            RIGHT - MARGIN,
            SMALL,
            &lang.text("composition-note"),
        );
    }
    c.push(Op::Rule {
        y: c.y - 4.0,
        x0: MARGIN,
        x1: RIGHT,
    });
    c.y += 12.0;

    let top = c.y;
    c.left(MARGIN, top, SMALL, &lang.text("bill-to"));
    let (name, alt) = both_names(&b.buyer.name, &b.buyer.name_alt, lang);
    let name = if name.is_empty() {
        lang.text("walk-in")
    } else {
        name
    };
    let mut y = c.block(
        MARGIN,
        top + 13.0,
        half,
        Style {
            size: 11.0,
            ..STRONG
        },
        &name,
    );
    y = c.block(MARGIN, y, half, BODY, &alt);
    y = c.block(MARGIN, y, half, BODY, &b.buyer.address);
    for (key, value) in [("phone", &b.buyer.phone), ("gstin", &b.buyer.gstin)] {
        if !value.is_empty() {
            y = c.block(
                MARGIN,
                y,
                half,
                BODY,
                &format!("{}: {value}", lang.text(key)),
            );
        }
    }
    if !b.place_of_supply.is_empty() {
        c.right(RIGHT, top, SMALL, &lang.text("place-of-supply"));
        c.right(
            RIGHT,
            top + 13.0,
            BODY,
            &state_name(&b.place_of_supply, lang),
        );
    }
    c.y = y.max(top + 28.0) + 4.0;
}

fn table_head(c: &mut Canvas, cols: &[Column], right: f32) {
    let style = Style {
        size: 8.0,
        bold: true,
        color: INK,
    };
    let titles: Vec<Vec<String>> = cols
        .iter()
        .map(|k| wrap(&k.title, style.size, true, k.width))
        .collect();
    let rows = titles.iter().map(Vec::len).max().unwrap_or(1) as f32;
    let height = rows * style.leading() + 6.0;
    c.push(Op::Shade {
        y: c.y - 2.0,
        height,
        right,
    });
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

fn items(c: &mut Canvas, b: &PrintBill, lang: Language) {
    let cols = columns(b, lang);
    table_head(c, &cols, RIGHT);
    for (i, l) in b.lines.iter().enumerate() {
        let (name, alt) = both_names(&l.name, &l.name_alt, lang);
        let names = wrap(&name, BODY.size, false, cols[1].width);
        let alts = wrap(&alt, SMALL.size, false, cols[1].width);
        let numbers: Vec<Vec<String>> = cells(b, l, lang)
            .iter()
            .zip(&cols[2..])
            .map(|(t, k)| wrap(t, BODY.size, false, k.width))
            .collect();
        let text_rows = names.len() as f32 * BODY.leading() + alts.len() as f32 * SMALL.leading();
        let number_rows = numbers.iter().map(Vec::len).max().unwrap_or(1) as f32 * BODY.leading();
        let height = text_rows.max(number_rows) + 5.0;
        if c.y + height > BOTTOM {
            c.new_page();
            table_head(c, &cols, RIGHT);
        }
        let y = c.y;
        c.left(cols[0].x, y, BODY, &(i + 1).to_string());
        let mut ty = y;
        for n in &names {
            c.left(cols[1].x, ty, BODY, n);
            ty += BODY.leading();
        }
        for n in &alts {
            c.left(cols[1].x, ty, SMALL, n);
            ty += SMALL.leading();
        }
        for (k, lines) in cols[2..].iter().zip(&numbers) {
            for (j, n) in lines.iter().enumerate() {
                c.right(k.x, y + j as f32 * BODY.leading(), BODY, n);
            }
        }
        c.y += height;
        c.push(Op::Rule {
            y: c.y - 11.0,
            x0: MARGIN,
            x1: RIGHT,
        });
        c.y += 2.0;
    }
}

fn totals(c: &mut Canvas, b: &PrintBill, lang: Language) {
    let taxed = b.doc_type == DocType::TaxInvoice;
    let tax_height = if taxed {
        60.0 + b.tax_rows.len() as f32 * 13.0
    } else {
        0.0
    };
    if c.y + 175.0 + tax_height > BOTTOM {
        c.new_page();
    }
    c.y += 4.0;
    let label_x = RIGHT - 210.0;
    let mut rows = vec![];
    if b.discount_total != 0 {
        rows.push(("total-discount", b.discount_total));
    }
    if taxed {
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
    let words_top = c.y;
    for (key, amount) in rows {
        c.left(label_x, c.y, BODY, &lang.text(key));
        c.right(RIGHT - 4.0, c.y, BODY, &money(amount));
        c.y += 14.0;
    }
    c.push(Op::Rule {
        y: c.y - 8.0,
        x0: label_x,
        x1: RIGHT,
    });
    c.y += 7.0;
    let big = Style {
        size: 13.0,
        bold: true,
        color: BRAND,
    };
    c.left(label_x, c.y, big, &lang.text("total"));
    c.right(RIGHT - 4.0, c.y, big, &format!("₹ {}", money(b.payable)));

    let room = label_x - MARGIN - 20.0;
    c.left(MARGIN, words_top, SMALL, &lang.text("in-words"));
    let mut y = words_top + 13.0;
    if lang != Language::English {
        y = c.block(MARGIN, y, room, BODY, &words::hindi(b.payable));
    }
    if lang != Language::Hindi {
        y = c.block(MARGIN, y, room, BODY, &words::english(b.payable));
    }
    c.y = c.y.max(y) + 22.0;

    if taxed {
        tax_table(c, b, lang);
    }
    let sign = c.y + 12.0;
    let (name, _) = both_names(&b.seller.name, &b.seller.name_alt, lang);
    let line = format!("{} {name}", lang.text("for-business"));
    let line = wrap(&line, STRONG.size, true, 260.0)
        .into_iter()
        .next()
        .unwrap_or_default();
    c.right(RIGHT, sign, STRONG, &line);
    c.right(RIGHT, sign + 48.0, SMALL, &lang.text("signature"));
}

fn tax_table(c: &mut Canvas, b: &PrintBill, lang: Language) {
    let edges = [MARGIN + 175.0, MARGIN + 265.0, MARGIN + 350.0];
    c.left(MARGIN, c.y, SMALL, &lang.text("tax-summary"));
    c.y += 8.0;
    let column = |key: &str, x: f32, width: f32, number: bool| Column {
        title: lang.text(key),
        x,
        width,
        number,
    };
    let mut cols = vec![
        column("hsn", MARGIN + 4.0, 52.0, false),
        column("tax-rate", MARGIN + 100.0, 42.0, true),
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
        if c.y > BOTTOM - 70.0 {
            c.new_page();
        }
        c.left(MARGIN + 4.0, c.y, BODY, &t.hsn);
        c.right(MARGIN + 100.0, c.y, BODY, &percent(t.rate_bp));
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
}

pub fn bill_pdf(b: &PrintBill, lang: Language) -> Result<Vec<u8>, RenderError> {
    let mut c = Canvas {
        pages: vec![vec![]],
        y: 0.0,
    };
    header(&mut c, b, lang);
    items(&mut c, b, lang);
    totals(&mut c, b, lang);

    let count = c.pages.len();
    let mut doc = Document::new();
    doc.set_metadata(Metadata::new().title(b.number.clone()));
    for (i, ops) in c.pages.iter().enumerate() {
        let size = PageSettings::from_wh(PAGE.0, PAGE.1).expect("A4 is a valid size");
        let mut page = doc.start_page_with(size);
        let mut s = page.surface();
        let footer = format!("{}  ·  {} {}/{count}", b.number, lang.text("page"), i + 1);
        let foot = Op::Text {
            x: MARGIN,
            y: PAGE.1 - MARGIN + 6.0,
            size: 8.0,
            bold: false,
            color: MUTED,
            text: drawable(&footer),
        };
        for op in ops.iter().chain([&foot]) {
            match op {
                Op::Text {
                    x,
                    y,
                    size,
                    bold,
                    color,
                    text,
                } => {
                    s.set_fill(Some(Fill {
                        paint: paint(*color),
                        ..Default::default()
                    }));
                    s.set_stroke(None);
                    let mut x = *x;
                    for run in runs(text) {
                        let font = typeface(*bold).font.clone();
                        let at = Point::from_xy(x, *y);
                        s.draw_text(at, font, *size, run, false, TextDirection::LeftToRight);
                        x += width(run, *size, *bold);
                    }
                }
                Op::Rule { y, x0, x1 } => {
                    let mut p = PathBuilder::new();
                    p.move_to(*x0, *y);
                    p.line_to(*x1, *y);
                    s.set_fill(None);
                    s.set_stroke(Some(Stroke {
                        paint: paint(LINE),
                        width: 0.6,
                        ..Default::default()
                    }));
                    if let Some(p) = p.finish() {
                        s.draw_path(&p);
                    }
                }
                Op::Shade { y, height, right } => {
                    let mut p = PathBuilder::new();
                    p.push_rect(
                        Rect::from_xywh(MARGIN, *y, *right - MARGIN, *height).expect("valid"),
                    );
                    s.set_stroke(None);
                    s.set_fill(Some(Fill {
                        paint: paint(SHADE),
                        ..Default::default()
                    }));
                    if let Some(p) = p.finish() {
                        s.draw_path(&p);
                    }
                }
            }
        }
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| RenderError(format!("{e:?}")))
}

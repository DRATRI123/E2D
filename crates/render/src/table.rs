//! A report as PDF, on wide paper when it has many columns.
use crate::RenderError;
use crate::canvas::{A4, A4_WIDE, BODY, Canvas, INK, LINE, SMALL, STRONG, Style, finish};
use crate::labels::Language;
use crate::page::{Column, table_head};
use crate::text::{drawable, width, wrap};
use bos_documents::Contact;
use bos_reports::{Cell, Report};

/// `made` is the time of printing as text.
pub fn report_pdf(
    r: &Report,
    seller: &Contact,
    made: &str,
    lang: Language,
) -> Result<Vec<u8>, RenderError> {
    let words = |k: &str| lang.text(k);
    let mut c = Canvas::new(if r.columns.len() > 7 { A4_WIDE } else { A4 });
    let (left, right) = (c.left_edge(), c.right_edge());
    c.y += 14.0;
    c.y = c.block(
        left,
        c.y,
        right - left,
        Style::new(15.0, true, INK),
        &seller.name,
    );
    if !seller.gstin.is_empty() {
        c.y = c.block(
            left,
            c.y - 4.0,
            right - left,
            BODY,
            &format!("{}: {}", words("gstin"), seller.gstin),
        );
    }
    let mut title = words(r.key);
    if let Some((from, to)) = r.period {
        title += &format!("  ·  {} – {}", from.indian(), to.indian());
    }
    c.y = c.block(
        left,
        c.y + 4.0,
        right - left,
        Style::new(12.0, true, INK),
        &title,
    );
    for h in &r.heading {
        c.y = c.block(left, c.y, right - left, BODY, h);
    }
    c.y = c.block(
        left,
        c.y,
        right - left,
        SMALL,
        &format!("{}  ·  {made}", words("this-phone-only")),
    );
    c.y += 6.0;

    // Number columns are as wide as their widest number. Text columns share the rest.
    let shown = |cell: &Cell| cell.show(&words);
    let mut widths: Vec<f32> = vec![];
    for (i, k) in r.columns.iter().enumerate() {
        let title = words(k.key)
            .split_whitespace()
            .map(|w| width(&drawable(w), 8.0, true))
            .fold(0.0, f32::max);
        let all = r
            .rows
            .iter()
            .map(|row| &row.cells[i])
            .chain(r.totals.get(i));
        let widest = all
            .map(|x| width(&drawable(&shown(x)), BODY.size, true))
            .fold(title, f32::max);
        widths.push(
            if k.is_number() {
                widest
            } else {
                widest.min(200.0)
            } + 8.0,
        );
    }
    let room = right - left - 8.0;
    // Dates and numbers of documents are never broken; only long texts give way.
    let long = |k: &bos_reports::Column, w: f32| !k.is_number() && w > 95.0;
    let sum = |wanted: bool| -> f32 {
        let all = r.columns.iter().zip(&widths);
        all.filter(|(k, w)| long(k, **w) == wanted)
            .map(|(_, w)| w)
            .sum()
    };
    let k = ((room - sum(false)) / sum(true).max(1.0)).clamp(0.2, 3.0);
    let mut x = left + 4.0;
    let cols: Vec<Column> = r
        .columns
        .iter()
        .zip(&widths)
        .map(|(column, w)| {
            let number = column.is_number();
            let w = if long(column, *w) { w * k } else { *w };
            let edge = if number { x + w - 4.0 } else { x };
            x += w;
            Column {
                title: words(column.key),
                x: edge,
                width: w - 6.0,
                number,
            }
        })
        .collect();
    let right = x.max(right);

    table_head(&mut c, &cols, right);
    let line = |c: &mut Canvas, cells: &[Cell], style: Style| {
        let texts: Vec<Vec<String>> = cells
            .iter()
            .zip(&cols)
            .map(|(v, k)| wrap(&shown(v), style.size, style.bold, k.width))
            .collect();
        let height = texts.iter().map(Vec::len).max().unwrap_or(1).max(1) as f32 * style.leading();
        if c.need(height) {
            table_head(c, &cols, right);
        }
        for (k, lines) in cols.iter().zip(&texts) {
            for (i, l) in lines.iter().enumerate() {
                let y = c.y + i as f32 * style.leading();
                if k.number {
                    c.right(k.x, y, style, l)
                } else {
                    c.left(k.x, y, style, l)
                }
            }
        }
        c.y += height;
        c.rule(left, right, c.y - 9.5, LINE);
        c.y += 2.0;
    };
    for row in &r.rows {
        line(&mut c, &row.cells, BODY);
    }
    if r.rows.is_empty() {
        c.left(left, c.y, BODY, &words("no-entries"));
    }
    if !r.totals.is_empty() {
        line(&mut c, &r.totals, STRONG);
    }
    let footer = |page: usize, count: usize| {
        format!("{}  ·  {} {page}/{count}", words(r.key), words("page"))
    };
    finish(&[c], &words(r.key), &footer)
}

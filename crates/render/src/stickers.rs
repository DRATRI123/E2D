//! Labels with name, price and barcode, on sheets of A4 or on a roll.
use crate::barcode::code128;
use crate::canvas::{BLACK, Canvas, Sheet, Style, finish};
use crate::text::{drawable, width, wrap};
use crate::{Language, RenderError};
use bos_documents::PriceLabel;
use bos_domain::format::money;

const MM: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelPaper {
    /// 65 labels of 38.1 x 21.2 mm.
    Sheet65,
    /// 40 labels of 48.5 x 25.4 mm.
    Sheet40,
    /// 24 labels of 63.5 x 33.9 mm.
    Sheet24,
    /// One label of 50 x 25 mm for a label printer.
    Roll50,
    /// One label of 38 x 25 mm for a label printer.
    Roll38,
}

/// Millimetres.
struct Grid {
    page: (f32, f32),
    label: (f32, f32),
    columns: usize,
    rows: usize,
    left: f32,
    top: f32,
    gap: f32,
}

fn grid(p: LabelPaper) -> Grid {
    let sheet = |label, columns, rows, left, top, gap| Grid {
        page: (210.0, 297.0),
        label,
        columns,
        rows,
        left,
        top,
        gap,
    };
    let roll = |w, h| Grid {
        page: (w, h),
        ..sheet((w, h), 1, 1, 0.0, 0.0, 0.0)
    };
    match p {
        LabelPaper::Sheet65 => sheet((38.1, 21.2), 5, 13, 4.75, 10.7, 2.5),
        LabelPaper::Sheet40 => sheet((48.5, 25.4), 4, 10, 8.0, 21.5, 0.0),
        LabelPaper::Sheet24 => sheet((63.5, 33.9), 3, 8, 7.25, 12.9, 2.5),
        LabelPaper::Roll50 => roll(50.0, 25.0),
        LabelPaper::Roll38 => roll(38.0, 25.0),
    }
}

/// `skip` leaves out the places of a sheet that are used already.
pub fn stickers_pdf(
    labels: &[PriceLabel],
    lang: Language,
    paper: LabelPaper,
    skip: usize,
) -> Result<Vec<u8>, RenderError> {
    let g = grid(paper);
    let mut c = Canvas::new(Sheet {
        width: g.page.0 * MM,
        height: Some(g.page.1 * MM),
        margin: 0.0,
        scale: 1.0,
    });
    let on_page = g.columns * g.rows;
    let skip = skip % on_page;
    for (n, l) in labels.iter().enumerate() {
        let at = (n + skip) % on_page;
        if n > 0 && at == 0 {
            c.new_page();
        }
        let x = g.left + (at % g.columns) as f32 * (g.label.0 + g.gap);
        let y = g.top + (at / g.columns) as f32 * g.label.1;
        one(
            &mut c,
            l,
            lang,
            (x * MM, y * MM),
            (g.label.0 * MM, g.label.1 * MM),
        );
    }
    finish(&[c], "labels", &|_, _| String::new())
}

fn one(c: &mut Canvas, l: &PriceLabel, lang: Language, at: (f32, f32), size: (f32, f32)) {
    // Sizes follow the height of the label; 21 mm is the smallest.
    let k = (size.1 / (21.2 * MM)).clamp(1.0, 1.4);
    let (edge, inner) = (5.0, size.0 - 10.0);
    let mut middle = |y: f32, s: Style, t: &str| {
        let w = width(&drawable(t), s.size, s.bold);
        c.left(at.0 + edge + (inner - w).max(0.0) / 2.0, y, s, t);
    };
    let name = if matches!(lang, Language::Local(_)) && !l.name_alt.is_empty() {
        &l.name_alt
    } else {
        &l.name
    };
    let small = Style::new(5.5 * k, false, BLACK);
    let bold = Style::new(7.0 * k, true, BLACK);
    let first = |s: Style, t: &str| {
        wrap(t, s.size, s.bold, inner)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    let mut y = at.1 + 8.0 * k;
    middle(y, small, &first(small, &l.shop));
    y += 8.5 * k;
    middle(y, bold, &first(bold, name));
    let price: Vec<String> = [("mrp", l.mrp), ("price", l.price)]
        .into_iter()
        .filter_map(|(key, v)| v.map(|v| format!("{} ₹{}", lang.text(key), money(v))))
        .collect();
    let price = price.join("  ");
    // The price must be whole, so it gets smaller when it is long.
    let mut style = bold;
    while width(&drawable(&price), style.size, true) > inner && style.size > 4.0 {
        style.size -= 0.25;
    }
    let bottom = at.1 + size.1 - 4.0;
    middle(bottom, style, &price);
    middle(bottom - 8.0 * k, small, &l.code);
    let (from, to) = (y + 3.0 * k, bottom - 14.0 * k);
    if let Some((bars, units)) = code128(&l.code) {
        // Ten thin bars of white on both sides.
        let unit = ((size.0 - 2.0) / (units + 20) as f32).min(1.0);
        let left = at.0 + (size.0 - units as f32 * unit) / 2.0;
        let bars = bars
            .iter()
            .map(|(x, w)| (left + *x as f32 * unit, *w as f32 * unit))
            .collect();
        c.bars(from, to - from, bars);
    }
}

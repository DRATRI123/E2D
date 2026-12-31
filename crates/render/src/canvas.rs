//! Positioned drawing steps, page by page, so the page count is known before drawing.
use crate::RenderError;
use crate::text::{drawable, runs, typeface, width, wrap};
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Paint, Stroke};
use krilla::text::TextDirection;
use qrcodegen::{QrCode, QrCodeEcc};

pub type Rgb = (u8, u8, u8);

pub const INK: Rgb = (20, 32, 27);
pub const MUTED: Rgb = (91, 102, 96);
pub const LINE: Rgb = (200, 206, 202);
pub const SHADE: Rgb = (238, 243, 240);
pub const RED: Rgb = (179, 38, 30);
pub const BLACK: Rgb = (0, 0, 0);

#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub color: Rgb,
}

impl Style {
    pub const fn new(size: f32, bold: bool, color: Rgb) -> Self {
        Self { size, bold, color }
    }
    /// Hindi letters need more height than Latin ones.
    pub fn leading(self) -> f32 {
        self.size * 1.45
    }
}

pub const BODY: Style = Style::new(9.0, false, INK);
pub const STRONG: Style = Style::new(9.0, true, INK);
pub const SMALL: Style = Style::new(8.0, false, MUTED);

/// Paper size in points. The layout works on a page that is larger by 1/scale.
#[derive(Clone, Copy)]
pub struct Sheet {
    pub width: f32,
    /// None: one page as long as its content, for receipt printers.
    pub height: Option<f32>,
    pub margin: f32,
    pub scale: f32,
}

pub const A4: Sheet = Sheet {
    width: 595.28,
    height: Some(841.89),
    margin: 36.0,
    scale: 1.0,
};
pub const A4_WIDE: Sheet = Sheet {
    width: 841.89,
    height: Some(595.28),
    margin: 36.0,
    scale: 1.0,
};
pub const A5: Sheet = Sheet {
    width: 419.53,
    height: Some(595.28),
    margin: 28.0,
    scale: 0.82,
};
/// The printing width of 80 mm paper is 72 mm, and 48 mm on 58 mm paper.
pub const MM80: Sheet = Sheet {
    width: 204.1,
    height: None,
    margin: 3.0,
    scale: 1.0,
};
pub const MM58: Sheet = Sheet {
    width: 136.1,
    height: None,
    margin: 2.0,
    scale: 0.86,
};

enum Op {
    Text {
        x: f32,
        y: f32,
        style: Style,
        text: String,
    },
    Line {
        x0: f32,
        x1: f32,
        y: f32,
        color: Rgb,
    },
    Shade {
        x0: f32,
        x1: f32,
        y: f32,
        height: f32,
    },
    Picture {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        image: Image,
    },
    /// Dark squares of a QR code with their side length.
    Qr {
        x: f32,
        y: f32,
        side: f32,
        code: QrCode,
    },
    /// Black bars as start and width.
    Bars {
        y: f32,
        height: f32,
        bars: Vec<(f32, f32)>,
    },
}

pub struct Canvas {
    pages: Vec<Vec<Op>>,
    pub sheet: Sheet,
    pub y: f32,
}

impl Canvas {
    pub fn new(sheet: Sheet) -> Self {
        Self {
            pages: vec![vec![]],
            sheet,
            y: sheet.margin,
        }
    }
    pub fn left_edge(&self) -> f32 {
        self.sheet.margin
    }
    pub fn right_edge(&self) -> f32 {
        self.sheet.width / self.sheet.scale - self.sheet.margin
    }
    pub fn bottom(&self) -> f32 {
        self.sheet.height.map_or(f32::MAX, |h| {
            h / self.sheet.scale - self.sheet.margin - 16.0
        })
    }

    fn push(&mut self, op: Op) {
        self.pages.last_mut().expect("a page is open").push(op);
    }
    pub fn left(&mut self, x: f32, y: f32, style: Style, t: &str) {
        self.push(Op::Text {
            x,
            y,
            style,
            text: drawable(t),
        });
    }
    pub fn right(&mut self, x: f32, y: f32, s: Style, t: &str) {
        let w = width(&drawable(t), s.size, s.bold);
        self.left(x - w, y, s, t);
    }
    /// Writes wrapped text and returns the y below it.
    pub fn block(&mut self, x: f32, mut y: f32, max: f32, s: Style, t: &str) -> f32 {
        for l in wrap(t, s.size, s.bold, max) {
            self.left(x, y, s, &l);
            y += s.leading();
        }
        y
    }
    pub fn block_right(&mut self, x: f32, mut y: f32, max: f32, s: Style, t: &str) -> f32 {
        for l in wrap(t, s.size, s.bold, max) {
            self.right(x, y, s, &l);
            y += s.leading();
        }
        y
    }
    pub fn rule(&mut self, x0: f32, x1: f32, y: f32, color: Rgb) {
        self.push(Op::Line { x0, x1, y, color });
    }
    pub fn shade(&mut self, x0: f32, x1: f32, y: f32, height: f32) {
        self.push(Op::Shade { x0, x1, y, height });
    }
    /// Draws a PNG or JPEG inside the box and returns its size. A picture that cannot be read
    /// is left out: a bill without a logo is better than no bill.
    pub fn picture(
        &mut self,
        x: f32,
        y: f32,
        max: (f32, f32),
        data: &[u8],
        at_right: bool,
    ) -> (f32, f32) {
        let bytes: krilla::Data = data.to_vec().into();
        let image = match data {
            [0x89, ..] => Image::from_png(bytes, true),
            _ => Image::from_jpeg(bytes, true),
        };
        let Ok(image) = image else { return (0.0, 0.0) };
        let (w, h) = (image.size().0 as f32, image.size().1 as f32);
        if w < 1.0 || h < 1.0 {
            return (0.0, 0.0);
        }
        let k = (max.0 / w).min(max.1 / h);
        let (width, height) = (w * k, h * k);
        let x = if at_right { x - width } else { x };
        self.push(Op::Picture {
            x,
            y,
            width,
            height,
            image,
        });
        (width, height)
    }
    /// Draws a QR code; `side` includes the white border that scanners need.
    pub fn qr(&mut self, x: f32, y: f32, side: f32, text: &str) {
        if let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) {
            self.push(Op::Qr { x, y, side, code });
        }
    }
    pub fn bars(&mut self, y: f32, height: f32, bars: Vec<(f32, f32)>) {
        self.push(Op::Bars { y, height, bars });
    }
    pub fn new_page(&mut self) {
        self.pages.push(vec![]);
        self.y = self.sheet.margin + 10.0;
    }
    /// Starts a new page when `height` does not fit any more.
    pub fn need(&mut self, height: f32) -> bool {
        let full = self.y + height > self.bottom();
        if full {
            self.new_page();
        }
        full
    }
}

/// Draws all canvases into one file. `footer` gets the page number and the page count.
pub fn finish(
    canvases: &[Canvas],
    title: &str,
    footer: &dyn Fn(usize, usize) -> String,
) -> Result<Vec<u8>, RenderError> {
    let mut doc = Document::new();
    doc.set_metadata(Metadata::new().title(title.to_string()));
    for c in canvases {
        let sheet = c.sheet;
        for (i, ops) in c.pages.iter().enumerate() {
            // A receipt ends below its last line. PDF pages are at most 200 inches long.
            let height = sheet
                .height
                .unwrap_or(((c.y + 8.0) * sheet.scale).clamp(60.0, 14_400.0));
            let size = PageSettings::from_wh(sheet.width, height)
                .ok_or_else(|| RenderError("page".into()))?;
            let mut page = doc.start_page_with(size);
            let mut s = page.surface();
            s.push_transform(&Transform::from_scale(sheet.scale, sheet.scale));
            for op in ops {
                draw(&mut s, op);
            }
            if sheet.height.is_some() {
                let text = drawable(&footer(i + 1, c.pages.len()));
                draw(
                    &mut s,
                    &Op::Text {
                        x: sheet.margin,
                        y: c.bottom() + 22.0,
                        style: SMALL,
                        text,
                    },
                );
            }
            s.pop();
            s.finish();
            page.finish();
        }
    }
    doc.finish().map_err(|e| RenderError(format!("{e:?}")))
}

fn paint((r, g, b): Rgb) -> Paint {
    rgb::Color::new(r, g, b).into()
}

fn fill(color: Rgb) -> Option<Fill> {
    // Squares of a QR code never overlap, so the rule only matters for speed.
    Some(Fill {
        paint: paint(color),
        rule: FillRule::NonZero,
        ..Default::default()
    })
}

fn draw(s: &mut krilla::surface::Surface, op: &Op) {
    let mut path = PathBuilder::new();
    match op {
        Op::Text { x, y, style, text } => {
            s.set_fill(fill(style.color));
            s.set_stroke(None);
            let mut x = *x;
            for run in runs(text) {
                let font = typeface(run, style.bold).font.clone();
                let at = Point::from_xy(x, *y);
                s.draw_text(at, font, style.size, run, false, TextDirection::LeftToRight);
                x += width(run, style.size, style.bold);
            }
        }
        Op::Line { x0, x1, y, color } => {
            path.move_to(*x0, *y);
            path.line_to(*x1, *y);
            s.set_fill(None);
            s.set_stroke(Some(Stroke {
                paint: paint(*color),
                width: 0.6,
                ..Default::default()
            }));
            if let Some(p) = path.finish() {
                s.draw_path(&p);
            }
        }
        Op::Shade { x0, x1, y, height } => {
            s.set_stroke(None);
            s.set_fill(fill(SHADE));
            if let Some(r) = Rect::from_xywh(*x0, *y, *x1 - *x0, *height) {
                path.push_rect(r);
            }
            if let Some(p) = path.finish() {
                s.draw_path(&p);
            }
        }
        Op::Picture {
            x,
            y,
            width,
            height,
            image,
        } => {
            if let Some(size) = Size::from_wh(*width, *height) {
                s.push_transform(&Transform::from_translate(*x, *y));
                s.draw_image(image.clone(), size);
                s.pop();
            }
        }
        Op::Bars { y, height, bars } => {
            for (x, width) in bars {
                if let Some(r) = Rect::from_xywh(*x, *y, *width, *height) {
                    path.push_rect(r);
                }
            }
            s.set_stroke(None);
            s.set_fill(fill(BLACK));
            if let Some(p) = path.finish() {
                s.draw_path(&p);
            }
        }
        Op::Qr { x, y, side, code } => {
            // Four empty squares on each side.
            let unit = side / (code.size() + 8) as f32;
            for row in 0..code.size() {
                let mut from = 0;
                // Neighbours in a row become one bar, so no thin white lines appear between them.
                while from < code.size() {
                    let mut to = from;
                    while to < code.size() && code.get_module(to, row) {
                        to += 1;
                    }
                    if to > from {
                        let at = |n: i32| (n + 4) as f32 * unit;
                        if let Some(r) = Rect::from_xywh(
                            x + at(from),
                            y + at(row),
                            (to - from) as f32 * unit,
                            unit,
                        ) {
                            path.push_rect(r);
                        }
                    }
                    from = to + 1;
                }
            }
            s.set_stroke(None);
            s.set_fill(fill(BLACK));
            if let Some(p) = path.finish() {
                s.draw_path(&p);
            }
        }
    }
}

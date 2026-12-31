//! Font, text width and line breaking. Widths come from the same shaping engine that
//! draws the text, so Hindi conjuncts are measured correctly.
use krilla::text::Font;
use rustybuzz::{Face, UnicodeBuffer};
use std::sync::OnceLock;

/// Regular and bold. The first font holds Devanagari and the Latin letters.
macro_rules! font {
    ($name:literal) => {
        [
            include_bytes!(concat!("../fonts/NotoSans", $name, "-Regular.ttf")) as &[u8],
            include_bytes!(concat!("../fonts/NotoSans", $name, "-Bold.ttf")) as &[u8],
        ]
    };
}
const FONTS: [[&[u8]; 2]; 8] = [
    font!("Devanagari"),
    font!("Bengali"),
    font!("Gurmukhi"),
    font!("Gujarati"),
    font!("Tamil"),
    font!("Telugu"),
    font!("Kannada"),
    font!("Malayalam"),
];

pub struct Typeface {
    pub font: Font,
    face: Face<'static>,
}

/// Fonts are opened when they are first needed.
static FACES: [[OnceLock<Typeface>; 2]; 8] = [const { [const { OnceLock::new() }; 2] }; 8];

/// Position in `FONTS` and whether it is an Indian letter. None: a sign without a script.
fn script(c: char) -> Option<(usize, bool)> {
    match c {
        '\u{0900}'..='\u{097F}' => Some((0, true)),
        '\u{0980}'..='\u{09FF}' => Some((1, true)),
        '\u{0A00}'..='\u{0A7F}' => Some((2, true)),
        '\u{0A80}'..='\u{0AFF}' => Some((3, true)),
        '\u{0B80}'..='\u{0BFF}' => Some((4, true)),
        '\u{0C00}'..='\u{0C7F}' => Some((5, true)),
        '\u{0C80}'..='\u{0CFF}' => Some((6, true)),
        '\u{0D00}'..='\u{0D7F}' => Some((7, true)),
        c if c.is_alphabetic() => Some((0, false)),
        _ => None,
    }
}

fn face(font: usize, bold: bool) -> &'static Typeface {
    FACES[font][bold as usize].get_or_init(|| {
        let data = FONTS[font][bold as usize];
        Typeface {
            font: Font::new(data.to_vec().into(), 0).expect("bundled font"),
            face: Face::from_slice(data, 0).expect("bundled font"),
        }
    })
}

/// The font for one piece from `runs`.
pub fn typeface(run: &str, bold: bool) -> &'static Typeface {
    face(run.chars().find_map(script).map_or(0, |s| s.0), bold)
}

/// Splits text where the script changes. The shaper picks one script for a whole piece, so
/// Hindi after Latin letters would otherwise not be joined. Spaces and digits stay with the
/// letters before them, but only the first font has digits and signs.
pub fn runs(text: &str) -> impl Iterator<Item = &str> {
    let mut starts = vec![0];
    let mut current: Option<(usize, bool)> = None;
    for (i, c) in text.char_indices() {
        let joins = c.is_whitespace() || matches!(c, '\u{200C}' | '\u{200D}');
        let this = match (script(c), current) {
            (Some(s), _) => s,
            (None, Some((font, _))) if font > 0 && !joins => (0, false),
            (None, _) => continue,
        };
        if current.is_some_and(|d| d != this) {
            starts.push(i);
        }
        current = Some(this);
    }
    starts.push(text.len());
    (1..starts.len()).map(move |k| &text[starts[k - 1]..starts[k]])
}

fn run_width(run: &str, size: f32, bold: bool) -> f32 {
    let face = &typeface(run, bold).face;
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(run);
    let units: i32 = rustybuzz::shape(face, &[], buffer)
        .glyph_positions()
        .iter()
        .map(|p| p.x_advance)
        .sum();
    units as f32 * size / face.units_per_em() as f32
}

pub fn width(text: &str, size: f32, bold: bool) -> f32 {
    runs(text).map(|r| run_width(r, size, bold)).sum()
}

/// Characters the font cannot draw become "?", so a missing letter is visible, never silent.
pub fn drawable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{200C}' | '\u{200D}' => c,
            c if c.is_whitespace() => ' ',
            c if face(script(c).map_or(0, |s| s.0), false)
                .face
                .glyph_index(c)
                .is_some() =>
            {
                c
            }
            _ => '?',
        })
        .collect()
}

/// Vowel signs and marks stay with their letter, and a virama joins the next one.
fn can_break_between(before: char, after: char) -> bool {
    let mark = |c: char| matches!(c, '\u{0900}'..='\u{0903}' | '\u{093A}'..='\u{094F}' | '\u{0951}'..='\u{0957}' | '\u{0962}'..='\u{0963}' | '\u{200C}' | '\u{200D}');
    !mark(after) && !matches!(before, '\u{094D}' | '\u{200C}' | '\u{200D}')
}

/// Breaks text into lines no wider than `max`. A single long word is split between letters.
pub fn wrap(text: &str, size: f32, bold: bool, max: f32) -> Vec<String> {
    let mut lines = vec![];
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in drawable(paragraph).split_whitespace() {
            let joined = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&joined, size, bold) <= max {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut prev = ' ';
            for c in word.chars() {
                let full = width(&format!("{line}{c}"), size, bold) > max;
                if full && !line.is_empty() && can_break_between(prev, c) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
                prev = c;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaping_joins_hindi_letters() {
        // क + virama + ष forms one conjunct, narrower than its separate letters.
        let w = |t| width(t, 10.0, false);
        assert!(
            w("क्ष") < w("क") + w("ष"),
            "{} {} {}",
            w("क्ष"),
            w("क"),
            w("ष")
        );
        assert!(
            (w("A1 क्ष") - w("A1 ") - w("क्ष")).abs() < 0.01,
            "Hindi after Latin letters"
        );
        assert_eq!(
            runs("A1 · पृष्ठ 1 x").collect::<Vec<_>>(),
            ["A1 · ", "पृष्ठ 1 ", "x"]
        );
        assert!((w("0123456789") - 10.0 * w("8")).abs() < 0.01);
    }

    #[test]
    fn every_script_is_drawn_and_joined() {
        // One word with a joined letter or a sign on both sides, for each script.
        let words = [
            ("ক্ষমা", "ক", "ষ"),
            ("ਪੰਜਾਬੀ", "ਪ", "ਜ"),
            ("ક્ષમા", "ક", "ષ"),
            ("தமிழ்", "த", "ம"),
            ("క్షమ", "క", "ష"),
            ("ಕ್ಷಮೆ", "ಕ", "ಷ"),
            ("ക്ഷമ", "ക", "ഷ"),
        ];
        for (word, a, b) in words {
            let line = format!("{word} ₹12.50 Rs {word}, 5%");
            assert_eq!(drawable(&line), line);
            assert_eq!(
                runs(&line).collect::<Vec<_>>(),
                [&format!("{word} "), "₹12.50 Rs ", word, ", 5%"],
                "digits and signs come from the first font"
            );
            for bold in [false, true] {
                let whole = width(word, 10.0, bold);
                assert!(
                    whole > width(a, 10.0, bold).min(width(b, 10.0, bold)),
                    "{word}"
                );
            }
        }
        for (joined, a, b) in [("ક્ષ", "ક", "ષ"), ("ক্ষ", "ক", "ষ")] {
            let w = |t| width(t, 10.0, false);
            assert!(w(joined) < w(a) + w(b), "{joined}");
        }
    }

    #[test]
    fn wrapping_keeps_every_letter_and_fits() {
        for t in [
            "अश्वगंधा चूर्ण प्रीमियम गुणवत्ता",
            "Supercalifragilisticexpialidocious",
            "a b",
            "",
        ] {
            let lines = wrap(t, 10.0, false, 60.0);
            assert!(
                lines.iter().all(|l| width(l, 10.0, false) <= 60.0),
                "{lines:?}"
            );
            let strip = |s: &str| s.split_whitespace().collect::<String>();
            assert_eq!(strip(&lines.join("")), strip(t));
        }
        assert_eq!(drawable("ok 😀"), "ok ?");
    }
}

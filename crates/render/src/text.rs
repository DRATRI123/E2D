//! Font, text width and line breaking. Widths come from the same shaping engine that
//! draws the text, so Hindi conjuncts are measured correctly.
use krilla::text::Font;
use rustybuzz::{Face, UnicodeBuffer};
use std::sync::LazyLock;

const REGULAR: &[u8] = include_bytes!("../fonts/NotoSansDevanagari-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/NotoSansDevanagari-Bold.ttf");

pub struct Typeface {
    pub font: Font,
    face: Face<'static>,
}

fn load(data: &'static [u8]) -> Typeface {
    Typeface {
        font: Font::new(data.to_vec().into(), 0).expect("bundled font"),
        face: Face::from_slice(data, 0).expect("bundled font"),
    }
}

static FACES: LazyLock<[Typeface; 2]> = LazyLock::new(|| [load(REGULAR), load(BOLD)]);

pub fn typeface(bold: bool) -> &'static Typeface {
    &FACES[bold as usize]
}

/// Splits text where the script changes. The shaper picks one script for a whole piece, so
/// Hindi after Latin letters would otherwise not be joined. Spaces and digits stay with the
/// letters before them.
pub fn runs(text: &str) -> impl Iterator<Item = &str> {
    let mut starts = vec![0];
    let mut current = None;
    for (i, c) in text.char_indices() {
        let devanagari = matches!(c, '\u{0900}'..='\u{097F}');
        if !devanagari && !c.is_alphabetic() {
            continue;
        }
        if current.is_some_and(|d| d != devanagari) {
            starts.push(i);
        }
        current = Some(devanagari);
    }
    starts.push(text.len());
    (1..starts.len()).map(move |k| &text[starts[k - 1]..starts[k]])
}

fn run_width(run: &str, size: f32, bold: bool) -> f32 {
    let face = &typeface(bold).face;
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
    let face = &typeface(false).face;
    text.chars()
        .map(|c| match c {
            '\u{200C}' | '\u{200D}' => c,
            c if c.is_whitespace() => ' ',
            c if face.glyph_index(c).is_some() => c,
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

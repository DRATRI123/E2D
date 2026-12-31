//! Search across scripts: "haldi" finds "हल्दी".
//!
//! Text in any major Indian script is spelled in Latin letters, then both that and typed
//! Latin text are reduced to one rough sound key. The key ignores what people spell
//! differently: long vowels, "a", h after a consonant, w/v, doubled letters.

const CONSONANTS: [&str; 37] = [
    "k", "kh", "g", "gh", "n", "ch", "chh", "j", "jh", "n", "t", "th", "d", "dh", "n", "t", "th",
    "d", "dh", "n", "n", "p", "ph", "b", "bh", "m", "y", "r", "r", "l", "l", "l", "v", "sh", "sh",
    "s", "h",
];
const EXTRA: [&str; 8] = ["k", "kh", "g", "z", "d", "dh", "f", "y"];

/// The nine main Indic Unicode blocks share one layout, so one table serves them all.
fn indic_offset(c: char) -> Option<usize> {
    let c = c as u32;
    (0x0900..0x0D80)
        .contains(&c)
        .then(|| ((c - 0x0900) % 0x80) as usize)
}

fn to_latin(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let Some(o) = indic_offset(c) else {
            out.extend(c.to_lowercase());
            continue;
        };
        let latin = match o {
            0x01 | 0x02 => "n",
            0x05 | 0x06 | 0x3E => "a",
            0x07 | 0x08 | 0x3F | 0x40 => "i",
            0x09 | 0x0A | 0x41 | 0x42 => "u",
            0x0B | 0x43 => "ri",
            0x0D..=0x0F | 0x45..=0x47 => "e",
            0x10 | 0x48 => "ai",
            0x11..=0x13 | 0x49..=0x4B => "o",
            0x14 | 0x4C => "au",
            0x15..=0x39 => CONSONANTS[o - 0x15],
            0x3C => match out.pop() {
                Some('j') => "z",
                Some('h') if out.ends_with('p') => {
                    out.pop();
                    "f"
                }
                Some(p) => {
                    out.push(p);
                    ""
                }
                None => "",
            },
            0x58..=0x5F => EXTRA[o - 0x58],
            0x66..=0x6F => {
                out.push((b'0' + (o - 0x66) as u8) as char);
                ""
            }
            _ => "",
        };
        out.push_str(latin);
    }
    out
}

fn word_key(word: &str) -> String {
    let s = word
        .replace("ee", "i")
        .replace("oo", "u")
        .replace("ph", "f")
        .replace("ch", "C")
        .replace('x', "ks")
        .replace("mp", "np")
        .replace("mb", "nb");
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let c = match c {
            'a' => continue,
            'h' if !out.is_empty() && !out.ends_with(['e', 'i', 'o', 'u']) => continue,
            'c' | 'q' => 'k',
            'C' => 'c',
            'w' => 'v',
            'y' => 'i',
            'z' => 'j',
            c => c,
        };
        if !out.ends_with(c) || c.is_ascii_digit() {
            out.push(c);
        }
    }
    out
}

fn words(text: &str) -> impl Iterator<Item = String> {
    to_latin(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect::<Vec<_>>()
        .into_iter()
}

/// Sound key stored beside a name.
pub fn search_key(text: &str) -> String {
    words(text)
        .map(|w| word_key(&w))
        .filter(|k| !k.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// One search word: how it was typed, and its sound key when that is long enough to be useful.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    pub key: Option<String>,
}

pub fn query_terms(query: &str) -> Vec<Term> {
    query
        .split_whitespace()
        .map(|w| {
            let key = search_key(w).replace(' ', "");
            let useful = key.chars().count() >= 2 || (!w.is_ascii() && !key.is_empty());
            Term {
                text: w.to_lowercase(),
                key: useful.then_some(key),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_word_in_different_scripts_and_spellings() {
        for (a, b) in [
            ("haldi", "हल्दी"),
            ("Haldee", "हल्दी"),
            ("ashwagandha", "अश्वगंधा"),
            ("aswaganda", "अश्वगंधा"),
            ("triphala", "त्रिफला"),
            ("churna", "चूर्ण"),
            ("sarson", "सरसों"),
            ("neem", "नीम"),
            ("aloo", "आलू"),
            ("giloy", "गिलोय"),
            ("chai", "चाय"),
            ("haldi", "હળદી"),
            ("haldi", "হলদি"),
            ("zeera", "ज़ीरा"),
            ("jeera", "ज़ीरा"),
        ] {
            assert_eq!(search_key(a), search_key(b), "{a} / {b}");
        }
        assert_ne!(search_key("haldi"), search_key("jeera"));
    }

    #[test]
    fn terms() {
        assert_eq!(
            query_terms("h"),
            [Term {
                text: "h".into(),
                key: None
            }]
        );
        assert_eq!(query_terms("ह")[0].key.as_deref(), Some("h"));
        assert_eq!(query_terms("  Dabur हल्दी ").len(), 2);
        assert_eq!(search_key("Crocin 650"), "krokin 650");
    }
}

//! Words printed on bills, from `locales/render/*.ftl` (plain `key = value` Fluent lines).
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Hindi,
    /// Hindi with English beside it.
    Both,
}

type Words = BTreeMap<&'static str, &'static str>;

fn parse(text: &'static str) -> Words {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(" = "))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect()
}

static EN: LazyLock<Words> =
    LazyLock::new(|| parse(include_str!("../../../locales/render/en.ftl")));
static HI: LazyLock<Words> =
    LazyLock::new(|| parse(include_str!("../../../locales/render/hi.ftl")));

impl Language {
    pub fn parse(s: &str) -> Self {
        match s {
            "hi" => Self::Hindi,
            "both" => Self::Both,
            _ => Self::English,
        }
    }

    pub fn text(self, key: &str) -> String {
        let en = EN.get(key).copied().unwrap_or(key);
        let hi = HI.get(key).copied().unwrap_or(en);
        match self {
            Self::English => en.into(),
            Self::Hindi => hi.into(),
            Self::Both if en == hi => en.into(),
            Self::Both => format!("{hi} / {en}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_files_have_the_same_words() {
        assert!(EN.len() > 25);
        assert_eq!(EN.keys().collect::<Vec<_>>(), HI.keys().collect::<Vec<_>>());
        assert_eq!(Language::Both.text("total"), "कुल / Total");
    }
}

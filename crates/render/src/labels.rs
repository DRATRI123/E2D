//! Words printed on bills, from `locales/render/*.ftl` (plain `key = value` Fluent lines).
use crate::numbers;
use bos_domain::{Paise, words};
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Local(Tongue),
    /// With English beside it.
    Beside(Tongue),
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

macro_rules! tongues {
    ($($name:ident $code:literal),*) => {
        /// Indian languages of the bills, each with a file of its own.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Tongue {
            $($name),*
        }

        impl Tongue {
            pub const ALL: &'static [Tongue] = &[$(Tongue::$name),*];

            pub fn code(self) -> &'static str {
                match self {
                    $(Tongue::$name => $code),*
                }
            }

            fn words(self) -> &'static Words {
                match self {
                    $(Tongue::$name => {
                        static WORDS: LazyLock<Words> = LazyLock::new(|| {
                            parse(include_str!(concat!("../../../locales/render/", $code, ".ftl")))
                        });
                        &WORDS
                    }),*
                }
            }
        }
    };
}
tongues!(
    Hindi "hi",
    Marathi "mr",
    Gujarati "gu",
    Punjabi "pa",
    Bengali "bn",
    Tamil "ta",
    Telugu "te",
    Kannada "kn",
    Malayalam "ml"
);

impl Language {
    pub const HINDI: Self = Self::Local(Tongue::Hindi);
    pub const BOTH: Self = Self::Beside(Tongue::Hindi);

    /// "en", "gu", or "gu+en" for both. "both" is the name of Hindi with English in old settings.
    pub fn parse(s: &str) -> Self {
        if s == "both" {
            return Self::BOTH;
        }
        let (code, beside) = s.strip_suffix("+en").map_or((s, false), |c| (c, true));
        match Tongue::ALL.iter().find(|t| t.code() == code) {
            Some(t) if beside => Self::Beside(*t),
            Some(t) => Self::Local(*t),
            None => Self::English,
        }
    }

    pub fn text(self, key: &str) -> String {
        let en = EN.get(key).copied().unwrap_or(key);
        let own = |t: Tongue| t.words().get(key).copied().unwrap_or(en);
        match self {
            Self::English => en.into(),
            Self::Local(t) => own(t).into(),
            Self::Beside(t) if own(t) == en => en.into(),
            Self::Beside(t) => format!("{} / {en}", own(t)),
        }
    }

    /// The amount in words, one line for each language of the paper.
    pub fn amount_words(self, p: Paise) -> Vec<String> {
        match self {
            Self::English => vec![words::english(p)],
            Self::Local(t) => vec![numbers::amount(t, p)],
            Self::Beside(t) => vec![numbers::amount(t, p), words::english(p)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_files_have_the_same_words() {
        assert!(EN.len() > 25);
        for t in Tongue::ALL {
            let words = t.words();
            assert_eq!(
                EN.keys().collect::<Vec<_>>(),
                words.keys().collect::<Vec<_>>(),
                "{t:?}"
            );
            assert_eq!(Language::parse(t.code()), Language::Local(*t));
            for (key, word) in words {
                assert_eq!(&crate::text::drawable(word), word, "{t:?} {key}");
            }
        }
        assert_eq!(Language::BOTH.text("total"), "कुल / Total");
        assert_eq!(Language::parse("gu+en").text("total"), "કુલ / Total");
        assert_eq!(Language::parse("hi+en"), Language::BOTH);
    }
}

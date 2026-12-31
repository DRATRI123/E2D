//! Rules for medicine shops and Ayurveda: composition, drug schedules, label checks, health claims.
//! These help the user to look twice. They give no dose and no medical advice.
use serde::Deserialize;
use std::sync::LazyLock;

/// The same composition always gives the same key: parts in one order, without spaces.
/// "Caffeine 65 mg + Paracetamol 500mg" and "PARACETAMOL 500 MG, Caffeine 65MG" are equal.
pub fn composition_key(text: &str) -> String {
    let lower = text.to_lowercase().replace(" and ", "+");
    let mut parts: Vec<String> = lower
        .split(['+', ',', ';', '&', '\n'])
        .map(|p| {
            p.chars()
                .filter(|c| c.is_alphanumeric() || ".%/".contains(*c))
                .collect()
        })
        .filter(|p: &String| !p.is_empty())
        .collect();
    parts.sort();
    parts.join("+")
}

/// Schedules of the Drugs Rules that the app knows. The user chooses; the app never guesses one.
pub const SCHEDULES: [&str; 4] = ["G", "H", "H1", "X"];

/// These are given only on the prescription of a registered doctor.
pub fn needs_prescription(schedule: &str) -> bool {
    ["H", "H1", "X"].contains(&schedule)
}

/// What a label of an Ayurvedic medicine should say. `Some` is known from the product itself,
/// `None` needs eyes on the real label.
pub struct LabelFacts<'a> {
    pub name: &'a str,
    /// classical or proprietary
    pub kind: &'a str,
    pub reference_book: &'a str,
    pub ingredients: &'a str,
    pub pack_size: &'a str,
    pub maker: &'a str,
    pub licence_no: &'a str,
    pub shelf_life: bool,
    pub mrp: bool,
    pub batches: bool,
}

pub fn label_points(f: &LabelFacts) -> Vec<(&'static str, Option<bool>)> {
    let has = |s: &str| Some(!s.trim().is_empty());
    let mut out = vec![
        ("label-name", has(f.name)),
        ("label-ingredients", has(f.ingredients)),
        ("label-pack", has(f.pack_size)),
        ("label-maker", has(f.maker)),
        ("label-licence", has(f.licence_no)),
        ("label-batch", Some(f.batches)),
        ("label-expiry", Some(f.shelf_life)),
        ("label-mrp", Some(f.mrp)),
    ];
    if f.kind == "classical" {
        out.push(("label-book", has(f.reference_book)));
    }
    out.extend(
        [
            "label-words",
            "label-made-on",
            "label-external",
            "label-caution",
            "label-care",
        ]
        .map(|k| (k, None)),
    );
    out
}

#[derive(Deserialize)]
struct Claims {
    promises: Vec<String>,
    illnesses: Vec<String>,
}

static CLAIMS: LazyLock<Claims> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/claims.json")).expect("claims.json")
});

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimCheck {
    /// Words that promise a result.
    pub promises: Vec<String>,
    /// Illnesses that a medicine may not be advertised for.
    pub illnesses: Vec<String>,
}

/// Finds risky words in a text about a medicine. Nothing found does not mean that the text is allowed.
pub fn check_claims(text: &str) -> ClaimCheck {
    let clean = |s: &str| {
        let s: String = s
            .to_lowercase()
            .chars()
            // Hindi vowel signs are not letters for Rust's is_alphanumeric in every case.
            .map(|c| {
                if c.is_alphanumeric() || c == '%' || ('\u{900}'..='\u{963}').contains(&c) {
                    c
                } else {
                    ' '
                }
            })
            .collect();
        format!(" {} ", s.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let text = clean(text);
    let found = |words: &[String]| {
        words
            .iter()
            .filter(|w| text.contains(&clean(w)))
            .cloned()
            .collect()
    };
    ClaimCheck {
        promises: found(&CLAIMS.promises),
        illnesses: found(&CLAIMS.illnesses),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_compositions() {
        let key = composition_key("Paracetamol 500 mg + Caffeine 65mg");
        assert_eq!(key, "caffeine65mg+paracetamol500mg");
        assert_eq!(composition_key("caffeine 65 MG, PARACETAMOL 500mg"), key);
        assert_eq!(composition_key("Caffeine 65mg and Paracetamol 500 mg"), key);
        assert_ne!(composition_key("Paracetamol 650 mg + Caffeine 65mg"), key);
        assert_eq!(composition_key(" + "), "");
    }

    #[test]
    fn claims_are_found_as_whole_words() {
        let c = check_claims("Guaranteed! Cures diabetes, 100% safe");
        assert_eq!(c.promises, ["cures", "guaranteed", "100%"]);
        assert_eq!(c.illnesses, ["diabetes"]);
        assert_eq!(check_claims("गठिया का पक्का इलाज").promises, ["पक्का इलाज"]);
        // "secure" and "procures" hold no promise.
        assert_eq!(
            check_claims("Secure cap. Traditionally used after meals."),
            ClaimCheck::default()
        );
    }

    #[test]
    fn label_of_a_classical_medicine_names_its_book() {
        let f = LabelFacts {
            name: "Triphala",
            kind: "classical",
            reference_book: "",
            ingredients: "x",
            pack_size: "",
            maker: "",
            licence_no: "",
            shelf_life: true,
            mrp: false,
            batches: true,
        };
        let points = label_points(&f);
        assert!(points.contains(&("label-book", Some(false))));
        assert!(points.contains(&("label-ingredients", Some(true))));
        assert!(points.contains(&("label-words", None)));
    }
}

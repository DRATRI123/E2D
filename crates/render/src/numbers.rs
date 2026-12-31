//! Amounts in words in the Indian languages, from the full tables in `locales/numbers`.
//! Many of these languages have an own word for every number up to 99, and join or change
//! the word for hundreds and thousands, so nothing is built from pieces here.
use crate::labels::Tongue;
use bos_domain::{Paise, words};
use std::sync::LazyLock;

struct Table {
    small: Vec<&'static str>,
    /// Hundreds, thousands, lakhs: alone, and with a smaller number after them.
    steps: [[Vec<&'static str>; 2]; 3],
    /// One crore, and the word after a larger count.
    crore: [[&'static str; 2]; 2],
    amount: &'static str,
    amount_paise: &'static str,
}

fn parse(text: &'static str) -> Table {
    let line = |key: &str| {
        text.lines()
            .find_map(|l| l.split_once(" = ").filter(|(k, _)| *k == key))
            .map_or("", |(_, v)| v)
    };
    let list = |key: &str| line(key).split(" | ").collect::<Vec<_>>();
    let step = |key: &str| [list(key), list(&format!("{key}_more"))];
    let pair = |key: &str| line(key).split_once(" | ").map_or([""; 2], |(a, b)| [a, b]);
    Table {
        small: list("small"),
        steps: [step("hundred"), step("thousand"), step("lakh")],
        crore: [pair("crore"), pair("crore_more")],
        amount: line("amount"),
        amount_paise: line("amount_paise"),
    }
}

macro_rules! tables {
    ($($name:ident $code:literal),*) => {
        fn table(t: Tongue) -> Option<&'static Table> {
            match t {
                Tongue::Hindi => None,
                $(Tongue::$name => {
                    static T: LazyLock<Table> = LazyLock::new(|| {
                        parse(include_str!(concat!("../../../locales/numbers/", $code, ".txt")))
                    });
                    Some(&T)
                }),*
            }
        }
    };
}
tables!(
    Marathi "mr",
    Gujarati "gu",
    Punjabi "pa",
    Bengali "bn",
    Tamil "ta",
    Telugu "te",
    Kannada "kn",
    Malayalam "ml"
);

impl Table {
    fn number(&self, n: u64) -> String {
        if n == 0 {
            return self.small[0].into();
        }
        let mut parts = vec![];
        let crore = n / 10_000_000;
        let [one, many] = self.crore[usize::from(!n.is_multiple_of(10_000_000))];
        match crore {
            0 => {}
            1 => parts.push(one.to_string()),
            c => parts.push(format!("{} {many}", self.number(c))),
        }
        for (i, size, count) in [(2, 100_000, 100), (1, 1_000, 100), (0, 100, 10)] {
            let value = (n / size % count) as usize;
            if value > 0 {
                let more = usize::from(!n.is_multiple_of(size));
                parts.push(self.steps[i][more][value - 1].into());
            }
        }
        if !n.is_multiple_of(100) {
            parts.push(self.small[(n % 100) as usize].into());
        }
        parts.join(" ")
    }
}

pub fn amount(t: Tongue, p: Paise) -> String {
    let Some(table) = table(t) else {
        return words::hindi(p);
    };
    let a = p.unsigned_abs();
    let (rupees, paise) = (table.number(a / 100), (a % 100) as usize);
    if paise == 0 {
        return table.amount.replace("{r}", &rupees);
    }
    table
        .amount_paise
        .replace("{r}", &rupees)
        .replace("{p}", table.small[paise])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::drawable;
    use std::collections::BTreeSet;

    /// Two amounts must never read the same, and every number must have a word that can be drawn.
    #[test]
    fn every_amount_has_its_own_words() {
        for t in Tongue::ALL {
            let some = (0..=10_000)
                .chain((0..=9_999).map(|n| n * 1_000))
                .chain((0..=999).map(|n| n * 1_000_000))
                .chain((0..=999).map(|n| n * 10_000_019));
            let mut seen = BTreeSet::new();
            for rupees in some.collect::<BTreeSet<i64>>() {
                let words = amount(*t, rupees * 100);
                assert!(
                    !words.contains(['{', '|']) && !words.contains("  "),
                    "{words}"
                );
                assert!(seen.insert(words), "{t:?} {rupees}");
            }
            let paise: BTreeSet<_> = (0..100).map(|p| amount(*t, 500 + p)).collect();
            assert_eq!(paise.len(), 100);
            for n in 0..100 {
                for rupees in [n, n * 1_000, n * 100_000 + 999] {
                    let words = amount(*t, rupees * 100);
                    assert_eq!(drawable(&words), words);
                }
            }
        }
    }

    #[test]
    fn known_amounts() {
        let a = 1_234_567_890; // 1,23,45,678.90
        for (t, whole, words) in [
            (
                Tongue::Gujarati,
                "રૂપિયા પાંચસો ચોસઠ પૂરા",
                "રૂપિયા એક કરોડ ત્રેવીસ લાખ પિસ્તાલીસ હજાર છસો ઇઠ્યોતેર અને નેવું પૈસા પૂરા",
            ),
            (
                Tongue::Marathi,
                "रुपये पाचशे चौसष्ट फक्त",
                "रुपये एक कोटी तेवीस लाख पंचेचाळीस हजार सहाशे अठ्ठ्याहत्तर आणि नव्वद पैसे फक्त",
            ),
            (
                Tongue::Punjabi,
                "ਰੁਪਏ ਪੰਜ ਸੌ ਚੌਂਹਠ ਸਿਰਫ਼",
                "ਰੁਪਏ ਇੱਕ ਕਰੋੜ ਤੇਈ ਲੱਖ ਪੰਤਾਲੀ ਹਜ਼ਾਰ ਛੇ ਸੌ ਅਠੱਤਰ ਅਤੇ ਨੱਬੇ ਪੈਸੇ ਸਿਰਫ਼",
            ),
            (
                Tongue::Bengali,
                "টাকা পাঁচশো চৌষট্টি মাত্র",
                "টাকা এক কোটি তেইশ লাখ পঁয়তাল্লিশ হাজার ছয়শো আটাত্তর এবং নব্বই পয়সা মাত্র",
            ),
            (
                Tongue::Tamil,
                "ரூபாய் ஐந்நூற்று அறுபத்து நான்கு மட்டும்",
                "ரூபாய் ஒரு கோடியே இருபத்து மூன்று லட்சத்து நாற்பத்து ஐந்தாயிரத்து அறுநூற்று எழுபத்து எட்டு மற்றும் தொண்ணூறு பைசா மட்டும்",
            ),
            (
                Tongue::Telugu,
                "రూపాయలు ఐదు వందల అరవై నాలుగు మాత్రమే",
                "రూపాయలు ఒక కోటి ఇరవై మూడు లక్షల నలభై ఐదు వేల ఆరు వందల డెబ్బై ఎనిమిది మరియు తొంభై పైసలు మాత్రమే",
            ),
            (
                Tongue::Kannada,
                "ರೂಪಾಯಿ ಐನೂರ ಅರವತ್ತನಾಲ್ಕು ಮಾತ್ರ",
                "ರೂಪಾಯಿ ಒಂದು ಕೋಟಿ ಇಪ್ಪತ್ತಮೂರು ಲಕ್ಷದ ನಲವತ್ತೈದು ಸಾವಿರದ ಆರುನೂರ ಎಪ್ಪತ್ತೆಂಟು ಮತ್ತು ತೊಂಬತ್ತು ಪೈಸೆ ಮಾತ್ರ",
            ),
            (
                Tongue::Malayalam,
                "രൂപ അഞ്ഞൂറ്റി അറുപത്തിനാല് മാത്രം",
                "രൂപ ഒരു കോടി ഇരുപത്തിമൂന്ന് ലക്ഷത്തി നാല്പത്തി അയ്യായിരത്തി അറുനൂറ്റി എഴുപത്തിയെട്ട് കൂടാതെ തൊണ്ണൂറ് പൈസ മാത്രം",
            ),
        ] {
            assert_eq!(amount(t, 56_400), whole);
            assert_eq!(amount(t, a), words);
        }
        // Exactly one hundred has a word of its own in some languages.
        assert_eq!(amount(Tongue::Marathi, 10_000), "रुपये शंभर फक्त");
        assert_eq!(amount(Tongue::Telugu, 10_000), "రూపాయలు వంద మాత్రమే");
        assert_eq!(amount(Tongue::Telugu, 10_100), "రూపాయలు నూట ఒకటి మాత్రమే");
    }
}

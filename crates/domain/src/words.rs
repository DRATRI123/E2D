//! Amount in words, in lakh and crore.
use crate::Paise;

const EN: [&str; 20] = [
    "Zero",
    "One",
    "Two",
    "Three",
    "Four",
    "Five",
    "Six",
    "Seven",
    "Eight",
    "Nine",
    "Ten",
    "Eleven",
    "Twelve",
    "Thirteen",
    "Fourteen",
    "Fifteen",
    "Sixteen",
    "Seventeen",
    "Eighteen",
    "Nineteen",
];
const EN_TENS: [&str; 10] = [
    "", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety",
];

/// Hindi has its own word for each number up to 99.
const HI: [&str; 100] = [
    "शून्य",
    "एक",
    "दो",
    "तीन",
    "चार",
    "पाँच",
    "छह",
    "सात",
    "आठ",
    "नौ",
    "दस",
    "ग्यारह",
    "बारह",
    "तेरह",
    "चौदह",
    "पंद्रह",
    "सोलह",
    "सत्रह",
    "अठारह",
    "उन्नीस",
    "बीस",
    "इक्कीस",
    "बाईस",
    "तेईस",
    "चौबीस",
    "पच्चीस",
    "छब्बीस",
    "सत्ताईस",
    "अट्ठाईस",
    "उनतीस",
    "तीस",
    "इकतीस",
    "बत्तीस",
    "तैंतीस",
    "चौंतीस",
    "पैंतीस",
    "छत्तीस",
    "सैंतीस",
    "अड़तीस",
    "उनतालीस",
    "चालीस",
    "इकतालीस",
    "बयालीस",
    "तैंतालीस",
    "चौवालीस",
    "पैंतालीस",
    "छियालीस",
    "सैंतालीस",
    "अड़तालीस",
    "उनचास",
    "पचास",
    "इक्यावन",
    "बावन",
    "तिरपन",
    "चौवन",
    "पचपन",
    "छप्पन",
    "सत्तावन",
    "अट्ठावन",
    "उनसठ",
    "साठ",
    "इकसठ",
    "बासठ",
    "तिरसठ",
    "चौंसठ",
    "पैंसठ",
    "छियासठ",
    "सड़सठ",
    "अड़सठ",
    "उनहत्तर",
    "सत्तर",
    "इकहत्तर",
    "बहत्तर",
    "तिहत्तर",
    "चौहत्तर",
    "पचहत्तर",
    "छिहत्तर",
    "सतहत्तर",
    "अठहत्तर",
    "उन्यासी",
    "अस्सी",
    "इक्यासी",
    "बयासी",
    "तिरासी",
    "चौरासी",
    "पचासी",
    "छियासी",
    "सत्तासी",
    "अट्ठासी",
    "नवासी",
    "नब्बे",
    "इक्यानवे",
    "बानवे",
    "तिरानवे",
    "चौरानवे",
    "पंचानवे",
    "छियानवे",
    "सत्तानवे",
    "अट्ठानवे",
    "निन्यानवे",
];

fn below_hundred_en(n: usize) -> String {
    match (n / 10, n % 10) {
        (0 | 1, _) => EN[n].into(),
        (t, 0) => EN_TENS[t].into(),
        (t, u) => format!("{} {}", EN_TENS[t], EN[u]),
    }
}

fn number(n: u64, small: &dyn Fn(usize) -> String, units: [&str; 4]) -> String {
    if n == 0 {
        return small(0);
    }
    let mut parts = vec![];
    let crore = n / 10_000_000;
    if crore > 0 {
        parts.push(format!("{} {}", number(crore, small, units), units[3]));
    }
    for (value, unit) in [
        (n / 100_000 % 100, units[2]),
        (n / 1000 % 100, units[1]),
        (n / 100 % 10, units[0]),
    ] {
        if value > 0 {
            parts.push(format!("{} {unit}", small(value as usize)));
        }
    }
    if !n.is_multiple_of(100) {
        parts.push(small((n % 100) as usize));
    }
    parts.join(" ")
}

pub fn english(p: Paise) -> String {
    let u = ["Hundred", "Thousand", "Lakh", "Crore"];
    let a = p.unsigned_abs();
    let rupees = number(a / 100, &below_hundred_en, u);
    match a % 100 {
        0 => format!("Rupees {rupees} Only"),
        x => format!(
            "Rupees {rupees} and {} Paise Only",
            below_hundred_en(x as usize)
        ),
    }
}

pub fn hindi(p: Paise) -> String {
    let small = |n: usize| HI[n].to_string();
    let a = p.unsigned_abs();
    let rupees = number(a / 100, &small, ["सौ", "हज़ार", "लाख", "करोड़"]);
    match a % 100 {
        0 => format!("{rupees} रुपये मात्र"),
        x => format!("{rupees} रुपये और {} पैसे मात्र", HI[x as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_words() {
        assert_eq!(english(56_400), "Rupees Five Hundred Sixty Four Only");
        assert_eq!(english(0), "Rupees Zero Only");
        assert_eq!(
            english(1_234_567_890),
            "Rupees One Crore Twenty Three Lakh Forty Five Thousand Six Hundred Seventy Eight and Ninety Paise Only"
        );
        assert_eq!(english(100_000_000_000_000), "Rupees One Lakh Crore Only");
        assert_eq!(english(1_000_000), "Rupees Ten Thousand Only");
    }

    #[test]
    fn hindi_words() {
        assert_eq!(hindi(56_400), "पाँच सौ चौंसठ रुपये मात्र");
        assert_eq!(hindi(153_100), "एक हज़ार पाँच सौ इकतीस रुपये मात्र");
        let mut all = HI.to_vec();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 100, "every number has its own word");
    }
}

//! Code 128, the barcode of the labels. Every scanner reads it, and it holds letters and digits.

/// Widths of three bars and three spaces for each symbol.
const SYMBOLS: &str = "\
    212222 222122 222221 121223 121322 131222 122213 122312 132212 221213 221312 231212 \
    112232 122132 122231 113222 123122 123221 223211 221132 221231 213212 223112 312131 \
    311222 321122 321221 312212 322112 322211 212123 212321 232121 111323 131123 131321 \
    112313 132113 132311 211313 231113 231311 112133 112331 132131 113123 113321 133121 \
    313121 211331 231131 213113 213311 213131 311123 311321 331121 312113 312311 332111 \
    314111 221411 431111 111224 111422 121124 121421 141122 141221 112214 112412 122114 \
    122411 142112 142211 241211 221114 413111 241112 134111 111242 121142 121241 114212 \
    124112 124211 411212 421112 421211 212141 214121 412121 111143 111341 131141 114113 \
    114311 411113 411311 113141 114131 311141 411131 211412 211214 211232";
const STOP: &str = "2331112";
const START_B: usize = 104;
const START_C: usize = 105;
const TO_C: usize = 99;
const TO_B: usize = 100;

/// Values of the symbols, from the start to the check symbol.
fn values(text: &str) -> Option<Vec<usize>> {
    let b = text.as_bytes();
    if b.is_empty() || !b.iter().all(|c| (32..127).contains(c)) {
        return None;
    }
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let (mut out, mut i, mut pairs) = (vec![], 0, false);
    while i < b.len() {
        let run = digits(i);
        // Pairs of digits take half the room. It pays from four digits on.
        let want = if pairs {
            run >= 2
        } else {
            run >= 4 && run.is_multiple_of(2) || run == b.len() - i && run == 2 && i == 0
        };
        if out.is_empty() {
            out.push(if want { START_C } else { START_B });
        } else if want != pairs {
            out.push(if want { TO_C } else { TO_B });
        }
        pairs = want;
        if pairs {
            out.push(usize::from(b[i] - b'0') * 10 + usize::from(b[i + 1] - b'0'));
            i += 2;
        } else {
            out.push(usize::from(b[i]) - 32);
            i += 1;
        }
    }
    let check = out[0] + out.iter().enumerate().map(|(n, v)| n * v).sum::<usize>();
    out.push(check % 103);
    Some(out)
}

/// Start and width of each black bar in units of the thinnest bar, and the whole width.
/// None: the text holds signs that this barcode cannot show.
pub fn code128(text: &str) -> Option<(Vec<(u32, u32)>, u32)> {
    let table: Vec<&str> = SYMBOLS.split_whitespace().collect();
    let mut widths = String::new();
    for v in values(text)? {
        widths.push_str(table.get(v)?);
    }
    widths.push_str(STOP);
    let (mut bars, mut x) = (vec![], 0);
    for (n, w) in widths.chars().filter_map(|c| c.to_digit(10)).enumerate() {
        if n % 2 == 0 {
            bars.push((x, w));
        }
        x += w;
    }
    Some((bars, x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_well_formed() {
        let all: Vec<&str> = SYMBOLS.split_whitespace().collect();
        assert_eq!(all.len(), 106);
        for s in all {
            assert_eq!(s.chars().filter_map(|c| c.to_digit(10)).sum::<u32>(), 11);
        }
        // Pairs of digits: start, four pairs, check.
        assert_eq!(values("12345678").unwrap().len(), 6);
        // The usual example PJJ123C has 54 with start A, so 55 with start B.
        assert_eq!(*values("PJJ123C").unwrap().last().unwrap(), 55);
        assert!(code128("नीम").is_none() && code128("").is_none());
    }
}

//! A small JSON writer. Amounts are written digit by digit from whole paise, never through a
//! floating point number, and the fields stay in the order of the official layout.
use bos_domain::{Date, Paise};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum J {
    Text(String),
    /// Written as it is. Only made by the functions below.
    Number(String),
    Null,
    List(Vec<J>),
    Object(Vec<(&'static str, J)>),
}

pub fn text(s: impl Into<String>) -> J {
    J::Text(s.into())
}
pub fn int(n: i64) -> J {
    J::Number(n.to_string())
}
/// `value` has `places` decimals: 12345 with 2 places is 123.45.
fn decimal(value: i64, places: u32) -> J {
    let one = 10i64.pow(places);
    let sign = if value < 0 { "-" } else { "" };
    let (whole, rest) = (value.abs() / one, value.abs() % one);
    let digits = format!("{rest:0w$}", w = places as usize);
    let digits = digits.trim_end_matches('0');
    J::Number(match digits {
        "" => format!("{sign}{whole}"),
        d => format!("{sign}{whole}.{d}"),
    })
}
pub fn rupees(paise: Paise) -> J {
    decimal(paise, 2)
}
pub fn quantity(e3: i64) -> J {
    decimal(e3, 3)
}
/// 500 basis points are 5 percent.
pub fn percent(bp: i64) -> J {
    decimal(bp, 2)
}
pub fn slashes(d: Date) -> J {
    text(d.indian().replace('-', "/"))
}

impl J {
    pub fn write(&self) -> String {
        let mut out = String::new();
        self.put(&mut out);
        out
    }
    fn put(&self, out: &mut String) {
        let quoted = |s: &str| serde_json::Value::from(s).to_string();
        match self {
            Self::Text(s) => out.push_str(&quoted(s)),
            Self::Number(n) => out.push_str(n),
            Self::Null => out.push_str("null"),
            Self::List(l) => {
                out.push('[');
                for (i, v) in l.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.put(out);
                }
                out.push(']');
            }
            Self::Object(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&quoted(k));
                    out.push(':');
                    v.put(out);
                }
                out.push('}');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_numbers() {
        let l = J::List(vec![
            rupees(12_345),
            rupees(-5),
            rupees(90_071_992_547_409_931),
            quantity(1_500),
            percent(25),
            int(0),
        ]);
        assert_eq!(l.write(), "[123.45,-0.05,900719925474099.31,1.5,0.25,0]");
        let o = J::Object(vec![("b", text("नीम \"5\"\n")), ("a", J::Null)]);
        assert_eq!(o.write(), "{\"b\":\"नीम \\\"5\\\"\\n\",\"a\":null}");
    }
}

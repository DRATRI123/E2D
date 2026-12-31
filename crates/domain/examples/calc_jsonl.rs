//! Reads one invoice per line as JSON, writes the result as JSON.
//! Used by tools/python/gst_crosscheck.py.
use bos_domain::returns::{Returned, return_part};
use bos_domain::*;
use std::io::{BufRead, Write, stdin, stdout};

#[derive(serde::Deserialize)]
struct Case {
    invoice: InvoiceInput,
    /// Quantities in which the first line comes back, one return after another.
    returns: Vec<Qty>,
}

#[derive(serde::Serialize)]
struct Answer {
    calc: Result<InvoiceCalc, String>,
    returns: Vec<Returned>,
}

fn main() {
    let mut out = std::io::BufWriter::new(stdout().lock());
    for line in stdin().lock().lines() {
        let case: Case = serde_json::from_str(&line.unwrap()).expect("bad test case");
        let calc = calculate(&case.invoice);
        let mut returns = vec![];
        if let Ok(c) = &calc {
            let original = Returned {
                qty: case.invoice.lines[0].qty,
                tax: c.lines[0].tax,
                round_off: c.round_off,
            };
            let mut done = Returned::default();
            for q in case.returns {
                let p = return_part(&original, &done, q).unwrap();
                done.add(&p);
                returns.push(p);
            }
        }
        let answer = Answer {
            calc: calc.map_err(|e| e.to_string()),
            returns,
        };
        serde_json::to_writer(&mut out, &answer).unwrap();
        out.write_all(b"\n").unwrap();
    }
}

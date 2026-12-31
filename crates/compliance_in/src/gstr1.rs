//! GSTR-1 in the layout of the Returns Offline Tool: the file a business uploads on the portal.
//! The network has published no formal schema of the file. Field names were compared with a public
//! description of it and with the sheets in the official manual (docs/FACTS.md).
use crate::json::{J, int, percent, rupees, text};
use crate::papers::{Paper, PaperKind, Problem, TaxLine, Untaxed, problem};
use crate::{SupplyReason, limit, uqc};
use bos_domain::{Date, Paise};
use std::collections::BTreeMap;

/// Numbers that one device gave to one type of document in the period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// Kind of document in table 13: 1 invoices for sales, 2 own invoices for purchases,
    /// 4 debit notes, 5 credit notes, 6 receipt, 7 payment and 8 refund vouchers, 9 to 12 challans.
    pub kind: i64,
    pub from: String,
    pub to: String,
    pub total: i64,
    pub cancelled: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Section {
    /// b2b, b2cl, b2cs, cdnr, cdnur, exp, nil, hsn-b2b, hsn-b2c
    pub key: &'static str,
    pub count: i64,
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
}

#[derive(Debug, Clone, Default)]
pub struct Gstr1 {
    pub json: String,
    pub sections: Vec<Section>,
    pub problems: Vec<Problem>,
}

pub struct Input<'a> {
    pub gstin: &'a str,
    /// Last day of the month or quarter.
    pub period_end: Date,
    /// Turnover above 5 crore in the year before.
    pub large: bool,
    /// Final documents of the period that are not cancelled.
    pub papers: &'a [Paper],
    pub series: &'a [Series],
}

#[derive(Default, Clone, Copy)]
struct Sum {
    taxable: Paise,
    cgst: Paise,
    sgst: Paise,
    igst: Paise,
    qty_e3: i64,
}

impl Sum {
    fn add(&mut self, l: &TaxLine, sign: i64) {
        self.taxable += l.taxable * sign;
        self.cgst += l.cgst * sign;
        self.sgst += l.sgst * sign;
        self.igst += l.igst * sign;
    }
}

/// Where a bill, or the bill behind a note, belongs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Registered(&'static str),
    Export(bool),
    Large,
    Small,
}

fn class(p: &Paper) -> Class {
    match p.reason {
        SupplyReason::SezWithTax => return Class::Registered("SEWP"),
        SupplyReason::SezWithoutTax => return Class::Registered("SEWOP"),
        SupplyReason::ExportWithTax => return Class::Export(true),
        SupplyReason::ExportWithoutTax => return Class::Export(false),
        _ => {}
    }
    if !p.buyer.gstin.is_empty() {
        return Class::Registered("R");
    }
    let (value, date) = match &p.original {
        Some(o) => (o.payable, o.date),
        None => (p.payable, p.date),
    };
    let large = limit("b2c_large", date).is_some_and(|l| value > l);
    if p.inter_state() && large {
        Class::Large
    } else {
        Class::Small
    }
}

fn date(d: Date) -> J {
    text(d.indian())
}

/// Tax rows of a document, one for each rate. Lines without tax go to the nil table.
fn by_rate(p: &Paper) -> BTreeMap<i64, Sum> {
    let mut rows = BTreeMap::<i64, Sum>::new();
    for l in p.lines.iter().filter(|l| l.untaxed.is_none()) {
        rows.entry(l.rate_bp).or_default().add(l, 1);
    }
    rows
}

fn amounts(rate_bp: i64, s: &Sum, inter: bool) -> Vec<(&'static str, J)> {
    let mut o = vec![("rt", percent(rate_bp)), ("txval", rupees(s.taxable))];
    if inter {
        o.push(("iamt", rupees(s.igst)));
    } else {
        o.push(("camt", rupees(s.cgst)));
        o.push(("samt", rupees(s.sgst)));
    }
    o.push(("csamt", int(0)));
    o
}

fn items(p: &Paper) -> J {
    let inter = p.inter_state();
    let row = |(rate, s): (&i64, &Sum)| {
        J::Object(vec![
            ("num", int(rate + 1)),
            ("itm_det", J::Object(amounts(*rate, s, inter))),
        ])
    };
    J::List(by_rate(p).iter().map(row).collect())
}

pub fn build(input: &Input) -> Gstr1 {
    let mut out = Gstr1::default();
    let mut b2b = BTreeMap::<&str, Vec<J>>::new();
    let mut cdnr = BTreeMap::<&str, Vec<J>>::new();
    let mut b2cl = BTreeMap::<&str, Vec<J>>::new();
    let mut exports = BTreeMap::<&str, Vec<J>>::new();
    let mut cdnur = vec![];
    let mut b2cs = BTreeMap::<(bool, &str, i64), Sum>::new();
    let mut nil = BTreeMap::<&str, (Paise, Paise)>::new();
    let mut hsn = [BTreeMap::new(), BTreeMap::new()];
    let mut sections = BTreeMap::<&'static str, Section>::new();
    let digits = if input.large {
        "hsn_digits_large"
    } else {
        "hsn_digits_small"
    };
    let digits = limit(digits, input.period_end).unwrap_or(0);

    for p in input.papers {
        let sign = p.sign();
        let class = class(p);
        let registered = matches!(class, Class::Registered(_));
        let is_note = !matches!(p.kind, PaperKind::Invoice { .. });
        let mut count = |key: &'static str, rows: &BTreeMap<i64, Sum>, n: i64| {
            let s = sections.entry(key).or_insert(Section {
                key,
                ..Default::default()
            });
            s.count += n;
            for r in rows.values() {
                s.taxable += r.taxable * sign;
                s.cgst += r.cgst * sign;
                s.sgst += r.sgst * sign;
                s.igst += r.igst * sign;
            }
        };
        let place = if p.place_of_supply.is_empty() {
            &p.seller.state
        } else {
            &p.place_of_supply
        };
        if p.place_of_supply.is_empty() && registered {
            out.problems
                .push(problem("state_missing", p, &p.buyer.name));
        }
        if registered && p.buyer.gstin.is_empty() {
            out.problems
                .push(problem("gstin_missing", p, &p.buyer.name));
        }

        for l in &p.lines {
            let code = p.hsn(l);
            if code.is_empty() {
                // Asked only where the law asks: small shops may leave it out for people without GSTIN.
                if registered || input.large {
                    out.problems.push(problem("hsn_missing", p, &l.name));
                }
            } else if (code.len() as i64) < digits && (registered || input.large) {
                out.problems
                    .push(problem("hsn_short", p, &format!("{} · {code}", l.name)));
            }
            if let Some(why) = l.untaxed {
                let key = match (p.inter_state(), registered) {
                    (true, true) => "INTRB2B",
                    (false, true) => "INTRAB2B",
                    (true, false) => "INTRB2C",
                    (false, false) => "INTRAB2C",
                };
                let n = nil.entry(key).or_default();
                match why {
                    Untaxed::Nil => n.0 += l.taxable * sign,
                    Untaxed::Exempt => n.1 += l.taxable * sign,
                }
            }
            let service = code.starts_with("99");
            let unit = if service { "NA" } else { uqc(&l.unit) };
            let unit = if l.is_charge && !service {
                uqc(main_unit(p))
            } else {
                unit
            };
            let s = hsn[usize::from(!registered)]
                .entry((code.to_string(), unit, l.rate_bp))
                .or_insert_with(Sum::default);
            s.add(l, sign);
            if !service && !l.is_charge {
                s.qty_e3 += l.qty_e3 * sign;
            }
        }

        let rows = by_rate(p);
        if rows.is_empty() {
            continue;
        }
        let mut head = if is_note {
            let kind = if p.kind == PaperKind::CreditNote {
                "C"
            } else {
                "D"
            };
            vec![
                ("ntty", text(kind)),
                ("nt_num", text(&p.number)),
                ("nt_dt", date(p.date)),
            ]
        } else {
            vec![("inum", text(&p.number)), ("idt", date(p.date))]
        };
        head.push(("val", rupees(p.payable)));
        match class {
            Class::Registered(kind) => {
                head.push(("pos", text(place)));
                head.push(("rchrg", text("N")));
                head.push(("inv_typ", text(kind)));
                head.push(("itms", items(p)));
                let (key, list) = if is_note {
                    ("cdnr", &mut cdnr)
                } else {
                    ("b2b", &mut b2b)
                };
                count(key, &rows, 1);
                list.entry(&p.buyer.gstin)
                    .or_default()
                    .push(J::Object(head));
            }
            Class::Export(_) | Class::Large if is_note => {
                let kind = match class {
                    Class::Export(true) => "EXPWP",
                    Class::Export(false) => "EXPWOP",
                    _ => "B2CL",
                };
                head.insert(0, ("typ", text(kind)));
                if class == Class::Large {
                    head.push(("pos", text(place)));
                }
                head.push(("itms", items(p)));
                count("cdnur", &rows, 1);
                cdnur.push(J::Object(head));
            }
            Class::Export(paid) => {
                let row = |(rate, s): (&i64, &Sum)| J::Object(amounts(*rate, s, true));
                head.push(("itms", J::List(rows.iter().map(row).collect())));
                count("exp", &rows, 1);
                let key = if paid { "WPAY" } else { "WOPAY" };
                exports.entry(key).or_default().push(J::Object(head));
            }
            Class::Large => {
                head.push(("itms", items(p)));
                count("b2cl", &rows, 1);
                b2cl.entry(place).or_default().push(J::Object(head));
            }
            Class::Small => {
                // Only totals. Notes for small bills are taken off here.
                count("b2cs", &rows, 0);
                for (rate, s) in &rows {
                    let t = b2cs.entry((p.inter_state(), place, *rate)).or_default();
                    t.taxable += s.taxable * sign;
                    t.cgst += s.cgst * sign;
                    t.sgst += s.sgst * sign;
                    t.igst += s.igst * sign;
                }
            }
        }
    }

    b2cs.retain(|_, s| s.taxable != 0 || s.cgst != 0 || s.igst != 0);
    if let Some(s) = sections.get_mut("b2cs") {
        s.count = b2cs.len() as i64;
    }
    if !nil.is_empty() {
        let taxable = nil.values().map(|n| n.0 + n.1).sum();
        let count = nil.len() as i64;
        sections.insert(
            "nil",
            Section {
                key: "nil",
                count,
                taxable,
                ..Default::default()
            },
        );
    }
    let end = input.period_end;
    let mut top = vec![
        ("gstin", text(input.gstin)),
        ("fp", text(format!("{:02}{}", end.month(), end.year()))),
    ];
    let grouped = |key: &'static str, list: &'static str, m: BTreeMap<&str, Vec<J>>| {
        let one = |(k, v): (&str, Vec<J>)| J::Object(vec![(key, text(k)), (list, J::List(v))]);
        J::List(m.into_iter().map(one).collect())
    };
    let mut put = |key: &'static str, v: J| {
        if v != J::List(vec![]) {
            top.push((key, v));
        }
    };
    put("b2b", grouped("ctin", "inv", b2b));
    put("b2cl", grouped("pos", "inv", b2cl));
    let small = |((inter, place, rate), s): (&(bool, &str, i64), &Sum)| {
        let mut o = vec![
            ("sply_ty", text(if *inter { "INTER" } else { "INTRA" })),
            ("pos", text(*place)),
            ("typ", text("OE")),
        ];
        o.extend(amounts(*rate, s, *inter));
        J::Object(o)
    };
    put("b2cs", J::List(b2cs.iter().map(small).collect()));
    put("cdnr", grouped("ctin", "nt", cdnr));
    put("cdnur", J::List(cdnur));
    put("exp", grouped("exp_typ", "inv", exports));
    if !nil.is_empty() {
        let row = |(key, (zero, exempt)): (&&str, &(Paise, Paise))| {
            J::Object(vec![
                ("sply_ty", text(*key)),
                ("nil_amt", rupees(*zero)),
                ("expt_amt", rupees(*exempt)),
                ("ngsup_amt", int(0)),
            ])
        };
        let rows = nil.iter().map(row).collect();
        put("nil", J::Object(vec![("inv", J::List(rows))]));
    }
    hsn.iter_mut()
        .for_each(|m| m.retain(|(code, ..), _| !code.is_empty()));
    let tables = [("hsn_b2b", "hsn-b2b"), ("hsn_b2c", "hsn-b2c")];
    if limit("hsn_split", end).is_some() {
        let mut parts = vec![];
        for (rows, (name, key)) in hsn.iter().zip(tables) {
            if !rows.is_empty() {
                parts.push((name, hsn_rows(rows)));
            }
            section_of(&mut sections, key, rows);
        }
        if !parts.is_empty() {
            put("hsn", J::Object(parts));
        }
    } else {
        let [mut all, rest] = hsn.clone();
        for (k, s) in rest {
            let t: &mut Sum = all.entry(k).or_default();
            t.taxable += s.taxable;
            t.cgst += s.cgst;
            t.sgst += s.sgst;
            t.igst += s.igst;
            t.qty_e3 += s.qty_e3;
        }
        if !all.is_empty() {
            put("hsn", J::Object(vec![("data", hsn_rows(&all))]));
        }
        section_of(&mut sections, "hsn-b2b", &all);
    }
    if !input.series.is_empty() {
        put(
            "doc_issue",
            J::Object(vec![("doc_det", series(input.series))]),
        );
    }
    out.json = J::Object(top).write();
    let order = [
        "b2b", "b2cl", "b2cs", "cdnr", "cdnur", "exp", "nil", "hsn-b2b", "hsn-b2c",
    ];
    out.sections = order.iter().filter_map(|k| sections.remove(k)).collect();
    out.problems.sort();
    out.problems.dedup();
    out
}

fn main_unit(p: &Paper) -> &str {
    (p.lines.iter().filter(|l| !l.is_charge))
        .max_by_key(|l| l.taxable)
        .map_or("", |l| &l.unit)
}

type HsnRows = BTreeMap<(String, &'static str, i64), Sum>;

fn section_of(all: &mut BTreeMap<&'static str, Section>, key: &'static str, rows: &HsnRows) {
    if rows.is_empty() {
        return;
    }
    let mut s = Section {
        key,
        count: rows.len() as i64,
        ..Default::default()
    };
    for r in rows.values() {
        s.taxable += r.taxable;
        s.cgst += r.cgst;
        s.sgst += r.sgst;
        s.igst += r.igst;
    }
    all.insert(key, s);
}

fn hsn_rows(rows: &HsnRows) -> J {
    let row = |(i, ((code, unit, rate), s)): (usize, (&(String, &str, i64), &Sum))| {
        J::Object(vec![
            ("num", int(i as i64 + 1)),
            ("hsn_sc", text(code)),
            ("desc", text("")),
            ("uqc", text(*unit)),
            // Two decimals are allowed.
            ("qty", rupees(bos_domain::div_round(s.qty_e3.into(), 10))),
            ("rt", percent(*rate)),
            ("txval", rupees(s.taxable)),
            ("iamt", rupees(s.igst)),
            ("camt", rupees(s.cgst)),
            ("samt", rupees(s.sgst)),
            ("csamt", int(0)),
        ])
    };
    J::List(rows.iter().enumerate().map(row).collect())
}

fn series(all: &[Series]) -> J {
    let mut kinds = BTreeMap::<i64, Vec<J>>::new();
    for s in all {
        let docs = kinds.entry(s.kind).or_default();
        docs.push(J::Object(vec![
            ("num", int(docs.len() as i64 + 1)),
            ("from", text(&s.from)),
            ("to", text(&s.to)),
            ("totnum", int(s.total)),
            ("cancel", int(s.cancelled)),
            ("net_issue", int(s.total - s.cancelled)),
        ]));
    }
    let one = |(k, docs)| J::Object(vec![("doc_num", int(k)), ("docs", J::List(docs))]);
    J::List(kinds.into_iter().map(one).collect())
}

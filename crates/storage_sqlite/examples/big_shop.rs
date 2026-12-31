//! Speed with a large shop. cargo run --release -p bos-storage-sqlite --example big_shop -- 100000
#[path = "../tests/common/mod.rs"]
mod common;

use bos_render::{Language, Pictures, bill_pdf};
use bos_storage_sqlite::{BatchInput, BillFilter, BusinessInput, ReportInfo, report_list};
use common::*;
use std::hint::black_box;
use std::time::Instant;

const DAY_MS: i64 = 86_400_000;

/// Runs the work several times and prints the middle and the slowest time.
fn measure<T>(name: &str, mut work: impl FnMut(usize) -> T) {
    let mut ms: Vec<f64> = (0..15)
        .map(|i| {
            let t = Instant::now();
            black_box(work(i));
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!("| {name} | {:.1} | {:.1} |", ms[7], ms[14]);
}

fn main() {
    let bills: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(100_000);
    let began = Instant::now();
    let mut x = shop("regular");
    x.s.update_business(&BusinessInput {
        gstin: "24AAPFU0939F1Z1".into(),
        ..business("regular")
    })
    .unwrap();
    // Bills are spread over 300 days that end today, so lists and reports see real dates.
    x.set_time(NOON - 300 * DAY_MS);
    let words = [
        "Triphala",
        "Ashwagandha",
        "Brahmi",
        "Neem",
        "Tulsi",
        "Amla",
        "Giloy",
        "Shatavari",
    ];
    let forms = ["Churna", "Vati", "Tailam", "Kwath", "Ghrita"];
    let products: Vec<String> = (0..10_000)
        .map(|i| {
            let name = format!("{} {} {i}", words[i % 8], forms[i % 5]);
            x.product(&name, 100, 60, 1_000_000, "GST5")
        })
        .collect();
    let parties: Vec<String> = (0..20_000)
        .map(|i| x.party(&format!("Ramesh Patel {i}"), Some("24")))
        .collect();
    let suppliers: Vec<String> = (0..200)
        .map(|i| x.supplier(&format!("Agency {i}"), "", Some("24")))
        .collect();
    let buy = |x: &mut Shop, i: usize, lines: usize| {
        let items: Vec<(&str, i64, i64)> = (0..lines)
            .map(|n| (products[(i * 11 + n * 17) % 10_000].as_str(), 20, 55))
            .collect();
        let mut b = x.buy(&suppliers[i % 200], &format!("N{i}-{lines}"), &items);
        for (n, l) in b.lines.iter_mut().enumerate() {
            l.batch = BatchInput {
                batch_no: format!("B{}", (i + n) % 50),
                expires_on: Some(day(if n % 5 == 0 {
                    "2027-02-28"
                } else {
                    "2028-01-31"
                })),
                ..Default::default()
            };
        }
        x.s.save_purchase(&b).unwrap();
    };
    // Every third product is kept in batches.
    for p in products.iter().step_by(3) {
        x.change(p, |p| p.tracking = "expiry".into()).unwrap();
    }
    for i in 0..bills {
        x.set_time(NOON - 300 * DAY_MS + (i as i64) * 300 * DAY_MS / bills as i64);
        let lines: Vec<(&str, i64, i64)> = (0..3)
            .map(|n| (products[(i * 7 + n * 13) % 10_000].as_str(), 1, 100))
            .collect();
        let mut b = x.bill(Some(&parties[i % 20_000]), &lines);
        if i % 3 > 0 {
            b.payments = vec![cash(&x.s, 100)];
        }
        x.s.finalize_bill(&b).unwrap();
        if i % 20 == 0 {
            buy(&mut x, i / 20, 5);
        }
    }
    x.set_time(NOON);
    println!(
        "10,000 products, 20,000 customers, {bills} bills and {} purchases made in {:.0} s\n",
        bills / 20,
        began.elapsed().as_secs_f64()
    );
    println!("| Action | Middle ms | Slowest ms |\n|---|---|---|");
    let twenty: Vec<(&str, i64, i64)> = products[..20]
        .iter()
        .map(|p| (p.as_str(), 1, 100))
        .collect();
    let (path, env) = (x.path.clone(), x.env.clone());
    measure("Open the database and load Home", |_| {
        open(&path, &env).home().unwrap()
    });
    measure("Home", |_| x.s.home().unwrap());
    measure("Month numbers of Home", |_| x.s.month().unwrap());
    let queries = ["trif", "ashvagandha churna", "9999", "त्रिफला", "tulsi va"];
    measure("Product search", |i| {
        x.s.products(queries[i % 5], None, 50).unwrap()
    });
    measure("Customer search", |i| {
        x.s.parties(Side::Customer, &format!("ramesh {}", i * 1111), None, 50)
            .unwrap()
    });
    measure("Newest 50 bills", |_| {
        x.s.bills(&BillFilter::default(), None, 50).unwrap()
    });
    let mut last = String::new();
    measure("Finalize a 20-line bill", |_| {
        let b = x.bill(Some(&parties[5]), &twenty);
        x.s.finalize_bill(&b).unwrap();
        last = b.id;
    });
    measure("Save a purchase with 20 batches", |i| buy(&mut x, i, 20));
    measure("What expires in 90 days", |_| x.s.expiring(90).unwrap());
    let print = x.s.bill(&last).unwrap().print;
    measure("A4 PDF with 20 lines", |_| {
        bill_pdf(
            &print,
            Language::BOTH,
            &Default::default(),
            &Pictures::default(),
            1,
        )
        .unwrap()
    });
    // Reports of one month and the backup are slower, so each runs once.
    let once = |name: &str, t: Instant| {
        println!("| {name} | {:.0} | |", t.elapsed().as_secs_f64() * 1000.0);
    };
    let today = x.s.today();
    let mut slowest = (0.0, "");
    for ReportInfo { key, .. } in report_list() {
        let t = Instant::now();
        black_box(x.s.report(key, today.add_days(-29), today, true).unwrap());
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms > 500.0 {
            eprintln!("slow report: {key} {ms:.0} ms");
        }
        if ms > slowest.0 {
            slowest = (ms, key);
        }
    }
    println!(
        "| Slowest report of 30 days: {} | {:.0} | |",
        slowest.1, slowest.0
    );
    let t = Instant::now();
    black_box(x.s.gstr1(day("2026-11-01"), day("2026-11-30")).unwrap());
    once("GSTR-1 file of one month", t);
    let t = Instant::now();
    black_box(x.s.gstr3b(day("2026-11-01"), day("2026-11-30")).unwrap());
    once("GSTR-3B working of one month", t);
    x.s.set_backup_password("correct horse").unwrap();
    let file = x.path.with_extension("bosbackup");
    let t = Instant::now();
    x.s.backup_job().unwrap().run(&file).unwrap();
    once("Make a backup and check it", t);
    println!(
        "| Size of the backup: {} MB | | |",
        std::fs::metadata(&file).unwrap().len() / 1_000_000
    );
    let t = Instant::now();
    let problems = x.s.check_data().unwrap();
    println!(
        "| Check my data | {:.0} | |\n\nProblems found: {}. File size: {} MB",
        t.elapsed().as_secs_f64() * 1000.0,
        problems.len(),
        std::fs::metadata(&x.path).unwrap().len() / 1_000_000
    );
}

use bos_domain::returns::{Returned, return_part};
use bos_domain::*;
use proptest::prelude::*;

fn line() -> impl Strategy<Value = LineInput> {
    (
        1i64..200_000,
        0i64..5_000,
        0i64..50_000_000,
        any::<bool>(),
        0i64..=10_000,
        prop::sample::select(vec![0i64, 25, 300, 500, 1200, 1800, 2800, 4000]),
    )
        .prop_map(|(q, f, p, incl, d, r)| LineInput {
            qty: Qty(q),
            free_qty: Qty(f),
            unit_price: Price(p),
            price_includes_tax: incl,
            discount: Discount::Percent(RateBp(d)),
            rate: RateBp(r),
        })
}

fn supply() -> impl Strategy<Value = Supply> {
    prop::sample::select(vec![
        Supply::IntraState,
        Supply::InterState,
        Supply::Untaxed,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn totals_equal_their_parts(
        lines in prop::collection::vec(line(), 1..30), s in supply(), d in 0i64..=10_000,
    ) {
        let input = InvoiceInput {
            lines, charges: vec![ChargeInput { amount: 5000, includes_tax: true, rate: RateBp(1800) }],
            discount: Discount::Percent(RateBp(d)), supply: s, round_to_rupee: true,
        };
        let c = calculate(&input).unwrap();
        let parts: i64 = c.lines.iter().map(|l| l.tax.total()).sum::<i64>()
            + c.charges.iter().map(|t| t.total()).sum::<i64>();
        prop_assert_eq!(c.total, parts);
        prop_assert_eq!(c.payable, c.total + c.round_off);
        prop_assert!(c.payable % 100 == 0 && c.round_off.abs() <= 50);
        for l in &c.lines {
            prop_assert!(l.tax.taxable >= 0 && l.tax.cgst == l.tax.sgst);
        }
        if s == Supply::Untaxed { prop_assert_eq!(c.sum.tax(), 0); }
    }

    /// Many tiny lines are where separate rounding of discount shares goes wrong.
    #[test]
    fn discount_is_fully_used_and_no_line_goes_negative(
        paise in prop::collection::vec(0i64..4, 1..40), pct in 0i64..=100,
    ) {
        let sum: i64 = paise.iter().sum();
        let discount = sum * pct / 100;
        let lines = paise.iter().map(|&p| LineInput {
            qty: Qty::whole(1), free_qty: Qty(0), unit_price: Price::from_paise(p),
            price_includes_tax: false, discount: Discount::None, rate: RateBp(0),
        }).collect();
        let c = calculate(&InvoiceInput {
            lines, charges: vec![], discount: Discount::Amount(discount),
            supply: Supply::InterState, round_to_rupee: false,
        }).unwrap();
        prop_assert_eq!(c.lines.iter().map(|l| l.invoice_discount).sum::<i64>(), discount);
        prop_assert!(c.lines.iter().all(|l| l.tax.taxable >= 0));
        prop_assert_eq!(c.payable, sum - discount);
    }

    #[test]
    fn any_split_of_a_return_adds_up(
        taxable in 0i64..10_000_000, tax in 0i64..1_000_000, ro in -50i64..=50,
        cuts in prop::collection::vec(1i64..5_000, 1..12),
    ) {
        let original = Returned {
            qty: Qty(cuts.iter().sum()),
            tax: Tax { taxable, cgst: tax, sgst: tax, igst: 0 },
            round_off: ro,
        };
        let mut done = Returned::default();
        for q in cuts {
            let p = return_part(&original, &done, Qty(q)).unwrap();
            prop_assert!(p.tax.taxable >= 0 && p.tax.cgst >= 0);
            done.add(&p);
        }
        prop_assert_eq!(done, original);
    }
}

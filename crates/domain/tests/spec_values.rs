//! SPEC section 5, test values V1 to V6. These must pass exactly.
use bos_domain::returns::{Returned, return_part};
use bos_domain::*;

fn line(qty: i64, rupees: i64, rate: i64, incl: bool) -> LineInput {
    LineInput {
        qty: Qty::whole(qty),
        free_qty: Qty(0),
        unit_price: Price::from_paise(rupees * 100),
        price_includes_tax: incl,
        discount: Discount::None,
        rate: RateBp(rate),
    }
}

fn invoice(lines: Vec<LineInput>, supply: Supply) -> InvoiceInput {
    InvoiceInput {
        lines,
        charges: vec![],
        discount: Discount::None,
        supply,
        round_to_rupee: true,
    }
}

fn v1() -> InvoiceCalc {
    let mut l = line(3, 199, 500, false);
    l.discount = Discount::Percent(RateBp(1000));
    calculate(&invoice(vec![l], Supply::IntraState)).unwrap()
}

#[test]
fn v1_same_state_with_discount() {
    let c = v1();
    assert_eq!(
        c.sum,
        Tax {
            taxable: 53730,
            cgst: 1343,
            sgst: 1343,
            igst: 0
        }
    );
    assert_eq!((c.total, c.round_off, c.payable), (56416, -16, 56400));
}

#[test]
fn v2_other_state_inclusive() {
    let c = calculate(&invoice(vec![line(1, 525, 500, true)], Supply::InterState)).unwrap();
    assert_eq!(
        c.sum,
        Tax {
            taxable: 50000,
            cgst: 0,
            sgst: 0,
            igst: 2500
        }
    );
}

#[test]
fn v3_same_state_inclusive() {
    let c = calculate(&invoice(vec![line(1, 999, 1800, true)], Supply::IntraState)).unwrap();
    assert_eq!(
        c.sum,
        Tax {
            taxable: 84661,
            cgst: 7619,
            sgst: 7619,
            igst: 0
        }
    );
    assert_eq!((c.total, c.round_off, c.payable), (99899, 1, 99900));
}

#[test]
fn v4_two_rates_with_invoice_discount() {
    let mut inv = invoice(
        vec![line(1, 1000, 500, false), line(1, 500, 1800, false)],
        Supply::InterState,
    );
    inv.discount = Discount::Amount(10000);
    let c = calculate(&inv).unwrap();
    assert_eq!(
        (c.lines[0].invoice_discount, c.lines[1].invoice_discount),
        (6667, 3333)
    );
    assert_eq!((c.lines[0].tax.igst, c.lines[1].tax.igst), (4667, 8400));
    assert_eq!((c.total, c.round_off, c.payable), (153067, 33, 153100));
}

#[test]
fn v5_buy_ten_get_one_free() {
    let mut l = line(10, 100, 500, false);
    l.free_qty = Qty::whole(1);
    let c = calculate(&invoice(vec![l], Supply::IntraState)).unwrap();
    assert_eq!(c.lines[0].stock_qty, Qty::whole(11));
    assert_eq!(c.sum.taxable, 100000);
}

#[test]
fn v6_return_one_piece_at_a_time() {
    let c = v1();
    let original = Returned {
        qty: Qty::whole(3),
        tax: c.lines[0].tax,
        round_off: c.round_off,
    };
    let mut done = Returned::default();
    let mut cgst = vec![];
    for _ in 0..3 {
        let part = return_part(&original, &done, Qty::whole(1)).unwrap();
        cgst.push(part.tax.cgst);
        done.add(&part);
    }
    assert_eq!(cgst, [448, 448, 447]);
    assert_eq!(done, original);
    assert_eq!(done.payable(), 56400);
    assert!(return_part(&original, &done, Qty(1)).is_err());
}

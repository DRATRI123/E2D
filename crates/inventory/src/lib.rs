//! Moving weighted-average stock value.
use bos_domain::{Paise, Price, Qty, amount, proportion};

/// Quantity and value on hand. Both are negative when goods were sold before being entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Balance {
    pub qty: Qty,
    pub value: Paise,
}

/// Effect of goods coming in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub after: Balance,
    /// Change of the stock value. Together with `cost_correction` it equals the money spent.
    pub stock_value: Paise,
    /// Real cost minus the assumed cost of goods that were already sold.
    pub cost_correction: Paise,
}

impl Balance {
    /// Takes goods out and returns the new balance with the cost of what left.
    /// `fallback` prices the part that was not in stock.
    pub fn issue(self, qty: Qty, fallback: Price) -> (Balance, Paise) {
        let covered = qty.0.min(self.qty.0).max(0);
        let from_stock = if covered > 0 {
            proportion(self.value, covered, self.qty.0)
        } else {
            0
        };
        let cost = from_stock + amount(Qty(qty.0 - covered), fallback);
        (
            Balance {
                qty: Qty(self.qty.0 - qty.0),
                value: self.value - cost,
            },
            cost,
        )
    }

    /// Brings goods in at a known total cost.
    pub fn receive(self, qty: Qty, cost: Paise) -> Receipt {
        let short = (-self.qty.0).max(0);
        let covered = qty.0.min(short);
        // Value that the covered shortage was carried at, and what it really cost.
        let assumed = if covered > 0 {
            proportion(-self.value, covered, short)
        } else {
            0
        };
        let real = if covered > 0 {
            proportion(cost, covered, qty.0)
        } else {
            0
        };
        let stock_value = cost - real + assumed;
        Receipt {
            after: Balance {
                qty: Qty(self.qty.0 + qty.0),
                value: self.value + stock_value,
            },
            stock_value,
            cost_correction: real - assumed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn average_and_last_piece() {
        let b = Balance::default().receive(Qty::whole(3), 1000).after;
        let (b, c1) = b.issue(Qty::whole(1), Price(0));
        let (b, c2) = b.issue(Qty::whole(1), Price(0));
        let (b, c3) = b.issue(Qty::whole(1), Price(0));
        assert_eq!((c1, c2, c3), (333, 334, 333));
        assert_eq!(b, Balance::default());
    }

    #[test]
    fn sold_before_entered() {
        // Sold 5 at an assumed ₹10, then bought 8 for ₹96 (₹12 each).
        let (b, cost) = Balance::default().issue(Qty::whole(5), Price::from_paise(1000));
        assert_eq!((b.value, cost), (-5000, 5000));
        let r = b.receive(Qty::whole(8), 9600);
        assert_eq!(
            r.after,
            Balance {
                qty: Qty::whole(3),
                value: 3600
            }
        );
        assert_eq!((r.stock_value, r.cost_correction), (8600, 1000));
    }

    proptest! {
        #[test]
        fn value_always_explained(moves in prop::collection::vec((any::<bool>(), 1i64..9000, 0i64..90000), 1..60)) {
            let (mut b, mut ledger) = (Balance::default(), 0);
            for (incoming, q, v) in moves {
                if incoming {
                    let r = b.receive(Qty(q), v);
                    prop_assert_eq!(r.stock_value + r.cost_correction, v);
                    ledger += r.stock_value;
                    b = r.after;
                } else {
                    let (after, cost) = b.issue(Qty(q), Price(v));
                    prop_assert!(cost >= 0);
                    ledger -= cost;
                    b = after;
                }
                prop_assert_eq!(b.value, ledger);
                if b.qty.0 == 0 { prop_assert_eq!(b.value, 0); }
                if b.qty.0 > 0 { prop_assert!(b.value >= 0); }
                if b.qty.0 < 0 { prop_assert!(b.value <= 0); }
            }
        }
    }
}

//! Double-entry posting. The rule table below is the only place that says which
//! account an event touches.
use bos_domain::{InvoiceCalc, Paise};
use serde::{Deserialize, Serialize};

/// Protected system accounts. Codes are stored in the database, so never reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Account {
    Cash,
    Bank,
    Upi,
    Card,
    Cheques,
    Receivable,
    Inventory,
    OutputCgst,
    OutputSgst,
    OutputIgst,
    OpeningEquity,
    Sales,
    ChargesIncome,
    CostOfGoods,
    StockAdjustment,
    RoundOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Asset,
    Liability,
    Equity,
    Income,
    Expense,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Asset => "asset",
            Kind::Liability => "liability",
            Kind::Equity => "equity",
            Kind::Income => "income",
            Kind::Expense => "expense",
        }
    }
}

pub const CHART: [(Account, &str, &str, Kind); 16] = [
    (Account::Cash, "1000", "Cash", Kind::Asset),
    (Account::Bank, "1010", "Bank", Kind::Asset),
    (Account::Upi, "1020", "UPI", Kind::Asset),
    (Account::Card, "1030", "Card machine", Kind::Asset),
    (Account::Cheques, "1040", "Cheques in hand", Kind::Asset),
    (
        Account::Receivable,
        "1100",
        "Customers (receivable)",
        Kind::Asset,
    ),
    (Account::Inventory, "1200", "Stock", Kind::Asset),
    (Account::OutputCgst, "2100", "CGST payable", Kind::Liability),
    (Account::OutputSgst, "2110", "SGST payable", Kind::Liability),
    (Account::OutputIgst, "2120", "IGST payable", Kind::Liability),
    (
        Account::OpeningEquity,
        "3000",
        "Opening balance",
        Kind::Equity,
    ),
    (Account::Sales, "4000", "Sales", Kind::Income),
    (
        Account::ChargesIncome,
        "4010",
        "Shipping and packing charges",
        Kind::Income,
    ),
    (
        Account::CostOfGoods,
        "5000",
        "Cost of goods sold",
        Kind::Expense,
    ),
    (
        Account::StockAdjustment,
        "5010",
        "Stock adjustment",
        Kind::Expense,
    ),
    (Account::RoundOff, "5900", "Round-off", Kind::Expense),
];

impl Account {
    pub fn code(self) -> &'static str {
        CHART
            .iter()
            .find(|a| a.0 == self)
            .expect("every account is in the chart")
            .1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Dr,
    Cr,
}

/// Amounts that a rule can pick from an invoice.
#[derive(Debug, Clone, Copy)]
enum Pick {
    Payable,
    RoundOff,
    ItemsTaxable,
    ChargesTaxable,
    Cgst,
    Sgst,
    Igst,
}

/// Posting rules for a sale. A negative amount goes to the opposite side.
const SALE: [(Side, Account, Pick); 7] = [
    (Side::Dr, Account::Receivable, Pick::Payable),
    (Side::Cr, Account::Sales, Pick::ItemsTaxable),
    (Side::Cr, Account::ChargesIncome, Pick::ChargesTaxable),
    (Side::Cr, Account::OutputCgst, Pick::Cgst),
    (Side::Cr, Account::OutputSgst, Pick::Sgst),
    (Side::Cr, Account::OutputIgst, Pick::Igst),
    (Side::Cr, Account::RoundOff, Pick::RoundOff),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub account: Account,
    pub debit: Paise,
    pub credit: Paise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("journal does not balance: debit {debit}, credit {credit}")]
pub struct Unbalanced {
    pub debit: Paise,
    pub credit: Paise,
}

/// A journal that is known to balance. Empty when there is nothing to post.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Journal(Vec<Line>);

impl Journal {
    fn build(
        entries: impl IntoIterator<Item = (Side, Account, Paise)>,
    ) -> Result<Self, Unbalanced> {
        let lines: Vec<Line> = entries
            .into_iter()
            .filter(|e| e.2 != 0)
            .map(|(side, account, a)| {
                let debit = (side == Side::Dr) == (a > 0);
                let a = a.abs();
                Line {
                    account,
                    debit: if debit { a } else { 0 },
                    credit: if debit { 0 } else { a },
                }
            })
            .collect();
        let debit = lines.iter().map(|l| l.debit).sum();
        let credit = lines.iter().map(|l| l.credit).sum();
        if debit != credit {
            return Err(Unbalanced { debit, credit });
        }
        Ok(Self(lines))
    }

    pub fn lines(&self) -> &[Line] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub fn sale(c: &InvoiceCalc) -> Result<Journal, Unbalanced> {
    let charges: Paise = c.charges.iter().map(|t| t.taxable).sum();
    Journal::build(SALE.map(|(side, account, pick)| {
        let amount = match pick {
            Pick::Payable => c.payable,
            Pick::RoundOff => c.round_off,
            Pick::ItemsTaxable => c.sum.taxable - charges,
            Pick::ChargesTaxable => charges,
            Pick::Cgst => c.sum.cgst,
            Pick::Sgst => c.sum.sgst,
            Pick::Igst => c.sum.igst,
        };
        (side, account, amount)
    }))
}

/// Moves the cost of sold goods from stock to expense.
pub fn cost_of_sale(cost: Paise) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, Account::CostOfGoods, cost),
        (Side::Cr, Account::Inventory, cost),
    ])
}

pub fn payment_in(into: Account, amount: Paise) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, into, amount),
        (Side::Cr, Account::Receivable, amount),
    ])
}

/// Stock added (or removed, when negative) against `other`. `cost_correction` settles the
/// difference when goods had been sold before they were entered.
pub fn stock_change(
    other: Account,
    stock_value: Paise,
    cost_correction: Paise,
) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, Account::Inventory, stock_value),
        (Side::Dr, Account::CostOfGoods, cost_correction),
        (Side::Cr, other, stock_value + cost_correction),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use bos_domain::*;

    #[test]
    fn v1_posts_as_the_spec_says() {
        let c = calculate(&InvoiceInput {
            lines: vec![LineInput {
                qty: Qty::whole(3),
                free_qty: Qty(0),
                unit_price: Price::from_paise(19_900),
                price_includes_tax: false,
                discount: Discount::Percent(RateBp(1000)),
                rate: RateBp(500),
            }],
            charges: vec![],
            discount: Discount::None,
            supply: Supply::IntraState,
            round_to_rupee: true,
        })
        .unwrap();
        let j = sale(&c).unwrap();
        let find = |a| {
            j.lines()
                .iter()
                .find(|l| l.account == a)
                .map(|l| (l.debit, l.credit))
        };
        assert_eq!(find(Account::Receivable), Some((56_400, 0)));
        assert_eq!(find(Account::RoundOff), Some((16, 0)));
        assert_eq!(find(Account::Sales), Some((0, 53_730)));
        assert_eq!(find(Account::OutputCgst), Some((0, 1_343)));
        assert_eq!(find(Account::OutputSgst), Some((0, 1_343)));
        assert_eq!(find(Account::OutputIgst), None);
    }

    #[test]
    fn unbalanced_is_refused_and_codes_are_unique() {
        assert!(
            Journal::build([(Side::Dr, Account::Cash, 5), (Side::Cr, Account::Sales, 4)]).is_err()
        );
        let mut codes: Vec<_> = CHART.iter().map(|a| a.1).collect();
        codes.dedup();
        assert_eq!(codes.len(), 16);
        let back = stock_change(Account::StockAdjustment, -500, 0).unwrap();
        assert_eq!(
            back.lines()[0],
            Line {
                account: Account::Inventory,
                debit: 0,
                credit: 500
            }
        );
    }
}

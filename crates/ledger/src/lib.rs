//! Double-entry posting. The rule table below is the only place that says which
//! account an event touches.
use bos_domain::{InvoiceCalc, Paise};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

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
    /// Goods that left on a delivery challan and are not billed yet.
    GoodsOnChallan,
    /// Money from customers that is not used for a bill yet: advances and open credit notes.
    CustomerAdvances,
    OutputCgst,
    OutputSgst,
    OutputIgst,
    OpeningEquity,
    Sales,
    ChargesIncome,
    SalesReturns,
    CostOfGoods,
    StockAdjustment,
    WrittenOff,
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

pub const CHART: [(Account, &str, &str, Kind); 20] = [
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
    (
        Account::GoodsOnChallan,
        "1210",
        "Goods sent on challan",
        Kind::Asset,
    ),
    (
        Account::CustomerAdvances,
        "2000",
        "Customer advances",
        Kind::Liability,
    ),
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
    (Account::SalesReturns, "4020", "Sales returns", Kind::Income),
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
    (
        Account::WrittenOff,
        "5020",
        "Dues written off",
        Kind::Expense,
    ),
    (Account::RoundOff, "5900", "Round-off", Kind::Expense),
];

/// Expense heads every business starts with. The owner can add more.
pub const EXPENSE_HEADS: [(&str, &str); 10] = [
    ("6010", "Rent"),
    ("6020", "Salary and wages"),
    ("6030", "Electricity"),
    ("6040", "Transport"),
    ("6050", "Packing material"),
    ("6060", "Repairs"),
    ("6070", "Advertising"),
    ("6080", "Tea and office"),
    ("6090", "Bank and payment charges"),
    ("6100", "Other expense"),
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

/// Amounts that a rule can pick from a document.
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

/// Posting rules for a credit note. The money first waits as the customer's credit;
/// `settle` then uses it for a bill.
const CREDIT_NOTE: [(Side, Account, Pick); 7] = [
    (Side::Cr, Account::CustomerAdvances, Pick::Payable),
    (Side::Dr, Account::SalesReturns, Pick::ItemsTaxable),
    (Side::Dr, Account::ChargesIncome, Pick::ChargesTaxable),
    (Side::Dr, Account::OutputCgst, Pick::Cgst),
    (Side::Dr, Account::OutputSgst, Pick::Sgst),
    (Side::Dr, Account::OutputIgst, Pick::Igst),
    (Side::Dr, Account::RoundOff, Pick::RoundOff),
];

/// Totals of one document. `items` and `charges` are taxable values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Amounts {
    pub items: Paise,
    pub charges: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
    pub round_off: Paise,
    pub payable: Paise,
}

impl From<&InvoiceCalc> for Amounts {
    fn from(c: &InvoiceCalc) -> Self {
        let charges: Paise = c.charges.iter().map(|t| t.taxable).sum();
        Self {
            items: c.sum.taxable - charges,
            charges,
            cgst: c.sum.cgst,
            sgst: c.sum.sgst,
            igst: c.sum.igst,
            round_off: c.round_off,
            payable: c.payable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Code in the chart of accounts.
    pub code: Cow<'static, str>,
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

impl From<Account> for Cow<'static, str> {
    fn from(a: Account) -> Self {
        a.code().into()
    }
}

impl Journal {
    fn build<A: Into<Cow<'static, str>>>(
        entries: impl IntoIterator<Item = (Side, A, Paise)>,
    ) -> Result<Self, Unbalanced> {
        let lines: Vec<Line> = entries
            .into_iter()
            .filter(|e| e.2 != 0)
            .map(|(side, code, a)| {
                let debit = (side == Side::Dr) == (a > 0);
                let a = a.abs();
                Line {
                    code: code.into(),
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

fn by_rules(rules: [(Side, Account, Pick); 7], c: &Amounts) -> Result<Journal, Unbalanced> {
    Journal::build(rules.map(|(side, account, pick)| {
        let amount = match pick {
            Pick::Payable => c.payable,
            Pick::RoundOff => c.round_off,
            Pick::ItemsTaxable => c.items,
            Pick::ChargesTaxable => c.charges,
            Pick::Cgst => c.cgst,
            Pick::Sgst => c.sgst,
            Pick::Igst => c.igst,
        };
        (side, account, amount)
    }))
}

pub fn sale(c: &Amounts) -> Result<Journal, Unbalanced> {
    by_rules(SALE, c)
}

pub fn credit_note(c: &Amounts) -> Result<Journal, Unbalanced> {
    by_rules(CREDIT_NOTE, c)
}

/// Moves an amount from one account to another. A negative amount goes back.
pub fn transfer(debit: Account, credit: Account, amount: Paise) -> Result<Journal, Unbalanced> {
    Journal::build([(Side::Dr, debit, amount), (Side::Cr, credit, amount)])
}

/// The same for accounts known only by code, such as an expense head of the owner.
pub fn transfer_codes(debit: &str, credit: &str, amount: Paise) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, debit.to_string(), amount),
        (Side::Cr, credit.to_string(), amount),
    ])
}

/// Moves the cost of sold goods from stock to expense.
pub fn cost_of_sale(cost: Paise) -> Result<Journal, Unbalanced> {
    transfer(Account::CostOfGoods, Account::Inventory, cost)
}

/// Money received: `for_bills` lowers dues, the rest waits as an advance.
pub fn payment_in(into: Account, amount: Paise, for_bills: Paise) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, into, amount),
        (Side::Cr, Account::Receivable, for_bills),
        (Side::Cr, Account::CustomerAdvances, amount - for_bills),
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
        let j = sale(&(&c).into()).unwrap();
        let find = |a: Account| {
            j.lines()
                .iter()
                .find(|l| l.code == a.code())
                .map(|l| (l.debit, l.credit))
        };
        assert_eq!(find(Account::Receivable), Some((56_400, 0)));
        assert_eq!(find(Account::RoundOff), Some((16, 0)));
        assert_eq!(find(Account::Sales), Some((0, 53_730)));
        assert_eq!(find(Account::OutputCgst), Some((0, 1_343)));
        assert_eq!(find(Account::OutputSgst), Some((0, 1_343)));
        assert_eq!(find(Account::OutputIgst), None);
        // A full return is the mirror image, with the money kept as the customer's credit.
        let r = credit_note(&(&c).into()).unwrap();
        let back = |a: Account| r.lines().iter().find(|l| l.code == a.code()).unwrap();
        assert_eq!(back(Account::CustomerAdvances).credit, 56_400);
        assert_eq!(back(Account::SalesReturns).debit, 53_730);
        assert_eq!(back(Account::OutputCgst).debit, 1_343);
        assert_eq!(back(Account::RoundOff).credit, 16);
    }

    #[test]
    fn unbalanced_is_refused_and_codes_are_unique() {
        assert!(
            Journal::build([(Side::Dr, Account::Cash, 5), (Side::Cr, Account::Sales, 4)]).is_err()
        );
        let mut codes: Vec<_> = CHART.iter().map(|a| a.1).collect();
        codes.extend(EXPENSE_HEADS.iter().map(|e| e.0));
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), 30);
        let back = stock_change(Account::StockAdjustment, -500, 0).unwrap();
        assert_eq!(
            back.lines()[0],
            Line {
                code: Account::Inventory.into(),
                debit: 0,
                credit: 500
            }
        );
    }
}

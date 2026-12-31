//! Double-entry posting. The rule table below is the only place that says which
//! account an event touches.
use bos_domain::{InvoiceCalc, Paise, Tax};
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
    /// Goods between two warehouses.
    GoodsMoving,
    /// Money paid to suppliers that is not used for a bill yet, and open returns.
    SupplierAdvances,
    InputCgst,
    InputSgst,
    InputIgst,
    /// Unpaid bills of suppliers.
    Payable,
    /// Goods that arrived before their bill.
    GoodsReceived,
    /// GST that this business pays itself on purchases.
    ReverseCgst,
    ReverseSgst,
    ReverseIgst,
    /// Money from customers that is not used for a bill yet: advances and open credit notes.
    CustomerAdvances,
    OutputCgst,
    OutputSgst,
    OutputIgst,
    OpeningEquity,
    EarlierProfit,
    Sales,
    ChargesIncome,
    SalesReturns,
    CostOfGoods,
    StockAdjustment,
    WrittenOff,
    /// Difference between what goods cost in stock and what a later bill or return says.
    PriceDifference,
    /// Bought goods and services that are not kept in stock.
    OtherPurchases,
    /// Damaged, expired, given as sample or used in the shop.
    StockLoss,
    /// Till counted with more or less cash than expected.
    CashDifference,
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

pub const CHART: [(Account, &str, &str, Kind); 35] = [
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
        Account::GoodsMoving,
        "1220",
        "Goods on the way",
        Kind::Asset,
    ),
    (
        Account::SupplierAdvances,
        "1300",
        "Paid ahead to suppliers",
        Kind::Asset,
    ),
    (Account::InputCgst, "1400", "CGST credit", Kind::Asset),
    (Account::InputSgst, "1410", "SGST credit", Kind::Asset),
    (Account::InputIgst, "1420", "IGST credit", Kind::Asset),
    (
        Account::CustomerAdvances,
        "2000",
        "Customer advances",
        Kind::Liability,
    ),
    (
        Account::Payable,
        "2010",
        "Suppliers (payable)",
        Kind::Liability,
    ),
    (
        Account::GoodsReceived,
        "2020",
        "Goods received, bill to come",
        Kind::Liability,
    ),
    (Account::OutputCgst, "2100", "CGST payable", Kind::Liability),
    (Account::OutputSgst, "2110", "SGST payable", Kind::Liability),
    (Account::OutputIgst, "2120", "IGST payable", Kind::Liability),
    (
        Account::ReverseCgst,
        "2130",
        "CGST on reverse charge",
        Kind::Liability,
    ),
    (
        Account::ReverseSgst,
        "2140",
        "SGST on reverse charge",
        Kind::Liability,
    ),
    (
        Account::ReverseIgst,
        "2150",
        "IGST on reverse charge",
        Kind::Liability,
    ),
    (
        Account::OpeningEquity,
        "3000",
        "Opening balance",
        Kind::Equity,
    ),
    (
        Account::EarlierProfit,
        "3100",
        "Profit of earlier years",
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
    (
        Account::PriceDifference,
        "5030",
        "Purchase price difference",
        Kind::Expense,
    ),
    (
        Account::OtherPurchases,
        "5040",
        "Purchases not kept in stock",
        Kind::Expense,
    ),
    (
        Account::StockLoss,
        "5050",
        "Damaged, expired and own use",
        Kind::Expense,
    ),
    (
        Account::CashDifference,
        "5060",
        "Cash difference",
        Kind::Expense,
    ),
    (Account::RoundOff, "5900", "Round-off", Kind::Expense),
];

/// Accounts for entries by hand. The owner can add more of every kind.
pub const BOOK_HEADS: [(&str, &str, Kind); 7] = [
    ("1600", "Furniture and equipment", Kind::Asset),
    ("1700", "Deposits given", Kind::Asset),
    ("2500", "Loans taken", Kind::Liability),
    ("3010", "Owner's capital", Kind::Equity),
    ("3020", "Taken by the owner", Kind::Equity),
    ("4100", "Other income", Kind::Income),
    ("4110", "Interest received", Kind::Income),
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

/// What a purchase bill or a purchase return is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bought {
    /// Value of goods for stock, with their part of freight and of tax that cannot be claimed.
    pub goods: Paise,
    /// The same for things that are not kept in stock.
    pub other: Paise,
    /// GST that can be claimed.
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
    pub round_off: Paise,
    pub payable: Paise,
}

/// The bill of a supplier. Its goods come out of `GoodsReceived`, where the receipt put them.
pub fn purchase(b: &Bought) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Cr, Account::Payable, b.payable),
        (Side::Dr, Account::GoodsReceived, b.goods),
        (Side::Dr, Account::OtherPurchases, b.other),
        (Side::Dr, Account::InputCgst, b.cgst),
        (Side::Dr, Account::InputSgst, b.sgst),
        (Side::Dr, Account::InputIgst, b.igst),
        (Side::Dr, Account::RoundOff, b.round_off),
    ])
}

/// Goods or money back from a supplier. The goods leave stock at their own cost in a second
/// entry, so what is left in `PriceDifference` is the gain or loss.
pub fn purchase_return(b: &Bought) -> Result<Journal, Unbalanced> {
    Journal::build([
        (Side::Dr, Account::SupplierAdvances, b.payable),
        (Side::Cr, Account::PriceDifference, b.goods),
        (Side::Cr, Account::OtherPurchases, b.other),
        (Side::Cr, Account::InputCgst, b.cgst),
        (Side::Cr, Account::InputSgst, b.sgst),
        (Side::Cr, Account::InputIgst, b.igst),
        (Side::Cr, Account::RoundOff, b.round_off),
    ])
}

/// GST under reverse charge: owed to the government, and claimed when `claim` is true.
pub fn reverse_charge(t: &Tax, claim: bool) -> Result<Journal, Unbalanced> {
    let own = |a| if claim { a } else { Account::OtherPurchases };
    Journal::build([
        (Side::Dr, own(Account::InputCgst), t.cgst),
        (Side::Dr, own(Account::InputSgst), t.sgst),
        (Side::Dr, own(Account::InputIgst), t.igst),
        (Side::Cr, Account::ReverseCgst, t.cgst),
        (Side::Cr, Account::ReverseSgst, t.sgst),
        (Side::Cr, Account::ReverseIgst, t.igst),
    ])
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
pub fn payment_in(into: &str, amount: Paise, for_bills: Paise) -> Result<Journal, Unbalanced> {
    let code = |a: Account| a.code().to_string();
    Journal::build([
        (Side::Dr, into.to_string(), amount),
        (Side::Cr, code(Account::Receivable), for_bills),
        (
            Side::Cr,
            code(Account::CustomerAdvances),
            amount - for_bills,
        ),
    ])
}

/// Money paid to a supplier: the mirror image of `payment_in`.
pub fn payment_out(from: &str, amount: Paise, for_bills: Paise) -> Result<Journal, Unbalanced> {
    let code = |a: Account| a.code().to_string();
    Journal::build([
        (Side::Cr, from.to_string(), amount),
        (Side::Dr, code(Account::Payable), for_bills),
        (
            Side::Dr,
            code(Account::SupplierAdvances),
            amount - for_bills,
        ),
    ])
}

/// An entry made by hand: account code with debit (above zero) or credit (below zero).
pub fn by_hand(lines: &[(String, Paise)]) -> Result<Journal, Unbalanced> {
    Journal::build(lines.iter().map(|(code, a)| (Side::Dr, code.clone(), *a)))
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
        codes.extend(BOOK_HEADS.iter().map(|e| e.0));
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), 52);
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

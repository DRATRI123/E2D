//! Invoice arithmetic in the exact order fixed by SPEC section 5.
use crate::money::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Discount {
    #[default]
    None,
    Amount(Paise),
    Percent(RateBp),
}

/// Which taxes apply. `Untaxed` is a bill of supply (composition, unregistered, exempt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Supply {
    IntraState,
    InterState,
    Untaxed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineInput {
    pub qty: Qty,
    #[serde(default)]
    pub free_qty: Qty,
    pub unit_price: Price,
    pub price_includes_tax: bool,
    #[serde(default)]
    pub discount: Discount,
    pub rate: RateBp,
}

/// Shipping, packing and similar, each with its own tax treatment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeInput {
    pub amount: Paise,
    pub includes_tax: bool,
    pub rate: RateBp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceInput {
    pub lines: Vec<LineInput>,
    #[serde(default)]
    pub charges: Vec<ChargeInput>,
    #[serde(default)]
    pub discount: Discount,
    pub supply: Supply,
    pub round_to_rupee: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tax {
    pub taxable: Paise,
    pub cgst: Paise,
    pub sgst: Paise,
    pub igst: Paise,
}

impl Tax {
    pub fn tax(&self) -> Paise {
        self.cgst + self.sgst + self.igst
    }
    pub fn total(&self) -> Paise {
        self.taxable + self.tax()
    }
    fn add(&mut self, o: &Tax) {
        self.taxable += o.taxable;
        self.cgst += o.cgst;
        self.sgst += o.sgst;
        self.igst += o.igst;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCalc {
    pub gross: Paise,
    pub line_discount: Paise,
    pub invoice_discount: Paise,
    /// Billed plus free quantity: what leaves the shelf.
    pub stock_qty: Qty,
    pub tax: Tax,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceCalc {
    pub lines: Vec<LineCalc>,
    pub charges: Vec<Tax>,
    /// Sum of lines and charges.
    pub sum: Tax,
    pub discount_total: Paise,
    pub total: Paise,
    pub round_off: Paise,
    pub payable: Paise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CalcError {
    #[error("the bill has no items")]
    Empty,
    #[error("line {0}: quantity must be more than zero")]
    BadQuantity(usize),
    #[error("line {0}: price is not valid")]
    BadPrice(usize),
    #[error("line {0}: discount is more than the amount")]
    LineDiscountTooLarge(usize),
    #[error("line {0}: tax rate is not valid")]
    BadRate(usize),
    #[error("bill discount is more than the amount")]
    InvoiceDiscountTooLarge,
    #[error("charge {0} is not valid")]
    BadCharge(usize),
    #[error("amount is too large")]
    TooLarge,
}

fn discount_on(value: Paise, d: Discount) -> Option<Paise> {
    match d {
        Discount::None => Some(0),
        Discount::Amount(a) => (0..=value).contains(&a).then_some(a),
        Discount::Percent(RateBp(p)) => (0..=10_000)
            .contains(&p)
            .then(|| proportion(value, p, 10_000)),
    }
}

/// Splits a price into taxable value and taxes.
fn split_tax(amount: Paise, includes_tax: bool, rate: RateBp, supply: Supply) -> Tax {
    let r = if supply == Supply::Untaxed { 0 } else { rate.0 };
    let taxable = if includes_tax {
        proportion(amount, 10_000, 10_000 + r)
    } else {
        amount
    };
    let (mut cgst, mut igst) = (0, 0);
    match supply {
        // Half the rate each, rounded separately.
        Supply::IntraState => cgst = proportion(taxable, r, 20_000),
        Supply::InterState => igst = proportion(taxable, r, 10_000),
        Supply::Untaxed => {}
    }
    Tax {
        taxable,
        cgst,
        sgst: cgst,
        igst,
    }
}

/// Divides a discount over lines by value; the last line takes the remainder.
///
/// With many tiny lines, separate rounding could give a line more discount than its value.
/// That excess moves to earlier lines, so no line ever becomes negative (ADR 0002).
fn allocate(total: Paise, values: &[Paise]) -> Vec<Paise> {
    let sum: i64 = values.iter().sum();
    let mut left = total;
    let mut out: Vec<Paise> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let share = match (sum, i + 1 == values.len()) {
                (0, _) => 0,
                (_, true) => left,
                _ => proportion(total, v, sum),
            }
            .min(v)
            .min(left);
            left -= share;
            share
        })
        .collect();
    for (share, &v) in out.iter_mut().zip(values).rev() {
        let extra = left.min(v - *share);
        *share += extra;
        left -= extra;
    }
    out
}

pub fn calculate(input: &InvoiceInput) -> Result<InvoiceCalc, CalcError> {
    if input.lines.is_empty() {
        return Err(CalcError::Empty);
    }
    let rate_ok = |r: RateBp| (0..=10_000).contains(&r.0);
    let mut nets = Vec::with_capacity(input.lines.len());
    let mut gross_and_discount = Vec::with_capacity(input.lines.len());
    let mut running = 0i64;
    for (i, l) in input.lines.iter().enumerate() {
        let n = i + 1;
        if !(1..=MAX_QTY).contains(&l.qty.0) || !(0..=MAX_QTY).contains(&l.free_qty.0) {
            return Err(CalcError::BadQuantity(n));
        }
        if !(0..=MAX_PRICE).contains(&l.unit_price.0) {
            return Err(CalcError::BadPrice(n));
        }
        if !rate_ok(l.rate) {
            return Err(CalcError::BadRate(n));
        }
        let gross = amount(l.qty, l.unit_price);
        running = running.checked_add(gross).ok_or(CalcError::TooLarge)?;
        if running > MAX_PAISE {
            return Err(CalcError::TooLarge);
        }
        let d = discount_on(gross, l.discount).ok_or(CalcError::LineDiscountTooLarge(n))?;
        gross_and_discount.push((gross, d));
        nets.push(gross - d);
    }
    let invoice_discount =
        discount_on(nets.iter().sum(), input.discount).ok_or(CalcError::InvoiceDiscountTooLarge)?;
    let shares = allocate(invoice_discount, &nets);

    let mut sum = Tax::default();
    let mut discount_total = 0;
    let mut lines = Vec::with_capacity(input.lines.len());
    for (i, l) in input.lines.iter().enumerate() {
        let (gross, line_discount) = gross_and_discount[i];
        let tax = split_tax(
            nets[i] - shares[i],
            l.price_includes_tax,
            l.rate,
            input.supply,
        );
        sum.add(&tax);
        discount_total += line_discount + shares[i];
        lines.push(LineCalc {
            gross,
            line_discount,
            invoice_discount: shares[i],
            stock_qty: Qty(l.qty.0 + l.free_qty.0),
            tax,
        });
    }
    let mut charges = Vec::with_capacity(input.charges.len());
    for (i, c) in input.charges.iter().enumerate() {
        if !(0..=MAX_PAISE).contains(&c.amount) || !rate_ok(c.rate) {
            return Err(CalcError::BadCharge(i + 1));
        }
        let tax = split_tax(c.amount, c.includes_tax, c.rate, input.supply);
        sum.add(&tax);
        charges.push(tax);
    }
    let total = sum.total();
    if total > MAX_PAISE {
        return Err(CalcError::TooLarge);
    }
    let payable = if input.round_to_rupee {
        div_round(total as i128, 100) * 100
    } else {
        total
    };
    Ok(InvoiceCalc {
        lines,
        charges,
        sum,
        discount_total,
        total,
        round_off: payable - total,
        payable,
    })
}

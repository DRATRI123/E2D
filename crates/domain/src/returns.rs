//! Part returns. Every value comes from the original line, and the last part takes
//! what is left, so all parts together equal the original to the paisa.
use crate::{Paise, Qty, Tax, proportion};
use serde::{Deserialize, Serialize};

/// Amounts of an original line, or of what has been returned from it so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Returned {
    pub qty: Qty,
    pub tax: Tax,
    /// This line's part of the invoice round-off (may be negative).
    pub round_off: Paise,
}

impl Returned {
    pub fn payable(&self) -> Paise {
        self.tax.total() + self.round_off
    }
    pub fn add(&mut self, o: &Returned) {
        self.qty.0 += o.qty.0;
        self.tax.taxable += o.tax.taxable;
        self.tax.cgst += o.tax.cgst;
        self.tax.sgst += o.tax.sgst;
        self.tax.igst += o.tax.igst;
        self.round_off += o.round_off;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReturnError {
    #[error("return quantity must be more than zero")]
    BadQuantity,
    #[error("only {0:?} can still be returned")]
    MoreThanSold(Qty),
}

pub fn return_part(
    original: &Returned,
    already: &Returned,
    qty: Qty,
) -> Result<Returned, ReturnError> {
    let left = original.qty.0 - already.qty.0;
    if qty.0 <= 0 {
        return Err(ReturnError::BadQuantity);
    }
    if qty.0 > left {
        return Err(ReturnError::MoreThanSold(Qty(left)));
    }
    let part = |orig: i64, done: i64| {
        let rest = orig - done;
        if qty.0 == left {
            return rest;
        }
        // Never hand back more than remains, whatever the sign.
        let p = proportion(orig, qty.0, original.qty.0);
        if orig >= 0 { p.min(rest) } else { p.max(rest) }
    };
    Ok(Returned {
        qty,
        tax: Tax {
            taxable: part(original.tax.taxable, already.tax.taxable),
            cgst: part(original.tax.cgst, already.tax.cgst),
            sgst: part(original.tax.sgst, already.tax.sgst),
            igst: part(original.tax.igst, already.tax.igst),
        },
        round_off: part(original.round_off, already.round_off),
    })
}

//! What a bill needs more than the usual rights for: prices below the usual ones, selling what is
//! not there, credit above the limit.
use crate::billing::{BillInput, Prepared};
use crate::db::Action;
use crate::{Result, Store};
use bos_domain::proportion;
use bos_sync::access::Right;

/// Price without tax, so two prices can be compared.
fn without_tax(price: i64, includes_tax: bool, rate_bp: i64) -> i64 {
    if includes_tax {
        proportion(price, 10_000, 10_000 + rate_bp)
    } else {
        price
    }
}

impl Store {
    /// How much less than usual the customer pays, in hundredths of a percent: lower prices, more
    /// free goods and typed discounts together. A coupon of the shop does not count.
    pub(crate) fn price_cut(&self, bill: &BillInput, p: &Prepared) -> Result<i64> {
        let (mut usual, mut cut) = (0i128, 0i128);
        for (i, l) in bill.lines.iter().enumerate() {
            let (prod, rate, calc) = (&p.products[i], p.rates[i], &p.calc.lines[i]);
            let offer = self.offer(&prod.id, &l.unit, l.qty_e3, bill.party_id.as_deref())?;
            let mut fair = without_tax(offer.unit_price_e4, prod.price_includes_tax, rate);
            let mut free = offer.free_qty_e3;
            // What a quotation or order promised was checked when that was made.
            if let Some(from) = &l.source_item_id {
                let sql = "SELECT unit_price_e4,price_includes_tax,rate_bp,free_qty_e3 FROM document_items WHERE id=?1";
                let (price, incl, old_rate, old_free): (i64, bool, i64, i64) =
                    self.conn.query_row(sql, [from], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })?;
                fair = fair.min(without_tax(price, incl, old_rate));
                free = free.max(old_free);
            }
            let asked = without_tax(l.unit_price_e4, l.price_includes_tax, rate);
            let (qty, fair, asked) = (i128::from(l.qty_e3), i128::from(fair), i128::from(asked));
            let more_free = i128::from((l.free_qty_e3 - free).max(0));
            // Prices are in hundredths of a paisa and quantities in thousandths.
            usual += (fair.max(asked) * qty + fair * more_free) / 100_000;
            // Rounding of a price with tax is not a discount.
            let lower = if fair - asked > 100 {
                (fair - asked) * qty
            } else {
                0
            };
            cut += (lower + fair * more_free) / 100_000;
            cut += i128::from(calc.line_discount);
            if p.coupon.is_none() {
                cut += i128::from(calc.invoice_discount);
            }
        }
        Ok(if usual > 0 {
            (cut * 10_000 / usual).clamp(0, 10_000) as i64
        } else {
            0
        })
    }
}

impl Action<'_> {
    pub(crate) fn require_for_bill(
        &self,
        id: &str,
        cut_bp: i64,
        short: bool,
        expired: bool,
        over: i64,
    ) {
        if cut_bp > 0 {
            self.require(Right::ChangePrice, "discount", id, cut_bp);
        }
        if short {
            self.require(Right::SellBelowStock, "stock", id, 0);
        }
        if expired {
            self.require(Right::SellBelowStock, "expired", id, 0);
        }
        if over > 0 {
            self.require(Right::OverCredit, "credit", id, over);
        }
    }
}

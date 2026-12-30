use crate::{Error, Result, db::Action};
use bos_domain::{Paise, Price, Qty, format};
use bos_inventory::{Balance, Receipt};
use rusqlite::{OptionalExtension, params};

/// Where a stock movement comes from.
#[derive(Clone, Copy)]
pub(crate) struct Movement<'a> {
    pub kind: &'a str,
    pub product: &'a str,
    pub document: Option<&'a str>,
    pub reason: &'a str,
}

impl Action<'_> {
    fn balance(&self, product: &str) -> Result<Balance> {
        Ok(self
            .tx
            .prepare_cached("SELECT qty_e3,value_paise FROM stock_balances WHERE warehouse_id=?1 AND product_id=?2")?
            .query_row([&self.ctx.warehouse, product], |r| {
                Ok(Balance { qty: Qty(r.get(0)?), value: r.get(1)? })
            })
            .optional()?
            .unwrap_or_default())
    }

    fn move_stock(&self, m: Movement, before: Balance, after: Balance) -> Result<()> {
        self.tx
            .prepare_cached(
                "INSERT INTO inventory_movements VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            )?
            .execute(params![
                self.id(),
                self.ctx.org,
                self.ctx.warehouse,
                m.product,
                m.kind,
                after.qty.0 - before.qty.0,
                after.value - before.value,
                m.document,
                self.ctx.user,
                self.ctx.device,
                m.reason,
                self.now
            ])?;
        self.tx.prepare_cached(
            "INSERT INTO stock_balances VALUES (?1,?2,?3,?4) ON CONFLICT (warehouse_id,product_id)
             DO UPDATE SET qty_e3=excluded.qty_e3, value_paise=excluded.value_paise",
        )?
        .execute(params![self.ctx.warehouse, m.product, after.qty.0, after.value])?;
        Ok(())
    }

    /// Takes goods out and returns their cost. Refuses to go below zero unless allowed.
    pub fn issue(
        &self,
        m: Movement,
        qty: Qty,
        fallback: Price,
        allow_negative: bool,
        name: &str,
    ) -> Result<Paise> {
        let before = self.balance(m.product)?;
        if qty.0 > before.qty.0 && !allow_negative {
            return Err(Error::NotEnoughStock {
                name: name.to_string(),
                available: format::quantity(before.qty),
            });
        }
        let (after, cost) = before.issue(qty, fallback);
        self.move_stock(m, before, after)?;
        Ok(cost)
    }

    pub fn receive(&self, m: Movement, qty: Qty, cost: Paise) -> Result<Receipt> {
        let before = self.balance(m.product)?;
        let r = before.receive(qty, cost);
        self.move_stock(m, before, r.after)?;
        Ok(r)
    }
}

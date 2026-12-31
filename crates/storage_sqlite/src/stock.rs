//! Every change of stock goes through `issue` or `receive`: they write the movement and keep the
//! summaries (stock, batches, cost layers) equal to it.
use crate::billing::Part;
use crate::catalog::ProductRow;
use crate::db::Action;
use crate::journal::Source;
use crate::{Error, Result};
use bos_domain::{Date, Paise, Price, Qty, format, proportion};
use bos_inventory::{Balance, Receipt};
use bos_ledger::{Account, stock_change};
use bos_sync::fixed_id;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Where a stock movement comes from.
#[derive(Clone, Copy, Default)]
pub(crate) struct Movement<'a> {
    pub kind: &'a str,
    pub product: &'a str,
    pub document: Option<&'a str>,
    pub reason: &'a str,
    /// None is the warehouse this phone works in.
    pub warehouse: Option<&'a str>,
}

/// Part of a quantity that belongs to one batch. None: stock without a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pick {
    pub batch: Option<String>,
    pub qty: i64,
}

/// Batch as it is printed on the pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchInput {
    pub batch_no: String,
    pub made_on: Option<Date>,
    /// Last day on which it may be used.
    pub expires_on: Option<Date>,
    pub mrp_paise: Option<Paise>,
}

/// What the user chose for goods that leave the shelf.
#[derive(Clone, Copy, Default)]
pub(crate) struct Choice<'a> {
    pub batch: Option<&'a str>,
    pub allow_negative: bool,
    pub allow_expired: bool,
}

/// How the cost of sold goods is found. Fixed for a financial year once stock has moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Costing {
    #[default]
    Average,
    /// First in, first out.
    Fifo,
}

/// Quantity in the product's own unit: 3 strips of 10 tablets are 30 tablets.
pub(crate) fn in_base(qty: i64, unit_base: i64) -> i64 {
    if unit_base == 1000 {
        qty
    } else {
        proportion(qty, unit_base, 1000)
    }
}

impl Action<'_> {
    pub(crate) fn place<'a>(&'a self, m: &Movement<'a>) -> &'a str {
        m.warehouse.unwrap_or(&self.ctx.warehouse)
    }

    pub(crate) fn costing(&self) -> Result<Costing> {
        crate::settings::read(&self.tx, &self.ctx.org, "costing")
    }

    pub(crate) fn balance(&self, warehouse: &str, product: &str) -> Result<Balance> {
        Ok(self
            .tx
            .prepare_cached("SELECT qty_e3,value_paise FROM stock_balances WHERE warehouse_id=?1 AND product_id=?2")?
            .query_row([warehouse, product], |r| {
                Ok(Balance { qty: Qty(r.get(0)?), value: r.get(1)? })
            })
            .optional()?
            .unwrap_or_default())
    }

    fn move_stock(
        &self,
        m: &Movement,
        before: Balance,
        after: Balance,
        picks: &[Pick],
    ) -> Result<()> {
        let (qty, value) = (after.qty.0 - before.qty.0, after.value - before.value);
        let place = self.place(m);
        let one = [Pick {
            batch: None,
            qty: qty.abs(),
        }];
        let picks = if picks.is_empty() { &one } else { picks };
        let (mut qty_left, mut value_left) = (qty.abs(), value);
        for p in picks {
            // The last part takes what is left, so all parts together equal the whole.
            let part = if p.qty == qty_left {
                value_left
            } else {
                proportion(value_left, p.qty, qty_left.max(1))
            };
            qty_left -= p.qty;
            value_left -= part;
            let signed = if qty < 0 { -p.qty } else { p.qty };
            self.tx
                .prepare_cached(
                    "INSERT INTO inventory_movements (id,org_id,warehouse_id,product_id,kind,qty_e3,value_paise,
                       document_id,user_id,device_id,reason,created_ms,batch_id)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                )?
                .execute(params![
                    self.id(), self.ctx.org, place, m.product, m.kind, signed, part, m.document,
                    self.ctx.user, self.ctx.device, m.reason, self.now, p.batch
                ])?;
            if let Some(b) = &p.batch {
                self.tx
                    .prepare_cached(
                        "INSERT INTO batch_balances VALUES (?1,?2,?3) ON CONFLICT (warehouse_id,batch_id)
                         DO UPDATE SET qty_e3=qty_e3+excluded.qty_e3",
                    )?
                    .execute(params![place, b, signed])?;
            }
        }
        if qty_left != 0 {
            return Err(Error::Invalid("batch_quantity"));
        }
        self.tx.prepare_cached(
            "INSERT INTO stock_balances VALUES (?1,?2,?3,?4) ON CONFLICT (warehouse_id,product_id)
             DO UPDATE SET qty_e3=excluded.qty_e3, value_paise=excluded.value_paise",
        )?
        .execute(params![place, m.product, after.qty.0, after.value])?;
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
        picks: &[Pick],
    ) -> Result<Paise> {
        let before = self.balance(self.place(&m), m.product)?;
        if qty.0 > before.qty.0 && !allow_negative {
            return Err(Error::NotEnoughStock {
                name: name.to_string(),
                available: format::quantity(before.qty),
            });
        }
        for p in picks.iter().filter(|_| !allow_negative) {
            let Some(b) = &p.batch else { continue };
            let have: i64 = self
                .tx
                .prepare_cached(
                    "SELECT qty_e3 FROM batch_balances WHERE batch_id=?1 AND warehouse_id=?2",
                )?
                .query_row([b, self.place(&m)], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            if p.qty > have {
                return Err(Error::NotEnoughStock {
                    name: name.to_string(),
                    available: format::quantity(Qty(have)),
                });
            }
        }
        let (mut after, mut cost) = before.issue(qty, fallback);
        if self.costing()? == Costing::Fifo {
            let covered = qty.0.min(before.qty.0).max(0);
            let average = if covered > 0 {
                proportion(before.value, covered, before.qty.0)
            } else {
                0
            };
            let real = self.take_layers(self.place(&m), m.product, covered)?;
            cost += real - average;
            after.value -= real - average;
        }
        self.move_stock(&m, before, after, picks)?;
        Ok(cost)
    }

    pub fn receive(&self, m: Movement, qty: Qty, cost: Paise, picks: &[Pick]) -> Result<Receipt> {
        let before = self.balance(self.place(&m), m.product)?;
        let r = before.receive(qty, cost);
        self.move_stock(&m, before, r.after, picks)?;
        if self.costing()? == Costing::Fifo && r.after.qty.0 > 0 {
            let (q, v) = if before.qty.0 >= 0 {
                (qty.0, r.stock_value)
            } else {
                (r.after.qty.0, r.after.value)
            };
            self.add_layer(self.place(&m), m.product, q, v)?;
        }
        Ok(r)
    }

    fn add_layer(&self, warehouse: &str, product: &str, qty: i64, value: Paise) -> Result<()> {
        self.tx
            .prepare_cached("INSERT INTO cost_layers (warehouse_id,product_id,qty_e3,value_paise) VALUES (?1,?2,?3,?4)")?
            .execute(params![warehouse, product, qty, value])?;
        Ok(())
    }

    /// Uses up the oldest receipts and returns what they cost.
    fn take_layers(&self, warehouse: &str, product: &str, qty: i64) -> Result<Paise> {
        let (mut left, mut cost) = (qty, 0);
        while left > 0 {
            let (id, q, v): (i64, i64, i64) = self
                .tx
                .prepare_cached(
                    "SELECT id,qty_e3,value_paise FROM cost_layers WHERE warehouse_id=?1 AND product_id=?2 ORDER BY id LIMIT 1",
                )?
                .query_row([warehouse, product], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let take = left.min(q);
            let part = if take == q { v } else { proportion(v, take, q) };
            if take == q {
                self.tx
                    .execute("DELETE FROM cost_layers WHERE id=?1", [id])?;
            } else {
                self.tx.execute(
                    "UPDATE cost_layers SET qty_e3=?2,value_paise=?3 WHERE id=?1",
                    params![id, q - take, v - part],
                )?;
            }
            left -= take;
            cost += part;
        }
        Ok(cost)
    }

    /// Starts the cost layers again from the stock on hand.
    pub(crate) fn reset_layers(&self) -> Result<()> {
        self.tx.execute("DELETE FROM cost_layers", [])?;
        if self.costing()? == Costing::Fifo {
            self.tx.execute(
                "INSERT INTO cost_layers (warehouse_id,product_id,qty_e3,value_paise)
                 SELECT warehouse_id,product_id,qty_e3,value_paise FROM stock_balances WHERE qty_e3>0",
                [],
            )?;
        }
        Ok(())
    }

    /// Chooses batches: the one the user picked, or the ones that expire first.
    pub(crate) fn choose(
        &self,
        p: &ProductRow,
        warehouse: &str,
        qty: i64,
        c: Choice,
    ) -> Result<Vec<Pick>> {
        if !matches!(p.tracking.as_str(), "batch" | "expiry") {
            return Ok(vec![]);
        }
        let today = self.today.to_string();
        // CROSS JOIN: only the batches of this product are read, not the whole store.
        let mut st = self.tx.prepare_cached(
            "SELECT b.id,v.qty_e3,b.blocked,b.expires_on IS NOT NULL AND b.expires_on<?3,b.batch_no
             FROM batches b CROSS JOIN batch_balances v ON v.batch_id=b.id AND v.warehouse_id=?2
             WHERE b.product_id=?1 AND v.qty_e3>0 ORDER BY b.expires_on IS NULL,b.expires_on,b.rowid",
        )?;
        let rows = st
            .query_map([p.id.as_str(), warehouse, &today], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let short = |available: i64| Error::NotEnoughStock {
            name: p.name.clone(),
            available: format::quantity(Qty(available)),
        };
        if let Some(id) = c.batch {
            let Some((_, have, blocked, expired, no)) = rows.iter().find(|r| r.0 == id) else {
                return Err(short(0));
            };
            if *blocked {
                return Err(Error::BatchBlocked(format!("{} {no}", p.name)));
            }
            if *expired && !c.allow_expired {
                return Err(Error::Expired(format!("{} {no}", p.name)));
            }
            if qty > *have {
                return Err(short(*have));
            }
            return Ok(vec![Pick {
                batch: Some(id.into()),
                qty,
            }]);
        }
        let (mut left, mut picks, mut held) = (qty, vec![], None);
        for (id, have, blocked, expired, no) in &rows {
            if *blocked || (*expired && !c.allow_expired) {
                held = Some((*blocked, no.clone()));
                continue;
            }
            let take = left.min(*have);
            if take > 0 {
                picks.push(Pick {
                    batch: Some(id.clone()),
                    qty: take,
                });
                left -= take;
            }
        }
        if left > 0 {
            let in_batches: i64 = rows.iter().map(|r| r.1).sum();
            let loose = (self.balance(warehouse, &p.id)?.qty.0 - in_batches).max(0);
            if left > loose && !c.allow_negative {
                return Err(match held {
                    Some((true, no)) => Error::BatchBlocked(format!("{} {no}", p.name)),
                    Some((false, no)) => Error::Expired(format!("{} {no}", p.name)),
                    None => short(qty - left + loose),
                });
            }
            picks.push(Pick {
                batch: None,
                qty: left,
            });
        }
        Ok(picks)
    }

    /// Finds or makes a batch. The same number with another expiry date is a typing mistake.
    pub(crate) fn put_batch(&self, p: &ProductRow, b: &BatchInput) -> Result<Option<String>> {
        let no = crate::setup::clean(&b.batch_no).to_uppercase();
        if !matches!(p.tracking.as_str(), "batch" | "expiry") {
            return Ok(None);
        }
        if no.is_empty() {
            return Err(Error::Required("batch_no"));
        }
        if b.mrp_paise.is_some_and(|m| m <= 0) {
            return Err(Error::Invalid("mrp"));
        }
        if let (Some(m), Some(e)) = (b.made_on, b.expires_on)
            && e < m
        {
            return Err(Error::Invalid("expiry"));
        }
        let text = |d: Option<Date>| d.map(|d| d.to_string());
        let old: Option<(String, Option<String>)> = self
            .tx
            .query_row(
                "SELECT id,expires_on FROM batches WHERE product_id=?1 AND batch_no=?2",
                [&p.id, &no],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, expires)) = old {
            if expires.is_some() && b.expires_on.is_some() && expires != text(b.expires_on) {
                return Err(Error::BatchDiffers(format!("{} {no}", p.name)));
            }
            if p.tracking == "expiry" && expires.is_none() && b.expires_on.is_none() {
                return Err(Error::Required("expiry"));
            }
            self.tx.execute(
                "UPDATE batches SET expires_on=coalesce(expires_on,?2),made_on=coalesce(made_on,?3),
                   mrp_paise=coalesce(?4,mrp_paise),updated_ms=?5 WHERE id=?1",
                params![id, text(b.expires_on), text(b.made_on), b.mrp_paise, self.now],
            )?;
            return Ok(Some(id));
        }
        if p.tracking == "expiry" && b.expires_on.is_none() {
            return Err(Error::Required("expiry"));
        }
        let id = fixed_id(&["batch", &p.id, &no]);
        self.tx.execute(
            "INSERT INTO batches (id,org_id,product_id,batch_no,made_on,expires_on,mrp_paise,updated_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, self.ctx.org, p.id, no, text(b.made_on), text(b.expires_on), b.mrp_paise, self.now],
        )?;
        Ok(Some(id))
    }

    /// Batches of an earlier line that later documents did not take yet, up to `qty`.
    pub(crate) fn batches_left(&self, item: &str, relation: &str, qty: i64) -> Result<Vec<Pick>> {
        let mut st = self.tx.prepare_cached(
            "SELECT b.batch_id,b.qty_e3-coalesce((SELECT sum(x.qty_e3) FROM document_links l
                JOIN item_batches x ON x.item_id=l.to_item_id AND x.batch_id=b.batch_id
                JOIN document_items t ON t.id=l.to_item_id JOIN document_status s ON s.document_id=t.document_id
                WHERE l.from_item_id=b.item_id AND l.relation=?2 AND s.cancelled_ms IS NULL),0)
             FROM item_batches b WHERE b.item_id=?1 ORDER BY b.expires_on IS NULL,b.expires_on,(SELECT rowid FROM batches WHERE id=b.batch_id)",
        )?;
        let rows = st
            .query_map([item, relation], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.is_empty() {
            return Ok(vec![]);
        }
        let (mut left, mut picks) = (qty, vec![]);
        for (id, have) in rows {
            let take = left.min(have);
            if take > 0 {
                picks.push(Pick {
                    batch: Some(id),
                    qty: take,
                });
                left -= take;
            }
        }
        if left > 0 {
            picks.push(Pick {
                batch: None,
                qty: left,
            });
        }
        Ok(picks)
    }

    /// Puts goods of an earlier sale back on the shelf at their cost: the product, or the parts of a set.
    /// `qty` is in the unit of the line.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn shelve(
        &self,
        item: &str,
        qty: i64,
        cost: Paise,
        picks: &[Pick],
        m: Movement,
        against: Account,
        source: Source,
    ) -> Result<()> {
        let (product, sold, unit, parts, tracked): (String, i64, i64, String, bool) = self
            .tx
            .query_row(
            "SELECT i.product_id,i.qty_e3+i.free_qty_e3,i.unit_base_e3,i.parts_json,p.track_stock
             FROM document_items i JOIN products p ON p.id=i.product_id WHERE i.id=?1",
            [item],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let back = |m: Movement, qty: i64, cost: Paise, picks: &[Pick]| -> Result<()> {
            let r = self.receive(m, Qty(qty), cost, picks)?;
            self.post(
                &stock_change(against, r.stock_value, r.cost_correction)?,
                source,
            )
        };
        let parts: Vec<Part> = serde_json::from_str(&parts)?;
        if parts.is_empty() {
            return if tracked {
                back(
                    Movement {
                        product: &product,
                        ..m
                    },
                    in_base(qty, unit),
                    cost,
                    picks,
                )
            } else {
                Ok(())
            };
        }
        let (mut cost_left, mut weight) = (cost, parts.iter().map(|p| p.cost).sum::<Paise>());
        for p in &parts {
            let share = if weight == p.cost {
                cost_left
            } else {
                proportion(cost_left, p.cost, weight.max(1))
            };
            cost_left -= share;
            weight -= p.cost;
            let part_qty = proportion(p.qty, qty, sold);
            if part_qty > 0 {
                back(
                    Movement {
                        product: &p.product,
                        ..m
                    },
                    part_qty,
                    share,
                    &[],
                )?;
            }
        }
        Ok(())
    }

    /// Keeps on the document which batches a line used, as they were on that day.
    pub(crate) fn save_picks(&self, item: &str, picks: &[Pick]) -> Result<()> {
        for p in picks {
            if let Some(b) = &p.batch {
                self.tx
                    .prepare_cached(
                        "INSERT INTO item_batches SELECT ?1,b.id,b.batch_no,b.expires_on,b.mrp_paise,?3,p.manufacturer
                         FROM batches b JOIN products p ON p.id=b.product_id WHERE b.id=?2",
                    )?
                    .execute(params![item, b, p.qty])?;
            }
        }
        Ok(())
    }

    /// New pieces with their own numbers.
    pub(crate) fn serials_in(
        &self,
        p: &ProductRow,
        warehouse: &str,
        item: Option<&str>,
        numbers: &[String],
        qty: i64,
    ) -> Result<()> {
        if p.tracking != "serial" {
            return Ok(());
        }
        let numbers = self.serial_numbers(p, numbers, qty)?;
        for no in &numbers {
            let old: Option<(String, Option<String>)> = self.serial(&p.id, no)?;
            let id = match old {
                Some((_, Some(_))) => return Err(Error::AlreadyExists(no.clone())),
                Some((id, None)) => {
                    self.tx.execute(
                        "UPDATE serials SET warehouse_id=?2 WHERE id=?1",
                        [&id, warehouse],
                    )?;
                    id
                }
                None => {
                    let id = fixed_id(&["serial", &p.id, no]);
                    self.tx.execute(
                        "INSERT INTO serials VALUES (?1,?2,?3,?4,?5)",
                        [&id, &self.ctx.org, &p.id, no, warehouse],
                    )?;
                    id
                }
            };
            self.link_serial(item, &id)?;
        }
        Ok(())
    }

    /// Pieces that leave the shelf.
    pub(crate) fn serials_out(
        &self,
        p: &ProductRow,
        warehouse: &str,
        item: Option<&str>,
        numbers: &[String],
        qty: i64,
    ) -> Result<()> {
        if p.tracking != "serial" {
            return Ok(());
        }
        for no in &self.serial_numbers(p, numbers, qty)? {
            match self.serial(&p.id, no)? {
                Some((id, Some(at))) if at == warehouse => {
                    self.tx
                        .execute("UPDATE serials SET warehouse_id=NULL WHERE id=?1", [&id])?;
                    self.link_serial(item, &id)?;
                }
                _ => {
                    return Err(Error::NotEnoughStock {
                        name: format!("{} {no}", p.name),
                        available: "0".into(),
                    });
                }
            }
        }
        Ok(())
    }

    fn serial_numbers(&self, p: &ProductRow, numbers: &[String], qty: i64) -> Result<Vec<String>> {
        let mut out: Vec<String> = numbers
            .iter()
            .map(|n| crate::setup::clean(n).to_uppercase())
            .filter(|n| !n.is_empty())
            .collect();
        out.sort();
        out.dedup();
        if out.len() as i64 * 1000 != qty {
            return Err(Error::SerialsNeeded(p.name.clone()));
        }
        Ok(out)
    }

    fn serial(&self, product: &str, no: &str) -> Result<Option<(String, Option<String>)>> {
        Ok(self
            .tx
            .prepare_cached(
                "SELECT id,warehouse_id FROM serials WHERE product_id=?1 AND serial_no=?2",
            )?
            .query_row([product, no], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    fn link_serial(&self, item: Option<&str>, id: &str) -> Result<()> {
        if let Some(item) = item {
            self.tx
                .execute("INSERT INTO item_serials VALUES (?1,?2)", [item, id])?;
        }
        Ok(())
    }

    /// Serial numbers of the lines of a document go to a warehouse, or leave it.
    pub(crate) fn serials_of_document(
        &self,
        document: &str,
        warehouse: Option<&str>,
    ) -> Result<()> {
        self.tx.execute(
            "UPDATE serials SET warehouse_id=?2 WHERE id IN (SELECT x.serial_id FROM item_serials x
               JOIN document_items i ON i.id=x.item_id WHERE i.document_id=?1)",
            params![document, warehouse],
        )?;
        Ok(())
    }
}

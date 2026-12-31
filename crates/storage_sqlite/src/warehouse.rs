//! Work in the store room: corrections, losses, batches, places, transfers and counting.
use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::{clean, load_context, put_setting};
use crate::stock::{BatchInput, Choice, Movement, Pick};
use crate::{Costing, Error, Result, Store};
use bos_domain::{Date, MAX_QTY, Paise, Price, Qty};
use bos_ledger::{Account, stock_change, transfer};
use rusqlite::{OptionalExtension, params};
use serde_json::json;

/// Why goods leave or enter the shelf without a bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StockReason {
    /// The count was wrong.
    #[default]
    Correction,
    Damage,
    Expiry,
    Sample,
    OwnUse,
    /// Herbs lose weight by drying, cleaning and sorting.
    Drying,
}

impl StockReason {
    fn kind(self) -> &'static str {
        match self {
            Self::Correction => "adjustment",
            Self::Damage => "damage",
            Self::Expiry => "expiry",
            Self::Sample => "sample",
            Self::OwnUse => "own_use",
            Self::Drying => "drying",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StockChange {
    pub product_id: String,
    /// Above zero adds stock. Only a correction can add.
    pub change_e3: i64,
    pub why: StockReason,
    pub reason: String,
    /// Existing batch. For new stock `batch` describes it instead.
    pub batch_id: Option<String>,
    pub batch: BatchInput,
    pub serials: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BatchRow {
    pub id: String,
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub batch_no: String,
    pub made_on: Option<Date>,
    pub expires_on: Option<Date>,
    pub mrp_paise: Option<Paise>,
    pub blocked: bool,
    pub qty_e3: i64,
}

#[derive(Debug, Clone)]
pub struct WarehouseRow {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub stock_value_paise: Paise,
}

#[derive(Debug, Clone, Default)]
pub struct TransferLine {
    pub product_id: String,
    pub batch_id: Option<String>,
    pub qty_e3: i64,
    pub serials: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TransferRow {
    pub id: String,
    pub from_name: String,
    pub to_name: String,
    pub notes: String,
    pub date: Date,
    pub received: bool,
    pub items: Vec<TransferItem>,
}

#[derive(Debug, Clone)]
pub struct TransferItem {
    pub name: String,
    pub batch_no: String,
    pub qty_e3: i64,
}

#[derive(Debug, Clone)]
pub struct CountRow {
    pub id: String,
    pub name: String,
    pub date: Date,
    pub finished: bool,
    pub items: i64,
}

/// One line of a stock count: what the app says and what was counted.
#[derive(Debug, Clone)]
pub struct CountLine {
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub rack: String,
    pub batch_id: String,
    pub batch_no: String,
    pub expected_e3: i64,
    pub counted_e3: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct StockLevel {
    pub product_id: String,
    pub min_e3: i64,
    pub max_e3: Option<i64>,
    pub rack: String,
}

fn date_opt(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Option<Date>> {
    Ok(r.get::<_, Option<String>>(i)?.and_then(|d| d.parse().ok()))
}

const BATCH_ROW: &str =
    "SELECT b.id,p.id,p.name,p.unit,b.batch_no,b.made_on,b.expires_on,b.mrp_paise,b.blocked,
    coalesce(v.qty_e3,0) FROM batches b JOIN products p ON p.id=b.product_id
    LEFT JOIN batch_balances v ON v.batch_id=b.id AND v.warehouse_id=?1";

fn batch_row(r: &rusqlite::Row) -> rusqlite::Result<BatchRow> {
    Ok(BatchRow {
        id: r.get(0)?,
        product_id: r.get(1)?,
        product_name: r.get(2)?,
        unit: r.get(3)?,
        batch_no: r.get(4)?,
        made_on: date_opt(r, 5)?,
        expires_on: date_opt(r, 6)?,
        mrp_paise: r.get(7)?,
        blocked: r.get(8)?,
        qty_e3: r.get(9)?,
    })
}

impl Store {
    /// Corrects stock by hand, without batches.
    pub fn adjust_stock(&mut self, product: &str, change: Qty, reason: &str) -> Result<()> {
        self.change_stock(&StockChange {
            product_id: product.into(),
            change_e3: change.0,
            reason: reason.into(),
            ..Default::default()
        })
    }

    /// Changes stock without a bill. A reason is always needed.
    pub fn change_stock(&mut self, c: &StockChange) -> Result<()> {
        let reason = clean(&c.reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        let bad = c.change_e3 == 0 || c.change_e3.abs() > MAX_QTY;
        if bad || c.change_e3 > 0 && c.why != StockReason::Correction {
            return Err(Error::Invalid("quantity"));
        }
        self.action(|a| {
            a.change_stock(c, &reason)?;
            let after = json!({
                "product_id": c.product_id, "warehouse_id": a.ctx.warehouse, "qty_e3": c.change_e3,
                "batch_id": c.batch_id, "kind": c.why.kind(),
            });
            let change = Change {
                after,
                reason: &reason,
                ..Default::default()
            };
            a.record("stock.adjusted", &c.product_id, change)
        })
    }

    /// Part of the stock that is in expired or stopped batches.
    pub(crate) fn unsellable(&self, p: &crate::ProductRow) -> Result<i64> {
        let c = self.context()?;
        Ok(self
            .conn
            .prepare_cached(
                "SELECT coalesce(sum(v.qty_e3),0) FROM batches b JOIN batch_balances v ON v.batch_id=b.id
                 WHERE b.product_id=?1 AND v.warehouse_id=?2 AND v.qty_e3>0 AND (b.blocked=1 OR b.expires_on<?3)",
            )?
            .query_row([&p.id, &c.warehouse, &self.today().to_string()], |r| r.get(0))?)
    }

    /// Batches of a product in this warehouse, the first to expire on top.
    pub fn batches(&self, product: &str, with_empty: bool) -> Result<Vec<BatchRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(&format!(
            "{BATCH_ROW} WHERE b.product_id=?2 AND (?3 OR coalesce(v.qty_e3,0)<>0)
             ORDER BY b.expires_on IS NULL,b.expires_on,b.rowid"
        ))?;
        let rows = st.query_map(params![c.warehouse, product, with_empty], batch_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Batches in stock that expire within some days, expired ones first.
    pub fn expiring(&self, days: i64) -> Result<Vec<BatchRow>> {
        let c = self.context()?;
        let until = self.today().add_days(days).to_string();
        let mut st = self.conn.prepare_cached(&format!(
            "{BATCH_ROW} WHERE b.org_id=?2 AND b.expires_on<=?3 AND v.qty_e3>0 ORDER BY b.expires_on,p.name LIMIT 1000"
        ))?;
        let rows = st.query_map([&c.warehouse, &c.org, &until], batch_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Corrects a batch or stops its sale. Bills that used it keep what was printed.
    pub fn save_batch(&mut self, id: &str, b: &BatchInput, blocked: bool) -> Result<()> {
        let no = clean(&b.batch_no).to_uppercase();
        if no.is_empty() {
            return Err(Error::Required("batch_no"));
        }
        if b.mrp_paise.is_some_and(|m| m <= 0) {
            return Err(Error::Invalid("mrp"));
        }
        self.action(|a| {
            let before = rows_json(&a.tx, "batches", "id", id)?;
            let product = before[0]["product_id"].as_str().ok_or(Error::NotFound("batch"))?;
            let row = a.product_at(product, &a.ctx.warehouse)?;
            if row.tracking == "expiry" && b.expires_on.is_none() {
                return Err(Error::Required("expiry"));
            }
            let other: Option<String> = a.tx.query_row(
                "SELECT batch_no FROM batches WHERE product_id=?1 AND batch_no=?2 AND id<>?3",
                [product, &no, id], |r| r.get(0)).optional()?;
            if let Some(n) = other {
                return Err(Error::AlreadyExists(n));
            }
            let text = |d: Option<Date>| d.map(|d| d.to_string());
            a.tx.execute(
                "UPDATE batches SET batch_no=?2,made_on=?3,expires_on=?4,mrp_paise=?5,blocked=?6,updated_ms=?7 WHERE id=?1",
                params![id, no, text(b.made_on), text(b.expires_on), b.mrp_paise, blocked, a.now],
            )?;
            let after = rows_json(&a.tx, "batches", "id", id)?;
            a.record("batch.updated", id, Change { before: Some(before), after, reason: "" })
        })
    }

    /// Puts stock that has no batch yet into one, for example after batches were switched on.
    pub fn assign_batch(&mut self, product: &str, qty: i64, batch: &BatchInput) -> Result<()> {
        self.action(|a| {
            let p = a.product_at(product, &a.ctx.warehouse)?;
            let in_batches: i64 = a.tx.query_row(
                "SELECT coalesce(sum(v.qty_e3),0) FROM batches b JOIN batch_balances v ON v.batch_id=b.id
                 WHERE b.product_id=?1 AND v.warehouse_id=?2",
                [product, &a.ctx.warehouse], |r| r.get(0))?;
            if qty <= 0 || qty > p.stock_e3 - in_batches {
                return Err(Error::Invalid("quantity"));
            }
            let to = a.pick_new(&p, batch, qty)?;
            if to.is_empty() {
                return Err(Error::Invalid("tracking"));
            }
            let m = Movement { kind: "batch_change", product, ..Default::default() };
            let cost = a.issue(m, Qty(qty), Price(0), false, &p.name, &[])?;
            a.receive(m, Qty(qty), cost, &to)?;
            let after = json!({ "product_id": product, "batch_id": to[0].batch, "qty_e3": qty });
            a.record("batch.assigned", product, Change { after, ..Default::default() })
        })
    }

    /// Serial numbers of a product that are on the shelf here.
    pub fn serials(&self, product: &str) -> Result<Vec<String>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT serial_no FROM serials WHERE product_id=?1 AND warehouse_id=?2 ORDER BY serial_no",
        )?;
        let rows = st.query_map([product, &c.warehouse], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn costing(&self) -> Result<Costing> {
        crate::settings::read(&self.conn, &self.context()?.org, "costing")
    }

    /// Changes the costing method. It stays as it is once goods have moved in this financial year.
    pub fn set_costing(&mut self, costing: Costing) -> Result<()> {
        if self.costing()? == costing {
            return Ok(());
        }
        let start = self.today().fy_start();
        let offset = self.context()?.tz_offset_min;
        self.action(|a| {
            let moved: bool = a.tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM inventory_movements WHERE created_ms>=?1 AND kind<>'opening')",
                [start.start_ms(offset)], |r| r.get(0))?;
            if moved {
                return Err(Error::CostingLocked);
            }
            a.put_setting("costing", &serde_json::to_value(costing)?)?;
            a.reset_layers()
        })
    }

    // ---------------------------------------------------------------- places

    /// Store rooms of the current place of business.
    pub fn warehouses(&self) -> Result<Vec<WarehouseRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT w.id,w.name,(SELECT coalesce(sum(value_paise),0) FROM stock_balances b WHERE b.warehouse_id=w.id)
             FROM warehouses w WHERE w.branch_id=?1 ORDER BY w.id",
        )?;
        let rows = st.query_map([&c.branch], |r| {
            let id: String = r.get(0)?;
            Ok(WarehouseRow {
                current: id == c.warehouse,
                id,
                name: r.get(1)?,
                stock_value_paise: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a store room, or gives it another name when the id exists.
    pub fn save_warehouse(&mut self, id: &str, name: &str) -> Result<()> {
        let name = clean(name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        self.action(|a| {
            a.tx.execute(
                "INSERT INTO warehouses VALUES (?1,?2,?3,?4) ON CONFLICT (id) DO UPDATE SET name=excluded.name",
                [id, &a.ctx.org, &a.ctx.branch, &name],
            )?;
            let after = rows_json(&a.tx, "warehouses", "id", id)?;
            a.record("warehouse.updated", id, Change { after, ..Default::default() })
        })
    }

    /// From now on this phone sells from and receives into that store room.
    pub fn switch_warehouse(&mut self, id: &str) -> Result<()> {
        if !self.warehouses()?.iter().any(|w| w.id == id) {
            return Err(Error::NotFound("warehouse"));
        }
        put_setting(&self.conn, "warehouse_id", id)?;
        self.ctx = load_context(&self.conn)?;
        Ok(())
    }

    /// Smallest and largest stock and the rack, for the current store room.
    pub fn save_stock_level(&mut self, l: &StockLevel) -> Result<()> {
        if l.min_e3 < 0 || l.max_e3.is_some_and(|m| m <= 0 || m < l.min_e3) {
            return Err(Error::Invalid("quantity"));
        }
        self.action(|a| {
            a.tx.execute(
                "INSERT INTO stock_levels VALUES (?1,?2,?3,?4,?5) ON CONFLICT (warehouse_id,product_id)
                 DO UPDATE SET min_e3=excluded.min_e3,max_e3=excluded.max_e3,rack=excluded.rack",
                params![a.ctx.warehouse, l.product_id, l.min_e3, l.max_e3, clean(&l.rack)],
            )?;
            let after = rows_json(&a.tx, "stock_levels", "product_id", &l.product_id)?;
            a.record("stock_level.updated", &l.product_id, Change { after, ..Default::default() })
        })
    }

    pub fn stock_level(&self, product: &str) -> Result<StockLevel> {
        let c = self.context()?;
        let row = self
            .conn
            .query_row(
                "SELECT min_e3,max_e3,rack FROM stock_levels WHERE warehouse_id=?1 AND product_id=?2",
                [&c.warehouse, product],
                |r| Ok(StockLevel { product_id: product.into(), min_e3: r.get(0)?, max_e3: r.get(1)?, rack: r.get(2)? }),
            )
            .optional()?;
        Ok(row.unwrap_or(StockLevel {
            product_id: product.into(),
            ..Default::default()
        }))
    }

    /// Sends goods to another store room. With `arrived` they are there at once.
    pub fn transfer(
        &mut self,
        id: &str,
        to: &str,
        lines: &[TransferLine],
        notes: &str,
        arrived: bool,
    ) -> Result<()> {
        if lines.is_empty() {
            return Err(Error::Required("items"));
        }
        self.action(|a| {
            let known: bool = a.tx.query_row("SELECT EXISTS (SELECT 1 FROM transfers WHERE id=?1)", [id], |r| r.get(0))?;
            if known {
                return Ok(());
            }
            let from = a.ctx.warehouse.clone();
            // Another branch has its own GST registration: that needs a bill, not a transfer.
            let same: bool = a.tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM warehouses WHERE id=?1 AND branch_id=?2 AND id<>?3)",
                [to, &a.ctx.branch, &from], |r| r.get(0))?;
            if !same {
                return Err(Error::NotFound("warehouse"));
            }
            a.tx.execute(
                "INSERT INTO transfers VALUES (?1,?2,?3,?4,?5,?6,?7,NULL)",
                params![id, a.ctx.org, from, to, clean(notes), a.ctx.user, a.now],
            )?;
            let (mut total, mut n) = (0, 0);
            for l in lines {
                if !(1..=MAX_QTY).contains(&l.qty_e3) {
                    return Err(Error::Invalid("quantity"));
                }
                let p = a.product_at(&l.product_id, &from)?;
                if !p.track_stock {
                    return Err(Error::Invalid("quantity"));
                }
                // Expired goods may be moved, for example to a place for returns.
                let choice = Choice { batch: l.batch_id.as_deref(), allow_expired: true, ..Default::default() };
                let picks = a.choose(&p, &from, l.qty_e3, choice)?;
                let all = [Pick { batch: None, qty: l.qty_e3 }];
                for pick in if picks.is_empty() { &all[..] } else { &picks } {
                    let m = Movement { kind: "transfer_out", product: &p.id, ..Default::default() };
                    let cost = a.issue(m, Qty(pick.qty), Price(p.purchase_price_e4), false, &p.name, std::slice::from_ref(pick))?;
                    n += 1;
                    total += cost;
                    a.tx.execute(
                        "INSERT INTO transfer_items VALUES (?1,?2,?3,?4,?5,?6)",
                        params![id, n, p.id, pick.batch, pick.qty, cost],
                    )?;
                }
                a.serials_out(&p, &from, None, &l.serials, l.qty_e3)?;
                // They arrive with the goods; until then no store room has them.
                for no in &l.serials {
                    a.tx.execute(
                        "UPDATE serials SET warehouse_id=CASE WHEN ?3 THEN ?4 END WHERE product_id=?1 AND serial_no=?2",
                        params![p.id, clean(no).to_uppercase(), arrived, to],
                    )?;
                }
                if !l.serials.is_empty() && !arrived {
                    return Err(Error::TransferSerials);
                }
            }
            a.post(&transfer(Account::GoodsMoving, Account::Inventory, total)?, source(id))?;
            a.record_transfer("transfer.sent", id)?;
            if arrived { a.arrive(id) } else { Ok(()) }
        })
    }

    /// Goods of a transfer have arrived.
    pub fn receive_transfer(&mut self, id: &str) -> Result<()> {
        self.action(|a| a.arrive(id))
    }

    pub fn transfers(&self, limit: u32) -> Result<Vec<TransferRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT t.id,f.name,g.name,t.notes,t.sent_ms,t.received_ms IS NOT NULL FROM transfers t
             JOIN warehouses f ON f.id=t.from_warehouse_id JOIN warehouses g ON g.id=t.to_warehouse_id
             WHERE t.org_id=?1 ORDER BY t.id DESC LIMIT ?2",
        )?;
        let mut rows = st
            .query_map(params![c.org, limit], |r| {
                Ok(TransferRow {
                    id: r.get(0)?,
                    from_name: r.get(1)?,
                    to_name: r.get(2)?,
                    notes: r.get(3)?,
                    date: Date::from_utc_ms(r.get(4)?, c.tz_offset_min),
                    received: r.get(5)?,
                    items: vec![],
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut st = self.conn.prepare_cached(
            "SELECT p.name,coalesce(b.batch_no,''),i.qty_e3 FROM transfer_items i JOIN products p ON p.id=i.product_id
             LEFT JOIN batches b ON b.id=i.batch_id WHERE i.transfer_id=?1 ORDER BY i.line_no",
        )?;
        for t in &mut rows {
            let items = st.query_map([&t.id], |r| {
                Ok(TransferItem {
                    name: r.get(0)?,
                    batch_no: r.get(1)?,
                    qty_e3: r.get(2)?,
                })
            })?;
            t.items = items.collect::<rusqlite::Result<_>>()?;
        }
        Ok(rows)
    }

    // ---------------------------------------------------------------- counting

    /// Starts a stock count of the current store room. Selling can go on.
    pub fn start_count(&mut self, id: &str, name: &str) -> Result<()> {
        self.action(|a| {
            a.tx.execute(
                "INSERT INTO stock_counts VALUES (?1,?2,?3,?4,?5,NULL) ON CONFLICT (id) DO NOTHING",
                params![id, a.ctx.org, a.ctx.warehouse, clean(name), a.now],
            )?;
            let after = rows_json(&a.tx, "stock_counts", "id", id)?;
            a.record(
                "stock_count.started",
                id,
                Change {
                    after,
                    ..Default::default()
                },
            )
        })
    }

    pub fn counts(&self) -> Result<Vec<CountRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT id,name,started_ms,finished_ms IS NOT NULL,(SELECT count(*) FROM stock_count_items i WHERE i.count_id=c.id)
             FROM stock_counts c WHERE org_id=?1 AND warehouse_id=?2 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = st.query_map([&c.org, &c.warehouse], |r| {
            Ok(CountRow {
                id: r.get(0)?,
                name: r.get(1)?,
                date: Date::from_utc_ms(r.get(2)?, c.tz_offset_min),
                finished: r.get(3)?,
                items: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The counting sheet: every product with stock, and everything counted so far.
    pub fn count_lines(&self, id: &str) -> Result<Vec<CountLine>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "WITH have AS (
               SELECT b.product_id p,v.batch_id b,v.qty_e3 q FROM batch_balances v JOIN batches b ON b.id=v.batch_id
                 WHERE v.warehouse_id=?2 AND v.qty_e3<>0
               UNION ALL
               SELECT s.product_id,'',s.qty_e3-coalesce((SELECT sum(v.qty_e3) FROM batch_balances v
                   JOIN batches b ON b.id=v.batch_id WHERE v.warehouse_id=?2 AND b.product_id=s.product_id),0)
                 FROM stock_balances s WHERE s.warehouse_id=?2
             ), lines AS (
               SELECT p,b FROM have WHERE q<>0 UNION SELECT product_id,batch_id FROM stock_count_items WHERE count_id=?1
             )
             SELECT p.id,p.name,p.unit,coalesce(k.rack,''),l.b,coalesce(b.batch_no,''),
                    coalesce(i.expected_e3,(SELECT sum(q) FROM have h WHERE h.p=l.p AND h.b=l.b),0),i.counted_e3
             FROM lines l JOIN products p ON p.id=l.p LEFT JOIN batches b ON b.id=l.b
             LEFT JOIN stock_levels k ON k.product_id=p.id AND k.warehouse_id=?2
             LEFT JOIN stock_count_items i ON i.count_id=?1 AND i.product_id=l.p AND i.batch_id=l.b
             ORDER BY coalesce(k.rack,''),p.name COLLATE NOCASE,b.expires_on,b.batch_no",
        )?;
        let rows = st.query_map([id, &c.warehouse], |r| {
            Ok(CountLine {
                product_id: r.get(0)?,
                product_name: r.get(1)?,
                unit: r.get(2)?,
                rack: r.get(3)?,
                batch_id: r.get(4)?,
                batch_no: r.get(5)?,
                expected_e3: r.get(6)?,
                counted_e3: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes one counted quantity. `add` adds to what was counted before, for scanning.
    pub fn count_item(
        &mut self,
        id: &str,
        product: &str,
        batch: &str,
        qty: i64,
        add: bool,
    ) -> Result<()> {
        if !(0..=MAX_QTY).contains(&qty) {
            return Err(Error::Invalid("quantity"));
        }
        let p = self.product(product)?;
        if !p.track_stock || p.tracking == "serial" {
            return Err(Error::Invalid("tracking"));
        }
        let n = self.conn.execute(
            "INSERT INTO stock_count_items (count_id,product_id,batch_id,counted_e3)
             SELECT id,?2,?3,?4 FROM stock_counts WHERE id=?1 AND finished_ms IS NULL
             ON CONFLICT (count_id,product_id,batch_id) DO UPDATE SET
               counted_e3=excluded.counted_e3+CASE WHEN ?5 THEN counted_e3 ELSE 0 END",
            params![id, product, batch, qty, add],
        )?;
        if n == 0 {
            Err(Error::NotOpen(String::new()))
        } else {
            Ok(())
        }
    }

    /// Books the differences of everything that was counted. What was not counted stays as it is.
    pub fn finish_count(&mut self, id: &str) -> Result<()> {
        let lines = self.count_lines(id)?;
        self.action(|a| {
            let n = a.tx.execute(
                "UPDATE stock_counts SET finished_ms=?2 WHERE id=?1 AND finished_ms IS NULL AND warehouse_id=?3",
                params![id, a.now, a.ctx.warehouse],
            )?;
            if n == 0 {
                return Err(Error::NotOpen(String::new()));
            }
            for l in &lines {
                let Some(counted) = l.counted_e3 else { continue };
                a.tx.execute(
                    "UPDATE stock_count_items SET expected_e3=?4 WHERE count_id=?1 AND product_id=?2 AND batch_id=?3",
                    params![id, l.product_id, l.batch_id, l.expected_e3],
                )?;
                let change = counted - l.expected_e3;
                if change != 0 {
                    let batch = (!l.batch_id.is_empty()).then(|| l.batch_id.clone());
                    a.book(&l.product_id, "count", change, &[Pick { batch, qty: change.abs() }], id, Account::StockAdjustment)?;
                }
            }
            let after = json!({
                "stock_counts": rows_json(&a.tx, "stock_counts", "id", id)?,
                "stock_count_items": rows_json(&a.tx, "stock_count_items", "count_id", id)?,
            });
            a.record("stock_count.finished", id, Change { after, ..Default::default() })
        })
    }
}

fn source(id: &str) -> Source<'_> {
    Source {
        kind: "transfer",
        id,
        party: None,
        reverses: None,
    }
}

impl Action<'_> {
    fn change_stock(&self, c: &StockChange, reason: &str) -> Result<()> {
        let p = self.product_at(&c.product_id, &self.ctx.warehouse)?;
        if !p.track_stock {
            return Err(Error::Invalid("quantity"));
        }
        let qty = c.change_e3.abs();
        let picks = if c.change_e3 < 0 {
            self.serials_out(&p, &self.ctx.warehouse, None, &c.serials, qty)?;
            let choice = Choice {
                batch: c.batch_id.as_deref(),
                allow_expired: true,
                ..Default::default()
            };
            self.choose_any(&p, qty, choice)?
        } else {
            self.serials_in(&p, &self.ctx.warehouse, None, &c.serials, qty)?;
            match &c.batch_id {
                Some(id) => vec![Pick {
                    batch: Some(id.clone()),
                    qty,
                }],
                None => self.pick_new(&p, &c.batch, qty)?,
            }
        };
        let account = if c.why == StockReason::Correction {
            Account::StockAdjustment
        } else {
            Account::StockLoss
        };
        self.book(&p.id, c.why.kind(), c.change_e3, &picks, reason, account)
    }

    /// Like `choose`, but a stopped batch may leave the shelf as damaged or expired.
    fn choose_any(&self, p: &crate::ProductRow, qty: i64, c: Choice) -> Result<Vec<Pick>> {
        match c.batch {
            Some(id) => Ok(vec![Pick {
                batch: Some(id.into()),
                qty,
            }]),
            None => self.choose(p, &self.ctx.warehouse, qty, c),
        }
    }

    /// One change of stock with its ledger entry.
    fn book(
        &self,
        product: &str,
        kind: &str,
        change: i64,
        picks: &[Pick],
        reason: &str,
        account: Account,
    ) -> Result<()> {
        let p = self.product_at(product, &self.ctx.warehouse)?;
        let m = Movement {
            kind,
            product,
            reason,
            ..Default::default()
        };
        let price = Price(p.purchase_price_e4);
        if change > 0 {
            return self.stock_in(m, picks, Qty(change), price, account);
        }
        let cost = self.issue(m, Qty(-change), price, false, &p.name, picks)?;
        let j = stock_change(account, -cost, 0)?;
        self.post(
            &j,
            Source {
                kind: "stock",
                id: product,
                party: None,
                reverses: None,
            },
        )
    }

    fn arrive(&self, id: &str) -> Result<()> {
        let to: Option<String> = self
            .tx
            .query_row(
                "SELECT to_warehouse_id FROM transfers WHERE id=?1 AND received_ms IS NULL",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let to = to.ok_or(Error::NotFound("transfer"))?;
        let mut st = self.tx.prepare(
            "SELECT product_id,batch_id,qty_e3,value_paise FROM transfer_items WHERE transfer_id=?1 ORDER BY line_no",
        )?;
        let items = st
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (product, batch, qty, value) in items {
            let m = Movement {
                kind: "transfer_in",
                product: &product,
                warehouse: Some(&to),
                ..Default::default()
            };
            let r = self.receive(m, Qty(qty), value, &[Pick { batch, qty }])?;
            self.post(
                &stock_change(Account::GoodsMoving, r.stock_value, r.cost_correction)?,
                source(id),
            )?;
        }
        self.tx.execute(
            "UPDATE transfers SET received_ms=?2 WHERE id=?1",
            params![id, self.now],
        )?;
        self.record_transfer("transfer.received", id)
    }

    fn record_transfer(&self, kind: &str, id: &str) -> Result<()> {
        let after = json!({
            "transfers": rows_json(&self.tx, "transfers", "id", id)?,
            "transfer_items": rows_json(&self.tx, "transfer_items", "transfer_id", id)?,
        });
        self.record(
            kind,
            id,
            Change {
                after,
                ..Default::default()
            },
        )
    }
}

//! Writes changes that came from the server into this database, and takes refused own changes back.
//! Rows are only added or merged; the totals that hang on them (stock, dues, ledger balances) are
//! worked out here, never taken over.
use crate::Error;
use crate::capture::{self, columns, sql_value, where_key};
use crate::db::Action;
use crate::link::{SHARED, put, shadow};
use crate::{Costing, Result, Store};
use bos_domain::search::search_key;
use bos_sync::tables::{Mode as TableMode, Table, order, table};
use bos_sync::wire::Remote;
use bos_sync::{Event, Op, Row, key_text};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

pub(crate) enum Mode<'a> {
    /// One change of another device, or the echo of an own one.
    Remote(&'a Remote),
    /// A part of the first copy. Totals are worked out once at the end.
    Load {
        events: &'a [Remote],
        next: i64,
        last: bool,
    },
    /// Take back an own change.
    Undo(String),
}

/// Table and key of a row, with the columns that are meant.
type Columns = HashMap<(String, String), BTreeSet<String>>;

/// What has to be brought up to date after rows were written.
#[derive(Default)]
struct Touched {
    shelves: BTreeSet<(String, String)>,
    orders: BTreeSet<String>,
    parties: BTreeSet<String>,
    products: BTreeSet<String>,
}

impl Store {
    pub(crate) fn apply_with(&mut self, mode: Mode) -> Result<()> {
        let ctx = self.any_context()?;
        // The server has checked that everything points to something. A person who may not see all
        // records gets rows whose neighbours are missing, so this device does not check again.
        self.conn.execute_batch("PRAGMA foreign_keys=OFF")?;
        let done = self.begin(ctx).and_then(|a| {
            match &mode {
                Mode::Remote(r) => a.remote(r)?,
                Mode::Load { events, next, last } => a.load(events, *next, *last)?,
                Mode::Undo(event) => a.undo(event)?,
            }
            capture::forget(&a.tx)?;
            Ok(a.tx.commit()?)
        });
        self.conn.execute_batch("PRAGMA foreign_keys=ON")?;
        done
    }
}

/// Runs something with the triggers that protect posted records switched off. Everything is in
/// one transaction, so nobody else ever sees the tables without them.
pub(crate) fn without_guards(conn: &Connection, run: impl FnOnce() -> Result<()>) -> Result<()> {
    let guards = {
        let mut st =
            conn.prepare("SELECT name,sql FROM main.sqlite_master WHERE type='trigger'")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (name, _) in &guards {
        conn.execute_batch(&format!("DROP TRIGGER main.{name}"))?;
    }
    run()?;
    for (_, sql) in &guards {
        conn.execute_batch(sql)?;
    }
    Ok(())
}

impl Action<'_> {
    fn remote(&self, r: &Remote) -> Result<()> {
        // The guards stay on for ordinary changes. A change of a day that was locked here later,
        // or money on a bill that is cancelled by now, was accepted before by the server.
        self.tx.execute_batch("SAVEPOINT change")?;
        if self.write(&r.event, r.seq).is_err() {
            self.tx.execute_batch("ROLLBACK TO change")?;
            without_guards(&self.tx, || self.write(&r.event, r.seq))?;
        }
        self.tx.execute_batch("RELEASE change")?;
        put(&self.tx, "cursor", r.seq)
    }

    fn write(&self, e: &Event, seq: i64) -> Result<()> {
        // Own changes that the server took under a later number are still ahead of this one.
        let waiting = self.waiting_columns(&e.id, "1")?;
        self.came_back(e, seq, &waiting)?;
        let mut touched = Touched::default();
        let mut entries = vec![];
        let mut ops: Vec<&Op> = e.ops.iter().collect();
        ops.sort_by_key(|o| (!o.is_delete(), !o.is_insert(), order(&o.table)));
        for op in &ops {
            // A table of a newer version. It is loaded again after the update of the app.
            let Some(t) = table(&op.table) else {
                put(&self.tx, "newer", 1)?;
                continue;
            };
            if op.is_delete() {
                self.delete(t, &op.key)?;
            } else if self.exists(t, &op.key)? {
                self.set(t, op, &waiting)?;
            } else if op.is_insert() {
                self.make_room(t, op)?;
                self.insert(t, op.new.as_ref().expect("a new row has values"))?;
                self.add_up(op, 1)?;
                if t.name == "journal_entries" {
                    entries.push(op.id());
                }
            } else {
                // The row itself is hidden from this person.
                continue;
            }
            self.touch(op, &mut touched)?;
        }
        for id in entries {
            self.tx
                .prepare_cached("UPDATE journal_entries SET posted=1 WHERE id=?1")?
                .execute([id])?;
        }
        self.bring_up_to_date(&touched)
    }

    /// An own change came back: the server has it. What the server had before it no longer matters.
    fn came_back(&self, e: &Event, seq: i64, waiting: &Columns) -> Result<()> {
        let own: Option<String> = self
            .tx
            .prepare_cached("SELECT body_json FROM sync_outbox WHERE event_id=?1")?
            .query_row([&e.id], |r| r.get(0))
            .optional()?;
        let Some(body) = own else { return Ok(()) };
        let sent: Event = serde_json::from_str(&body)?;
        for op in sent.ops.iter().filter(|o| o.is_update()) {
            let row = (op.table.clone(), op.id());
            for c in op.new.iter().flat_map(|n| n.keys()) {
                if !waiting.get(&row).is_some_and(|w| w.contains(c)) {
                    self.tx
                        .prepare_cached(
                            "DELETE FROM sync_shadow WHERE tbl=?1 AND row_key=?2 AND col=?3",
                        )?
                        .execute([&row.0, &row.1, c])?;
                }
            }
        }
        // The owner may have accepted it later. What was built on it can go now, too.
        let held = self.tx.execute(
            "UPDATE sync_outbox SET state='sent',server_seq=?2,reason='',detail='' WHERE event_id=?1 AND state<>'sent'",
            params![e.id, seq],
        )?;
        if held > 0 {
            self.tx.execute(
                "UPDATE sync_outbox SET state='waiting',reason='' WHERE state='refused' AND reason='missing'
                 AND seq>(SELECT seq FROM sync_outbox WHERE event_id=?1)",
                [&e.id],
            )?;
        }
        Ok(())
    }

    fn exists(&self, t: &Table, key: &Row) -> Result<bool> {
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM {} WHERE {})",
            t.name,
            where_key(t)
        );
        let values = t.key.iter().map(|k| sql_value(&key[*k]));
        Ok(self
            .tx
            .prepare_cached(&sql)?
            .query_row(params_from_iter(values), |r| r.get(0))?)
    }

    fn delete(&self, t: &Table, key: &Row) -> Result<()> {
        let sql = format!("DELETE FROM {} WHERE {}", t.name, where_key(t));
        self.tx
            .prepare_cached(&sql)?
            .execute(params_from_iter(t.key.iter().map(|k| sql_value(&key[*k]))))?;
        Ok(())
    }

    fn insert(&self, t: &Table, row: &Row) -> Result<()> {
        let mut row = row.clone();
        row.retain(|c, _| !t.derived.contains(&c.as_str()));
        match t.name {
            "parties" | "products" => {
                row.insert("search_text".into(), json!(""));
                row.insert("search_key".into(), json!(""));
            }
            // The picture itself comes later.
            "files" => {
                row.insert("content".into(), Value::Null);
            }
            _ => {}
        }
        let known = self.known_columns(t)?;
        let used: Vec<(&String, &Value)> = row.iter().filter(|(c, _)| known.contains(*c)).collect();
        let names: Vec<&str> = used.iter().map(|(c, _)| c.as_str()).collect();
        let marks: Vec<&str> = used
            .iter()
            .map(|(c, _)| {
                if *c == "content" {
                    "coalesce(?,x'')"
                } else {
                    "?"
                }
            })
            .collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            t.name,
            names.join(","),
            marks.join(",")
        );
        self.tx
            .prepare_cached(&sql)?
            .execute(params_from_iter(used.iter().map(|(_, v)| sql_value(v))))?;
        Ok(())
    }

    fn known_columns(&self, t: &Table) -> Result<Vec<String>> {
        let mut all = columns(&self.tx, t)?;
        if matches!(t.name, "parties" | "products") {
            all.extend(["search_text".into(), "search_key".into()]);
        }
        if t.name == "files" {
            all.push("content".into());
        }
        Ok(all)
    }

    /// Writes the server's values. A column with an own change that is still on its way keeps it.
    fn set(&self, t: &Table, op: &Op, waiting: &Columns) -> Result<()> {
        let key = key_text(&op.key);
        let own = waiting.get(&(t.name.to_string(), key.clone()));
        let known = columns(&self.tx, t)?;
        let mut used = vec![];
        for (c, v) in op.new.iter().flatten() {
            let name = c.as_str();
            let fixed =
                t.mode == TableMode::Append && !t.once.contains(&name) && !t.latest.contains(&name);
            if t.key.contains(&name) || !known.contains(c) || fixed {
                continue;
            }
            if own.is_some_and(|o| o.contains(c)) {
                shadow(&self.tx, t.name, &key, c, v)?;
            } else {
                used.push((name, v));
            }
        }
        self.write_columns(t, &op.key, &used)
    }

    fn write_columns(&self, t: &Table, key: &Row, used: &[(&str, &Value)]) -> Result<()> {
        if used.is_empty() {
            return Ok(());
        }
        let sets: Vec<String> = used.iter().map(|(c, _)| format!("{c}=?")).collect();
        let sql = format!(
            "UPDATE {} SET {} WHERE {}",
            t.name,
            sets.join(","),
            where_key(t)
        );
        let values = used
            .iter()
            .map(|(_, v)| sql_value(v))
            .chain(t.key.iter().map(|k| sql_value(&key[*k])));
        self.tx
            .prepare_cached(&sql)?
            .execute(params_from_iter(values))?;
        Ok(())
    }

    /// Columns of rows with own changes that the server has not answered yet, apart from one event.
    fn waiting_columns(&self, event: &str, which: &str) -> Result<Columns> {
        let mut out = Columns::new();
        let mut st = self.tx.prepare_cached(&format!(
            "SELECT body_json FROM sync_outbox WHERE event_id<>?1 AND {which} AND (state IN ('waiting','refused')
               OR (state='sent' AND server_seq>(SELECT coalesce(max(cast(value AS INTEGER)),0) FROM sync_state WHERE key='cursor')))"
        ))?;
        let mut rows = st.query([event])?;
        while let Some(r) = rows.next()? {
            let e: Event = serde_json::from_str(&r.get::<_, String>(0)?)?;
            for op in e.ops.iter().filter(|o| o.is_update()) {
                let columns = op.new.iter().flat_map(|n| n.keys().cloned());
                out.entry((op.table.clone(), op.id()))
                    .or_default()
                    .extend(columns);
            }
        }
        Ok(out)
    }

    /// A name that must be unique may be taken here by a record that the server does not know yet,
    /// after somebody renamed a batch. The one from here gets a mark.
    fn make_room(&self, t: &Table, op: &Op) -> Result<()> {
        let (columns, name) = match t.name {
            "batches" => ("product_id", "batch_no"),
            "serials" => ("product_id", "serial_no"),
            "accounts" => ("org_id", "code"),
            _ => return Ok(()),
        };
        let (Some(group), Some(text)) = (op.text(columns), op.text(name)) else {
            return Ok(());
        };
        let find = format!("SELECT id FROM {} WHERE {columns}=?1 AND {name}=?2", t.name);
        let find = |text: &str| {
            self.tx
                .query_row(&find, [group, text], |r| r.get::<_, String>(0))
                .optional()
        };
        if let Some(id) = find(text)? {
            let mut n = 2;
            while find(&format!("{text} ({n})"))?.is_some() {
                n += 1;
            }
            let sql = format!("UPDATE {} SET {name}=?2 WHERE id=?1", t.name);
            self.tx.execute(&sql, [id, format!("{text} ({n})")])?;
        }
        Ok(())
    }

    /// Adds a new row to the totals, or takes it out again with sign -1.
    fn add_up(&self, op: &Op, sign: i64) -> Result<()> {
        let row = op.new.as_ref().or(op.old.as_ref());
        let n = |c: &str| {
            row.and_then(|r| r.get(c))
                .and_then(Value::as_i64)
                .unwrap_or(0)
                * sign
        };
        let s = |c: &str| row.and_then(|r| r.get(c)).and_then(Value::as_str);
        match op.table.as_str() {
            "inventory_movements" => {
                self.tx
                    .prepare_cached(
                        "INSERT INTO stock_balances VALUES (?1,?2,?3,?4) ON CONFLICT (warehouse_id,product_id)
                         DO UPDATE SET qty_e3=qty_e3+excluded.qty_e3,value_paise=value_paise+excluded.value_paise",
                    )?
                    .execute(params![s("warehouse_id"), s("product_id"), n("qty_e3"), n("value_paise")])?;
                if let Some(b) = s("batch_id") {
                    self.tx
                        .prepare_cached(
                            "INSERT INTO batch_balances VALUES (?1,?2,?3) ON CONFLICT (warehouse_id,batch_id)
                             DO UPDATE SET qty_e3=qty_e3+excluded.qty_e3",
                        )?
                        .execute(params![s("warehouse_id"), b, n("qty_e3")])?;
                }
            }
            "journal_lines" => {
                self.tx
                    .prepare_cached(
                        "INSERT INTO account_balances VALUES (?1,?2) ON CONFLICT (account_id)
                         DO UPDATE SET balance_paise=balance_paise+excluded.balance_paise",
                    )?
                    .execute(params![
                        s("account_id"),
                        n("debit_paise") - n("credit_paise")
                    ])?;
            }
            "settlements" => {
                for c in ["credit_document_id", "debit_document_id"] {
                    self.tx
                        .prepare_cached("UPDATE document_status SET paid_paise=paid_paise+?2 WHERE document_id=?1")?
                        .execute(params![s(c), n("amount_paise")])?;
                }
                for c in ["credit_payment_id", "debit_payment_id"] {
                    self.tx
                        .prepare_cached("UPDATE payment_status SET used_paise=used_paise+?2 WHERE payment_id=?1")?
                        .execute(params![s(c), n("amount_paise")])?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn touch(&self, op: &Op, touched: &mut Touched) -> Result<()> {
        let text = |c: &str| {
            op.text(c)
                .or_else(|| op.old.as_ref()?.get(c)?.as_str())
                .map(String::from)
        };
        match op.table.as_str() {
            "inventory_movements" => {
                if let (Some(w), Some(p)) = (text("warehouse_id"), text("product_id")) {
                    touched.shelves.insert((w, p));
                }
            }
            "parties" => touched.parties.extend(text("id")),
            "products" => {
                touched.products.extend(text("id"));
                if op.is_update() && op.sets("track_stock") {
                    let mut st = self.tx.prepare(
                        "SELECT i.id FROM document_items i JOIN documents d ON d.id=i.document_id
                         WHERE i.product_id=?1 AND d.doc_type='sales_order'",
                    )?;
                    for r in st.query_map([text("id")], |r| r.get(0))? {
                        touched.orders.insert(r?);
                    }
                }
            }
            "medicine_details" => touched.products.extend(text("product_id")),
            "document_links" => touched.orders.extend(text("from_item_id")),
            "document_status" => {
                if let Some(d) = text("document_id") {
                    touched.orders.extend(self.items_of(&d)?);
                    touched.orders.extend(self.sources_of(&d)?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn bring_up_to_date(&self, touched: &Touched) -> Result<()> {
        // While a business is loaded its id is not in the context yet.
        let org: Option<String> = self
            .tx
            .query_row("SELECT id FROM organizations LIMIT 1", [], |r| r.get(0))
            .optional()?;
        let costing: Costing =
            crate::settings::read(&self.tx, &org.unwrap_or_default(), "costing")?;
        if costing == Costing::Fifo {
            for (w, p) in &touched.shelves {
                self.fit_layers(w, p)?;
            }
        }
        for item in &touched.orders {
            let place: Option<String> = self
                .tx
                .prepare_cached(
                    "SELECT coalesce((SELECT warehouse_id FROM reservations WHERE item_id=i.id),
                       (SELECT min(w.id) FROM warehouses w WHERE w.branch_id=d.branch_id))
                     FROM document_items i JOIN documents d ON d.id=i.document_id WHERE i.id=?1 AND d.doc_type='sales_order'",
                )?
                .query_row([item], |r| r.get(0))
                .optional()?
                .flatten();
            match place {
                Some(w) => self.reserve_at(item, &w)?,
                None => {
                    self.tx
                        .prepare_cached("DELETE FROM reservations WHERE item_id=?1")?
                        .execute([item])?;
                }
            }
        }
        for id in &touched.parties {
            self.party_search(id)?;
        }
        for id in &touched.products {
            self.product_search(id)?;
        }
        Ok(())
    }

    /// First in, first out needs layers that add up to the stock. Goods that left on another device
    /// are taken from the oldest ones, goods that came are the newest.
    fn fit_layers(&self, warehouse: &str, product: &str) -> Result<()> {
        let on_hand: Option<(i64, i64)> = self
            .tx
            .query_row(
                "SELECT qty_e3,value_paise FROM stock_balances WHERE warehouse_id=?1 AND product_id=?2",
                [warehouse, product],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (qty, value) = on_hand.filter(|s| s.0 > 0).unwrap_or((0, 0));
        let mut st = self
            .tx
            .prepare("SELECT id,qty_e3,value_paise FROM cost_layers WHERE warehouse_id=?1 AND product_id=?2 ORDER BY id DESC")?;
        let rows = st.query_map([warehouse, product], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let old = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if old.iter().map(|l| l.1).sum::<i64>() == qty
            && old.iter().map(|l| l.2).sum::<i64>() == value
        {
            return Ok(());
        }
        self.tx.execute(
            "DELETE FROM cost_layers WHERE warehouse_id=?1 AND product_id=?2",
            [warehouse, product],
        )?;
        // From the newest back, as many as are on the shelf.
        let (mut left, mut worth, mut keep) = (qty, value, vec![]);
        for (_, q, v) in old {
            if left == 0 {
                break;
            }
            let take = left.min(q);
            let part = bos_domain::proportion(v, take, q);
            keep.push((take, part));
            left -= take;
            worth -= part;
        }
        if left > 0 {
            keep.insert(0, (left, worth));
        } else if let Some(oldest) = keep.last_mut() {
            oldest.1 += worth;
        }
        for (q, v) in keep.into_iter().rev() {
            self.tx
                .prepare_cached("INSERT INTO cost_layers (warehouse_id,product_id,qty_e3,value_paise) VALUES (?1,?2,?3,?4)")?
                .execute(params![warehouse, product, q, v])?;
        }
        Ok(())
    }

    /// Writes the value that was not kept after two people changed the same field.
    pub(crate) fn put_other(
        &self,
        name: &str,
        id: &str,
        column: &str,
        value: &Value,
    ) -> Result<()> {
        let t = table(name).ok_or(Error::Invalid("table"))?;
        let known = columns(&self.tx, t)?;
        if t.mode != TableMode::Edit
            || t.key.contains(&column)
            || !known.iter().any(|c| c == column)
        {
            return Err(Error::Invalid("question"));
        }
        // The text of a key has its columns in the order of their names.
        let mut names = t.key.to_vec();
        names.sort_unstable();
        let parts = id.splitn(names.len(), '|').map(|v| json!(v));
        let key: Row = names.iter().map(|k| k.to_string()).zip(parts).collect();
        if key.len() != names.len() {
            return Err(Error::Invalid("question"));
        }
        self.write_columns(t, &key, &[(column, value)])?;
        match name {
            "parties" => self.party_search(id),
            "products" => self.product_search(id),
            _ => Ok(()),
        }
    }

    pub(crate) fn party_search(&self, id: &str) -> Result<()> {
        let row = self
            .tx
            .prepare_cached("SELECT name,name_alt,phone,gstin FROM parties WHERE id=?1")?
            .query_row([id], |r| {
                Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?])
            })
            .optional()?;
        let Some([name, alt, phone, gstin]) = row else {
            return Ok(());
        };
        self.tx
            .prepare_cached("UPDATE parties SET search_text=?2,search_key=?3 WHERE id=?1")?
            .execute(params![
                id,
                format!("{name} {alt} {phone} {gstin}").to_lowercase(),
                search_key(&format!("{name} {alt}"))
            ])?;
        Ok(())
    }

    pub(crate) fn product_search(&self, id: &str) -> Result<()> {
        let row = self
            .tx
            .prepare_cached(
                "SELECT name,name_alt,barcode,sku,brand,category FROM products WHERE id=?1",
            )?
            .query_row([id], |r| {
                Ok([
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ])
            })
            .optional()?;
        let Some([name, alt, barcode, sku, brand, category]) = row else {
            return Ok(());
        };
        self.tx
            .prepare_cached("UPDATE products SET search_text=?2,search_key=?3 WHERE id=?1")?
            .execute(params![
                id,
                format!("{name} {alt} {barcode} {sku} {brand} {category}").to_lowercase(),
                search_key(&format!("{name} {alt}"))
            ])?;
        self.search_by_salt(id)
    }

    // ---------------------------------------------------------------- first copy

    fn load(&self, events: &[Remote], next: i64, last: bool) -> Result<()> {
        without_guards(&self.tx, || {
            let none = Columns::new();
            for r in events {
                for op in &r.event.ops {
                    let Some(t) = table(&op.table) else {
                        put(&self.tx, "newer", 1)?;
                        continue;
                    };
                    if op.is_delete() {
                        self.delete(t, &op.key)?;
                    } else if self.exists(t, &op.key)? {
                        self.set(t, op, &none)?;
                    } else if op.is_insert() {
                        self.insert(t, op.new.as_ref().expect("a new row has values"))?;
                    }
                }
            }
            if last {
                self.rebuild()?;
                self.tx
                    .execute("DELETE FROM sync_state WHERE key='load'", [])?;
            }
            Ok(())
        })?;
        put(&self.tx, "cursor", next)
    }

    /// Works out all totals from the records behind them.
    pub(crate) fn rebuild(&self) -> Result<()> {
        self.tx.execute_batch(
            "DELETE FROM stock_balances; DELETE FROM batch_balances; DELETE FROM account_balances;
             DELETE FROM reservations; DELETE FROM cost_layers;
             INSERT INTO stock_balances SELECT warehouse_id,product_id,sum(qty_e3),sum(value_paise)
               FROM inventory_movements GROUP BY 1,2;
             INSERT INTO batch_balances SELECT warehouse_id,batch_id,sum(qty_e3)
               FROM inventory_movements WHERE batch_id IS NOT NULL GROUP BY 1,2;
             UPDATE journal_entries SET posted=1 WHERE posted=0;
             INSERT INTO account_balances SELECT account_id,sum(debit_paise-credit_paise) FROM journal_lines GROUP BY 1;
             CREATE TEMP TABLE used AS
               SELECT id,sum(v) AS v FROM (
                 SELECT credit_document_id id,amount_paise v FROM settlements WHERE credit_document_id IS NOT NULL
                 UNION ALL SELECT debit_document_id,amount_paise FROM settlements WHERE debit_document_id IS NOT NULL
                 UNION ALL SELECT credit_payment_id,amount_paise FROM settlements WHERE credit_payment_id IS NOT NULL
                 UNION ALL SELECT debit_payment_id,amount_paise FROM settlements WHERE debit_payment_id IS NOT NULL)
               GROUP BY id;
             CREATE INDEX temp.used_id ON used (id);
             UPDATE document_status SET paid_paise=coalesce((SELECT v FROM used WHERE id=document_id),0);
             UPDATE payment_status SET used_paise=coalesce((SELECT v FROM used WHERE id=payment_id),0);
             DROP TABLE temp.used;",
        )?;
        let ids = |sql: &str| -> Result<BTreeSet<String>> {
            let mut st = self.tx.prepare(sql)?;
            let rows = st.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let mut touched = Touched {
            parties: ids("SELECT id FROM parties")?,
            products: ids("SELECT id FROM products")?,
            orders: ids(
                "SELECT i.id FROM document_items i JOIN documents d ON d.id=i.document_id WHERE d.doc_type='sales_order'",
            )?,
            ..Default::default()
        };
        let mut st = self
            .tx
            .prepare("SELECT warehouse_id,product_id FROM stock_balances")?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            touched.shelves.insert(r?);
        }
        self.bring_up_to_date(&touched)
    }

    // ---------------------------------------------------------------- taking back

    fn undo(&self, event: &str) -> Result<()> {
        let body: String = self.tx.query_row(
            "SELECT body_json FROM sync_outbox WHERE event_id=?1",
            [event],
            |r| r.get(0),
        )?;
        let e: Event = serde_json::from_str(&body)?;
        without_guards(&self.tx, || {
            let place = "(SELECT seq FROM sync_outbox WHERE event_id=?1)";
            let earlier = self.waiting_columns(event, &format!("seq<{place}"))?;
            let later = self.waiting_columns(event, &format!("seq>{place}"))?;
            let mut touched = Touched::default();
            // Links and lines are gone after this, so what hangs on them is noted first.
            for op in &e.ops {
                self.touch(op, &mut touched)?;
            }
            for op in e.ops.iter().rev() {
                let Some(t) = table(&op.table) else { continue };
                if op.is_insert() {
                    if !SHARED.contains(&t.name) {
                        self.add_up(op, -1)?;
                        self.delete(t, &op.key)?;
                    }
                    continue;
                }
                if op.is_delete() {
                    if !self.exists(t, &op.key)? {
                        self.insert(t, op.old.as_ref().expect("a deleted row has values"))?;
                    }
                    continue;
                }
                let key = op.id();
                let row = (op.table.clone(), key.clone());
                let has = |of: &Columns, c: &String| of.get(&row).is_some_and(|o| o.contains(c));
                let mut back: Vec<(String, Value)> = vec![];
                for (c, old) in op.old.iter().flatten() {
                    // A later own change of the same column stays.
                    if has(&later, c) {
                        continue;
                    }
                    // An earlier one that is still on its way comes back, not the server's value.
                    if has(&earlier, c) {
                        back.push((c.clone(), old.clone()));
                        continue;
                    }
                    let server: Option<String> = self
                        .tx
                        .query_row(
                            "SELECT value_json FROM sync_shadow WHERE tbl=?1 AND row_key=?2 AND col=?3",
                            [t.name, &key, c],
                            |r| r.get(0),
                        )
                        .optional()?;
                    let value = server.map(|v| serde_json::from_str(&v)).transpose()?;
                    back.push((c.clone(), value.unwrap_or_else(|| old.clone())));
                }
                let back: Vec<(&str, &Value)> = back.iter().map(|(c, v)| (c.as_str(), v)).collect();
                self.write_columns(t, &op.key, &back)?;
            }
            self.bring_up_to_date(&touched)
        })?;
        self.tx.execute(
            "UPDATE sync_outbox SET state='undone' WHERE event_id=?1",
            [event],
        )?;
        Ok(())
    }
}

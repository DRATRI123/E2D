use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::clean;
use crate::stock::Movement;
use crate::{Error, Result, Store};
use bos_domain::search::{query_terms, search_key};
use bos_domain::{Date, MAX_PRICE, MAX_QTY, Paise, Price, Qty, amount, proportion};
use bos_ledger::{Account, stock_change};
use rusqlite::{Connection, OptionalExtension, Row, params, types::Value};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct ProductInput {
    pub id: String,
    pub name: String,
    pub name_alt: String,
    pub barcode: String,
    pub hsn: String,
    pub unit: String,
    pub tax_category: String,
    pub track_stock: bool,
    pub selling_price_e4: i64,
    pub price_includes_tax: bool,
    pub purchase_price_e4: i64,
    pub mrp_paise: Option<Paise>,
    pub low_stock_e3: i64,
    /// Used only when the product is created.
    pub opening_qty_e3: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProductRow {
    pub id: String,
    pub name: String,
    pub name_alt: String,
    pub barcode: String,
    pub hsn: String,
    pub unit: String,
    pub tax_category: String,
    pub track_stock: bool,
    pub selling_price_e4: i64,
    pub price_includes_tax: bool,
    pub purchase_price_e4: i64,
    pub mrp_paise: Option<Paise>,
    pub low_stock_e3: i64,
    pub stock_e3: i64,
    pub stock_value_paise: Paise,
    /// Promised in open sales orders, but still on the shelf.
    pub reserved_e3: i64,
}

pub(crate) const PRODUCT_COLUMNS: &str =
    "p.id,p.name,p.name_alt,p.barcode,p.hsn,p.unit,p.tax_category_code,p.track_stock,
     p.selling_price_e4,p.price_includes_tax,p.purchase_price_e4,p.mrp_paise,p.low_stock_e3,
     coalesce(b.qty_e3,0),coalesce(b.value_paise,0),
     (SELECT coalesce(sum(r.qty_e3),0) FROM reservations r WHERE r.product_id=p.id AND r.warehouse_id=?1)
     FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?1";

pub(crate) fn product_row(r: &Row) -> rusqlite::Result<ProductRow> {
    Ok(ProductRow {
        id: r.get(0)?,
        name: r.get(1)?,
        name_alt: r.get(2)?,
        barcode: r.get(3)?,
        hsn: r.get(4)?,
        unit: r.get(5)?,
        tax_category: r.get(6)?,
        track_stock: r.get(7)?,
        selling_price_e4: r.get(8)?,
        price_includes_tax: r.get(9)?,
        purchase_price_e4: r.get(10)?,
        mrp_paise: r.get(11)?,
        low_stock_e3: r.get(12)?,
        stock_e3: r.get(13)?,
        stock_value_paise: r.get(14)?,
        reserved_e3: r.get(15)?,
    })
}

/// Tax rate of a category on a date, and whether the category is exempt.
pub(crate) fn tax_rate(conn: &Connection, category: &str, date: Date) -> Result<(i64, bool)> {
    conn.prepare_cached(
        "SELECT r.rate_bp, c.exempt FROM tax_rules r JOIN tax_categories c ON c.code=r.category_code
         WHERE r.category_code=?1 AND r.effective_from<=?2 AND (r.effective_to IS NULL OR r.effective_to>=?2)",
    )?
    .query_row([category, &date.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
    .optional()?
    .ok_or_else(|| Error::NoTaxRate { category: category.into(), date })
}

/// MRP includes all taxes, so the price is compared with its tax added.
pub(crate) fn above_mrp(
    price_e4: i64,
    includes_tax: bool,
    rate_bp: i64,
    mrp: Option<Paise>,
) -> bool {
    let full = if includes_tax {
        price_e4
    } else {
        price_e4 + proportion(price_e4, rate_bp, 10_000)
    };
    mrp.is_some_and(|m| amount(Qty::whole(1), Price(full)) > m)
}

/// SQL condition and values that match every word of a search.
pub(crate) fn search_sql(query: &str, first_param: usize) -> (String, Vec<Value>) {
    let like = |s: &str| {
        let s = s
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        Value::Text(format!("%{s}%"))
    };
    let (mut sql, mut values) = (String::new(), vec![]);
    for t in query_terms(query) {
        let n = first_param + values.len();
        values.push(like(&t.text));
        match t.key {
            Some(k) => {
                values.push(like(&k));
                sql += &format!(
                    " AND (p.search_text LIKE ?{n} ESCAPE '\\' OR p.search_key LIKE ?{} ESCAPE '\\')",
                    n + 1
                );
            }
            None => sql += &format!(" AND p.search_text LIKE ?{n} ESCAPE '\\'"),
        }
    }
    (sql, values)
}

impl Store {
    /// Creates the product, or updates it when the id already exists.
    pub fn save_product(&mut self, p: &ProductInput) -> Result<()> {
        self.action(|a| a.put_product(p))
    }

    /// Hides the product from lists. Old bills keep it.
    pub fn archive_product(&mut self, id: &str) -> Result<()> {
        self.action(|a| {
            let n = a.tx.execute(
                "UPDATE products SET archived=1, updated_ms=?3 WHERE id=?1 AND org_id=?2",
                params![id, a.ctx.org, a.now],
            )?;
            if n == 0 {
                return Err(Error::NotFound("product"));
            }
            let after = json!({ "products": rows_json(&a.tx, "products", "id", id)? });
            a.record(
                "product.archived",
                id,
                Change {
                    after,
                    ..Default::default()
                },
            )
        })
    }

    pub fn product(&self, id: &str) -> Result<ProductRow> {
        let c = self.context()?;
        self.conn
            .prepare_cached(&format!(
                "SELECT {PRODUCT_COLUMNS} WHERE p.id=?2 AND p.org_id=?3"
            ))?
            .query_row([&c.warehouse, id, &c.org], product_row)
            .optional()?
            .ok_or(Error::NotFound("product"))
    }

    pub fn product_by_barcode(&self, barcode: &str) -> Result<Option<ProductRow>> {
        let c = self.context()?;
        Ok(self
            .conn
            .prepare_cached(&format!(
                "SELECT {PRODUCT_COLUMNS} WHERE p.org_id=?2 AND p.barcode=?3 AND p.archived=0"
            ))?
            .query_row([&c.warehouse, &c.org, barcode.trim()], product_row)
            .optional()?)
    }

    /// One page of products in name order. `after` is the last row of the previous page.
    pub fn products(
        &self,
        query: &str,
        after: Option<(&str, &str)>,
        limit: u32,
    ) -> Result<Vec<ProductRow>> {
        let c = self.context()?;
        let (name, id) = after.unwrap_or_default();
        let (cond, extra) = search_sql(query, 6);
        let sql = format!(
            "SELECT {PRODUCT_COLUMNS} WHERE p.org_id=?2 AND p.archived=0
             AND (p.name COLLATE NOCASE, p.id) > (?3, ?4){cond}
             ORDER BY p.name COLLATE NOCASE, p.id LIMIT ?5"
        );
        let mut values: Vec<Value> = vec![
            c.warehouse.into(),
            c.org.into(),
            name.to_string().into(),
            id.to_string().into(),
            (limit as i64).into(),
        ];
        values.extend(extra);
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(values), product_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Corrects stock by hand. A reason is always needed.
    pub fn adjust_stock(&mut self, product: &str, change: Qty, reason: &str) -> Result<()> {
        let reason = clean(reason);
        if reason.is_empty() {
            return Err(Error::Required("reason"));
        }
        if change.0 == 0 || change.0.abs() > MAX_QTY {
            return Err(Error::Invalid("quantity"));
        }
        let p = self.product(product)?;
        if !p.track_stock {
            return Err(Error::Invalid("quantity"));
        }
        self.action(|a| {
            if change.0 > 0 {
                a.stock_in("adjustment", product, change, Price(p.purchase_price_e4),
                           Account::StockAdjustment, &reason)?;
            } else {
                let m = Movement { kind: "adjustment", product, document: None, reason: &reason };
                let cost = a.issue(m, Qty(-change.0), Price(p.purchase_price_e4), false, &p.name)?;
                let j = stock_change(Account::StockAdjustment, -cost, 0)?;
                a.post(&j, Source { kind: "stock", id: product, party: None, reverses: None })?;
            }
            let after = json!({ "product_id": product, "warehouse_id": a.ctx.warehouse, "qty_e3": change.0 });
            a.record("stock.adjusted", product, Change { after, reason: &reason, ..Default::default() })
        })
    }
}

impl Action<'_> {
    pub(crate) fn put_product(&self, p: &ProductInput) -> Result<()> {
        let name = clean(&p.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        if !(4..=8).contains(&p.hsn.len()) && !p.hsn.is_empty()
            || !p.hsn.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(Error::Invalid("hsn"));
        }
        let price_ok = |v| (0..=MAX_PRICE).contains(&v);
        if !price_ok(p.selling_price_e4) || !price_ok(p.purchase_price_e4) {
            return Err(Error::Invalid("price"));
        }
        if p.mrp_paise.is_some_and(|m| m <= 0) {
            return Err(Error::Invalid("mrp"));
        }
        if !(0..=MAX_QTY).contains(&p.opening_qty_e3) || !(0..=MAX_QTY).contains(&p.low_stock_e3) {
            return Err(Error::Invalid("quantity"));
        }
        let alt = clean(&p.name_alt);
        let barcode = p.barcode.trim().to_string();
        let (rate, _) = tax_rate(&self.tx, &p.tax_category, self.today)?;
        if above_mrp(p.selling_price_e4, p.price_includes_tax, rate, p.mrp_paise) {
            return Err(Error::AboveMrp(name));
        }
        if !barcode.is_empty()
            && let Some(other) = self.tx.query_row(
                "SELECT name FROM products WHERE org_id=?1 AND barcode=?2 AND archived=0 AND id<>?3",
                [&self.ctx.org, &barcode, &p.id], |r| r.get(0)).optional()?
        {
            return Err(Error::BarcodeExists(other));
        }
        let before = rows_json(&self.tx, "products", "id", &p.id)?;
        let is_new = before.as_array().is_none_or(|r| r.is_empty());
        self.tx.execute(
            "INSERT INTO products (id,org_id,name,name_alt,barcode,hsn,unit,tax_category_code,track_stock,
               selling_price_e4,price_includes_tax,purchase_price_e4,mrp_paise,low_stock_e3,
               search_text,search_key,created_ms,updated_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?17)
             ON CONFLICT (id) DO UPDATE SET name=excluded.name,name_alt=excluded.name_alt,
               barcode=excluded.barcode,hsn=excluded.hsn,unit=excluded.unit,
               tax_category_code=excluded.tax_category_code,track_stock=excluded.track_stock,
               selling_price_e4=excluded.selling_price_e4,price_includes_tax=excluded.price_includes_tax,
               purchase_price_e4=excluded.purchase_price_e4,mrp_paise=excluded.mrp_paise,
               low_stock_e3=excluded.low_stock_e3,search_text=excluded.search_text,
               search_key=excluded.search_key,updated_ms=excluded.updated_ms",
            params![p.id, self.ctx.org, name, alt, barcode, p.hsn, clean(&p.unit), p.tax_category,
                    p.track_stock, p.selling_price_e4, p.price_includes_tax, p.purchase_price_e4,
                    p.mrp_paise, p.low_stock_e3,
                    format!("{name} {alt} {barcode}").to_lowercase(),
                    search_key(&format!("{name} {alt}")), self.now],
        )?;
        // A change of "track stock" also changes what open orders reserve.
        let mut st = self.tx.prepare(
            "SELECT i.id FROM document_items i JOIN documents d ON d.id=i.document_id
             WHERE i.product_id=?1 AND d.doc_type='sales_order'",
        )?;
        let was = before[0]["track_stock"].as_i64();
        if was.is_some_and(|t| (t == 1) != p.track_stock) {
            let items = st
                .query_map([&p.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for i in &items {
                self.sync_reservation(i)?;
            }
        }
        let mut stock = json!([]);
        if is_new && p.track_stock && p.opening_qty_e3 > 0 {
            self.stock_in(
                "opening",
                &p.id,
                Qty(p.opening_qty_e3),
                Price(p.purchase_price_e4),
                Account::OpeningEquity,
                "",
            )?;
            stock = rows_json(&self.tx, "inventory_movements", "product_id", &p.id)?;
        }
        let after = json!({ "products": rows_json(&self.tx, "products", "id", &p.id)?, "inventory_movements": stock });
        let kind = if is_new {
            "product.created"
        } else {
            "product.updated"
        };
        self.record(
            kind,
            &p.id,
            Change {
                before: (!is_new).then_some(before),
                after,
                reason: "",
            },
        )
    }

    fn stock_in(
        &self,
        kind: &str,
        product: &str,
        qty: Qty,
        unit_cost: Price,
        against: Account,
        reason: &str,
    ) -> Result<()> {
        let r = self.receive(
            Movement {
                kind,
                product,
                document: None,
                reason,
            },
            qty,
            amount(qty, unit_cost),
        )?;
        let j = stock_change(against, r.stock_value, r.cost_correction)?;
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
}

use crate::db::{Action, Change, rows_json};
use crate::journal::Source;
use crate::setup::{clean, clean_lines};
use crate::stock::{BatchInput, Movement, Pick};
use crate::{Error, Result, Store};
use bos_domain::search::{query_terms, search_key};
use bos_domain::{Date, MAX_PRICE, MAX_QTY, Paise, Price, Qty, amount, proportion};
use bos_ledger::{Account, stock_change};
use rusqlite::{Connection, OptionalExtension, Row, params, types::Value};
use serde::{Deserialize, Serialize};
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
    pub opening_batch: BatchInput,
    /// none, batch, expiry or serial. Empty means none.
    pub tracking: String,
    pub sku: String,
    pub category: String,
    pub brand: String,
    pub manufacturer: String,
    pub description: String,
    /// The MRP is for this much of the product's own unit. 0 means one.
    pub pack_base_e3: i64,
    pub units: Vec<UnitRow>,
    /// Parts of a set. Not empty means this product is a set.
    pub parts: Vec<ComboPart>,
}

/// Another unit of a product: a strip that holds 10 tablets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitRow {
    pub unit: String,
    /// Quantity of the product's own unit in one of these.
    pub base_qty_e3: i64,
    pub barcode: String,
    /// None is worked out from the price of the product.
    pub selling_price_e4: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComboPart {
    pub product_id: String,
    pub name: String,
    pub unit: String,
    pub qty_e3: i64,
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
    pub tracking: String,
    pub sku: String,
    pub category: String,
    pub brand: String,
    pub manufacturer: String,
    pub description: String,
    pub pack_base_e3: i64,
    pub is_combo: bool,
    pub rack: String,
}

pub(crate) const PRODUCT_COLUMNS: &str =
    "p.id,p.name,p.name_alt,p.barcode,p.hsn,p.unit,p.tax_category_code,p.track_stock,
     p.selling_price_e4,p.price_includes_tax,p.purchase_price_e4,p.mrp_paise,p.low_stock_e3,
     coalesce(b.qty_e3,0),coalesce(b.value_paise,0),
     (SELECT coalesce(sum(r.qty_e3),0) FROM reservations r WHERE r.product_id=p.id AND r.warehouse_id=?1),
     p.tracking,p.sku,p.category,p.brand,p.manufacturer,p.description,p.pack_base_e3,p.is_combo,
     coalesce((SELECT rack FROM stock_levels k WHERE k.product_id=p.id AND k.warehouse_id=?1),'')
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
        tracking: r.get(16)?,
        sku: r.get(17)?,
        category: r.get(18)?,
        brand: r.get(19)?,
        manufacturer: r.get(20)?,
        description: r.get(21)?,
        pack_base_e3: r.get(22)?,
        is_combo: r.get(23)?,
        rack: r.get(24)?,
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

/// Parts of a set with the quantity in one of it.
pub(crate) fn combo_parts(conn: &Connection, combo: &str) -> Result<Vec<(String, i64)>> {
    let mut st = conn.prepare_cached(
        "SELECT product_id,qty_e3 FROM combo_items WHERE combo_id=?1 ORDER BY product_id",
    )?;
    let rows = st.query_map([combo], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn read_product(conn: &Connection, org: &str, warehouse: &str, id: &str) -> Result<ProductRow> {
    conn.prepare_cached(&format!(
        "SELECT {PRODUCT_COLUMNS} WHERE p.id=?2 AND p.org_id=?3"
    ))?
    .query_row([warehouse, id, org], product_row)
    .optional()?
    .ok_or(Error::NotFound("product"))
}

/// MRP includes all taxes, so the price is compared with its tax added.
/// `packs` is how many of the sold unit make the pack that carries the MRP.
pub(crate) fn above_mrp(
    packs: Qty,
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
    mrp.is_some_and(|m| amount(packs, Price(full)) > m)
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
        self.action(|a| a.archive("products", "product.archived", id))
    }

    pub fn product(&self, id: &str) -> Result<ProductRow> {
        let c = self.context()?;
        read_product(&self.conn, &c.org, &c.warehouse, id)
    }

    /// The product as the form shows it, for editing.
    pub fn product_input(&self, id: &str) -> Result<ProductInput> {
        let p = self.product(id)?;
        Ok(ProductInput {
            units: self.units(id)?,
            parts: self.combo(id)?,
            id: p.id,
            name: p.name,
            name_alt: p.name_alt,
            barcode: p.barcode,
            hsn: p.hsn,
            unit: p.unit,
            tax_category: p.tax_category,
            track_stock: p.track_stock,
            selling_price_e4: p.selling_price_e4,
            price_includes_tax: p.price_includes_tax,
            purchase_price_e4: p.purchase_price_e4,
            mrp_paise: p.mrp_paise,
            low_stock_e3: p.low_stock_e3,
            opening_qty_e3: 0,
            opening_batch: BatchInput::default(),
            tracking: p.tracking,
            sku: p.sku,
            category: p.category,
            brand: p.brand,
            manufacturer: p.manufacturer,
            description: p.description,
            pack_base_e3: p.pack_base_e3,
        })
    }

    /// Other units of a product, smallest first.
    pub fn units(&self, product: &str) -> Result<Vec<UnitRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT unit,base_qty_e3,barcode,selling_price_e4 FROM product_units WHERE product_id=?1
             ORDER BY base_qty_e3,unit",
        )?;
        let rows = st.query_map([product], |r| {
            Ok(UnitRow {
                unit: r.get(0)?,
                base_qty_e3: r.get(1)?,
                barcode: r.get(2)?,
                selling_price_e4: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Name of a unit and how much of the product's own unit it holds. Empty is the own unit.
    pub(crate) fn unit(&self, p: &ProductRow, unit: &str) -> Result<(String, i64)> {
        if unit.is_empty() || unit == p.unit {
            return Ok((p.unit.clone(), 1000));
        }
        self.conn
            .prepare_cached(
                "SELECT unit,base_qty_e3 FROM product_units WHERE product_id=?1 AND unit=?2",
            )?
            .query_row([&p.id, unit], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or(Error::Invalid("unit"))
    }

    pub fn combo(&self, product: &str) -> Result<Vec<ComboPart>> {
        let mut st = self.conn.prepare_cached(
            "SELECT p.id,p.name,p.unit,c.qty_e3 FROM combo_items c JOIN products p ON p.id=c.product_id
             WHERE c.combo_id=?1 ORDER BY p.name,p.id",
        )?;
        let rows = st.query_map([product], |r| {
            Ok(ComboPart {
                product_id: r.get(0)?,
                name: r.get(1)?,
                unit: r.get(2)?,
                qty_e3: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Finds a product by its barcode, or by the barcode of one of its units.
    /// The second value is that unit, or empty.
    pub fn product_by_barcode(&self, barcode: &str) -> Result<Option<(ProductRow, String)>> {
        let c = self.context()?;
        let row = self
            .conn
            .prepare_cached(&format!(
                "SELECT {PRODUCT_COLUMNS} WHERE p.org_id=?2 AND p.barcode=?3 AND p.archived=0"
            ))?
            .query_row([&c.warehouse, &c.org, barcode.trim()], product_row)
            .optional()?;
        if row.is_some() || barcode.trim().is_empty() {
            return Ok(row.map(|p| (p, String::new())));
        }
        let unit: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT u.product_id,u.unit FROM product_units u JOIN products p ON p.id=u.product_id
                 WHERE u.barcode=?1 AND p.archived=0 AND p.org_id=?2",
                [barcode.trim(), &c.org],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        unit.map(|(id, unit)| Ok((self.product(&id)?, unit)))
            .transpose()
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
}

impl Action<'_> {
    /// A product with its stock in one warehouse, as it is inside this transaction.
    pub(crate) fn product_at(&self, id: &str, warehouse: &str) -> Result<ProductRow> {
        read_product(&self.tx, &self.ctx.org, warehouse, id)
    }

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
        let sku = clean(&p.sku);
        let tracking = if p.tracking.is_empty() {
            "none"
        } else {
            &p.tracking
        };
        let is_combo = !p.parts.is_empty();
        let track_stock = p.track_stock && !is_combo;
        if !["none", "batch", "expiry", "serial"].contains(&tracking)
            || tracking != "none" && !track_stock
        {
            return Err(Error::Invalid("tracking"));
        }
        let pack = if p.pack_base_e3 == 0 {
            1000
        } else {
            p.pack_base_e3
        };
        if !(1..=MAX_QTY).contains(&pack) {
            return Err(Error::Invalid("unit"));
        }
        let (rate, _) = tax_rate(&self.tx, &p.tax_category, self.today)?;
        if above_mrp(
            Qty(pack),
            p.selling_price_e4,
            p.price_includes_tax,
            rate,
            p.mrp_paise,
        ) {
            return Err(Error::AboveMrp(name));
        }
        for u in p.units.iter().filter(|u| u.selling_price_e4.is_some()) {
            let packs = Qty(proportion(1000, pack, u.base_qty_e3.max(1)));
            let price = u.selling_price_e4.unwrap_or(0);
            if above_mrp(packs, price, p.price_includes_tax, rate, p.mrp_paise) {
                return Err(Error::AboveMrp(format!("{name} ({})", u.unit)));
            }
        }
        self.check_barcode(&barcode, &p.id)?;
        if !sku.is_empty()
            && let Some(other) = self.tx.query_row(
                "SELECT name FROM products WHERE org_id=?1 AND sku=?2 AND archived=0 AND id<>?3",
                [&self.ctx.org, &sku, &p.id], |r| r.get(0)).optional()?
        {
            return Err(Error::AlreadyExists(other));
        }
        let before = rows_json(&self.tx, "products", "id", &p.id)?;
        let is_new = before.as_array().is_none_or(|r| r.is_empty());
        // The quantity of stock is counted in this unit, and serial numbers belong to pieces on the shelf.
        let on_hand: i64 = self.tx.query_row(
            "SELECT count(*) FROM stock_balances WHERE product_id=?1 AND qty_e3<>0",
            [&p.id],
            |r| r.get(0),
        )?;
        if on_hand > 0 {
            let serial = |t: &str| t == "serial";
            if serial(before[0]["tracking"].as_str().unwrap_or("none")) != serial(tracking) {
                return Err(Error::Invalid("tracking"));
            }
        }
        self.tx.execute(
            "INSERT INTO products (id,org_id,name,name_alt,barcode,hsn,unit,tax_category_code,track_stock,
               selling_price_e4,price_includes_tax,purchase_price_e4,mrp_paise,low_stock_e3,
               search_text,search_key,created_ms,updated_ms,tracking,sku,category,brand,manufacturer,description,
               pack_base_e3,is_combo)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?17,?18,?19,?20,?21,?22,?23,?24,?25)
             ON CONFLICT (id) DO UPDATE SET name=excluded.name,name_alt=excluded.name_alt,
               barcode=excluded.barcode,hsn=excluded.hsn,unit=excluded.unit,
               tax_category_code=excluded.tax_category_code,track_stock=excluded.track_stock,
               selling_price_e4=excluded.selling_price_e4,price_includes_tax=excluded.price_includes_tax,
               purchase_price_e4=excluded.purchase_price_e4,mrp_paise=excluded.mrp_paise,
               low_stock_e3=excluded.low_stock_e3,search_text=excluded.search_text,
               search_key=excluded.search_key,updated_ms=excluded.updated_ms,
               tracking=excluded.tracking,sku=excluded.sku,category=excluded.category,brand=excluded.brand,
               manufacturer=excluded.manufacturer,description=excluded.description,
               pack_base_e3=excluded.pack_base_e3,is_combo=excluded.is_combo",
            params![p.id, self.ctx.org, name, alt, barcode, p.hsn, clean(&p.unit), p.tax_category,
                    track_stock, p.selling_price_e4, p.price_includes_tax, p.purchase_price_e4,
                    p.mrp_paise, p.low_stock_e3,
                    format!("{name} {alt} {barcode} {sku} {} {}", clean(&p.brand), clean(&p.category)).to_lowercase(),
                    search_key(&format!("{name} {alt}")), self.now, tracking, sku, clean(&p.category),
                    clean(&p.brand), clean(&p.manufacturer), clean_lines(&p.description), pack, is_combo],
        )?;
        self.search_by_salt(&p.id)?;
        self.put_units(p)?;
        self.put_parts(p)?;
        // A change of "track stock" also changes what open orders reserve.
        let mut st = self.tx.prepare(
            "SELECT i.id FROM document_items i JOIN documents d ON d.id=i.document_id
             WHERE i.product_id=?1 AND d.doc_type='sales_order'",
        )?;
        let was = before[0]["track_stock"].as_i64();
        if was.is_some_and(|t| (t == 1) != track_stock) {
            let items = st
                .query_map([&p.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for i in &items {
                self.sync_reservation(i)?;
            }
        }
        let mut stock = json!([]);
        if is_new && track_stock && p.opening_qty_e3 > 0 {
            let row = self.product_at(&p.id, &self.ctx.warehouse)?;
            if tracking == "serial" {
                return Err(Error::SerialsNeeded(name));
            }
            let picks = self.pick_new(&row, &p.opening_batch, p.opening_qty_e3)?;
            self.stock_in(
                Movement {
                    kind: "opening",
                    product: &p.id,
                    ..Default::default()
                },
                &picks,
                Qty(p.opening_qty_e3),
                Price(p.purchase_price_e4),
                Account::OpeningEquity,
            )?;
            stock = rows_json(&self.tx, "inventory_movements", "product_id", &p.id)?;
        }
        let after = json!({
            "products": rows_json(&self.tx, "products", "id", &p.id)?,
            "product_units": rows_json(&self.tx, "product_units", "product_id", &p.id)?,
            "combo_items": rows_json(&self.tx, "combo_items", "combo_id", &p.id)?,
            "inventory_movements": stock,
        });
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

    fn check_barcode(&self, barcode: &str, product: &str) -> Result<()> {
        if barcode.is_empty() {
            return Ok(());
        }
        let other: Option<String> = self
            .tx
            .query_row(
                "SELECT name FROM products WHERE org_id=?1 AND barcode=?2 AND archived=0 AND id<>?3
                 UNION ALL
                 SELECT p.name FROM product_units u JOIN products p ON p.id=u.product_id
                 WHERE p.org_id=?1 AND u.barcode=?2 AND p.archived=0 AND p.id<>?3 LIMIT 1",
                [&self.ctx.org, barcode, product],
                |r| r.get(0),
            )
            .optional()?;
        other.map_or(Ok(()), |n| Err(Error::BarcodeExists(n)))
    }

    /// Bills keep the name and size of the unit they used, so units can change freely.
    fn put_units(&self, p: &ProductInput) -> Result<()> {
        self.tx
            .execute("DELETE FROM product_units WHERE product_id=?1", [&p.id])?;
        for u in &p.units {
            let (unit, barcode) = (clean(&u.unit), u.barcode.trim());
            if unit.is_empty() || unit == clean(&p.unit) || !(1..=MAX_QTY).contains(&u.base_qty_e3)
            {
                return Err(Error::Invalid("unit"));
            }
            if u.selling_price_e4
                .is_some_and(|v| !(0..=MAX_PRICE).contains(&v))
            {
                return Err(Error::Invalid("price"));
            }
            self.check_barcode(barcode, &p.id)?;
            let n = self.tx.execute(
                "INSERT INTO product_units VALUES (?1,?2,?3,?4,?5) ON CONFLICT DO NOTHING",
                params![p.id, unit, u.base_qty_e3, barcode, u.selling_price_e4],
            )?;
            if n == 0 {
                return Err(Error::AlreadyExists(unit));
            }
        }
        Ok(())
    }

    fn put_parts(&self, p: &ProductInput) -> Result<()> {
        self.tx
            .execute("DELETE FROM combo_items WHERE combo_id=?1", [&p.id])?;
        for part in &p.parts {
            let row = self.product_at(&part.product_id, &self.ctx.warehouse)?;
            if row.is_combo || row.id == p.id || !(1..=MAX_QTY).contains(&part.qty_e3) {
                return Err(Error::Invalid("parts"));
            }
            self.tx.execute(
                "INSERT INTO combo_items VALUES (?1,?2,?3) ON CONFLICT (combo_id,product_id)
                 DO UPDATE SET qty_e3=qty_e3+excluded.qty_e3",
                params![p.id, row.id, part.qty_e3],
            )?;
        }
        let used: i64 = self.tx.query_row(
            "SELECT count(*) FROM combo_items WHERE product_id=?1",
            [&p.id],
            |r| r.get(0),
        )?;
        if used > 0 && !p.parts.is_empty() {
            return Err(Error::Invalid("parts"));
        }
        Ok(())
    }

    /// The whole quantity in one batch, for goods that come in.
    pub(crate) fn pick_new(
        &self,
        p: &ProductRow,
        batch: &BatchInput,
        qty: i64,
    ) -> Result<Vec<Pick>> {
        let id = self.put_batch(p, batch)?;
        Ok(match id {
            Some(_) => vec![Pick { batch: id, qty }],
            None => vec![],
        })
    }

    pub(crate) fn stock_in(
        &self,
        m: Movement,
        picks: &[Pick],
        qty: Qty,
        unit_cost: Price,
        against: Account,
    ) -> Result<()> {
        let r = self.receive(m, qty, amount(qty, unit_cost), picks)?;
        let j = stock_change(against, r.stock_value, r.cost_correction)?;
        self.post(
            &j,
            Source {
                kind: "stock",
                id: m.product,
                party: None,
                reverses: None,
            },
        )
    }
}

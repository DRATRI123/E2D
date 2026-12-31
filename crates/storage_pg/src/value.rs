//! Cost of goods for devices that may not know it. A cashier's phone sends its bills without any
//! cost; the server works it out as an owner's phone would have done, and posts it to the books.
use crate::rows::Rows;
use crate::{Error, Result};
use bos_domain::{Date, Paise, Price, Qty, proportion};
use bos_inventory::{Balance, Receipt};
use bos_ledger::{Account, Journal, cost_of_sale, stock_change, transfer};
use bos_sync::{Event, Op, Row, fixed_id};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Movements that a person without the right to see costs can cause.
const KINDS: [&str; 7] = [
    "sale",
    "challan_out",
    "sales_return",
    "sale_cancel",
    "challan_cancel",
    "return_cancel",
    "challan_back",
];

type Shelf = (String, String);

pub(crate) struct Valuer<'a> {
    db: Rows<'a>,
    fifo: bool,
    balances: HashMap<Shelf, Balance>,
    layers: HashMap<Shelf, VecDeque<(i64, Paise)>>,
    /// Movements of the event that have no value yet, by place in its list.
    waiting: VecDeque<usize>,
    /// Net amount by account, for each source of an entry.
    books: BTreeMap<(&'static str, String), BTreeMap<String, Paise>>,
}

/// A line of an earlier document, as far as its cost matters.
struct Item {
    product: String,
    qty: i64,
    unit_base: i64,
    cost: Paise,
    parts: Vec<Row>,
}

fn num(row: &Row, c: &str) -> i64 {
    row.get(c).and_then(Value::as_i64).unwrap_or(0)
}

fn set(op: &mut Op, column: &str, value: Value) {
    if let Some(n) = op.new.as_mut() {
        n.insert(column.into(), value);
    }
}

fn in_base(qty: i64, unit_base: i64) -> i64 {
    if unit_base == 1000 {
        qty
    } else {
        proportion(qty, unit_base, 1000)
    }
}

fn share(amount: i64, qty: i64, left: i64) -> i64 {
    if qty >= left {
        amount
    } else {
        proportion(amount, qty, left.max(1))
    }
}

fn bad<T>(_: T) -> Error {
    Error::Refused {
        reason: "bad_value",
        detail: "cost".into(),
    }
}

impl<'a> Valuer<'a> {
    /// The event with the cost of everything it moved, and the entries for the books.
    pub async fn run(db: Rows<'a>, e: &Event) -> Result<Event> {
        let mut e = e.clone();
        let st = "SELECT EXISTS (SELECT 1 FROM org_settings WHERE org_id=$1 AND key='costing' AND value_json='\"fifo\"')";
        let fifo = db.tx.query_one(st, &[&db.org]).await?.get(0);
        let waiting = e.ops.iter().enumerate().filter(|(_, o)| {
            o.table == "inventory_movements"
                && o.is_insert()
                && KINDS.contains(&o.text("kind").unwrap_or_default())
        });
        let mut v = Self {
            db,
            fifo,
            balances: HashMap::new(),
            layers: HashMap::new(),
            waiting: waiting.map(|(i, _)| i).collect(),
            books: BTreeMap::new(),
        };
        let documents: Vec<(String, String)> = e
            .ops
            .iter()
            .filter(|o| o.table == "documents" && o.is_insert())
            .map(|o| (o.id(), o.text("doc_type").unwrap_or_default().to_string()))
            .collect();
        for (id, doc_type) in documents {
            v.document(&mut e.ops, &id, &doc_type).await?;
        }
        let ended: Vec<(String, bool)> = e
            .ops
            .iter()
            .filter(|o| o.table == "document_status" && o.is_update())
            .filter(|o| o.sets("cancelled_ms") || o.sets("closed_ms"))
            .map(|o| (o.id(), o.sets("cancelled_ms")))
            .collect();
        for (id, cancelled) in ended {
            if cancelled {
                v.cancelled(&mut e.ops, &id).await?;
            } else {
                v.closed(&mut e.ops, &id).await?;
            }
        }
        v.entries(&mut e).await?;
        Ok(e)
    }

    async fn document(&mut self, ops: &mut [Op], id: &str, doc_type: &str) -> Result<()> {
        let mut lines: Vec<usize> = (0..ops.len())
            .filter(|i| {
                ops[*i].table == "document_items" && ops[*i].text("document_id") == Some(id)
            })
            .collect();
        lines.sort_by_key(|i| ops[*i].number("line_no"));
        // What earlier lines of this document took from the same line of a challan.
        let mut taken: HashMap<String, (i64, Paise)> = HashMap::new();
        for i in lines {
            let mut line = item_of(ops[i].new.as_ref().ok_or(Error::Invalid("line"))?);
            let link = ops
                .iter()
                .find(|o| o.table == "document_links" && o.text("to_item_id") == Some(&ops[i].id()))
                .map(|o| {
                    (
                        o.text("from_item_id").unwrap_or_default().to_string(),
                        o.clone(),
                    )
                });
            if doc_type == "credit_note" {
                line.cost = 0;
                if let Some((from, l)) =
                    link.filter(|(_, l)| l.text("relation") == Some("returned"))
                {
                    let source = self.item(&from).await?;
                    let (qty, cost) = self.left(&from, &source, "returned").await?;
                    let (q, c) = taken.entry(from).or_default();
                    let moved = l.number("qty_e3").unwrap_or(0);
                    line.cost = share(cost - *c, moved, qty - *q);
                    (*q, *c) = (*q + moved, *c + line.cost);
                    if ops[i].number("restocked") != Some(0) {
                        self.back(
                            ops,
                            &source,
                            moved,
                            line.cost,
                            Account::CostOfGoods,
                            ("document", id),
                        )
                        .await?;
                    }
                }
            } else if let Some((from, l)) = link.filter(|_| doc_type != "delivery_challan")
                && self.is_challan_line(&from).await?
            {
                let source = self.item(&from).await?;
                let (qty, cost) = self.left(&from, &source, "converted").await?;
                let (q, c) = taken.entry(from).or_default();
                let moved = l.number("qty_e3").unwrap_or(0);
                line.cost = share(cost - *c, moved, qty - *q);
                (*q, *c) = (*q + moved, *c + line.cost);
                for (p, s) in line.parts.iter_mut().zip(&source.parts) {
                    p.insert(
                        "cost".into(),
                        json!(proportion(num(s, "cost"), moved, source.qty.max(1))),
                    );
                }
                self.post(
                    ("document", id),
                    transfer(Account::CostOfGoods, Account::GoodsOnChallan, line.cost),
                )?;
            } else {
                line.cost = 0;
                if line.parts.is_empty() {
                    let qty = in_base(line.qty, line.unit_base);
                    line.cost = self.out(ops, &line.product, qty).await?;
                }
                for p in &mut line.parts {
                    let product = p
                        .get("product")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let cost = self.out(ops, &product, num(p, "qty")).await?;
                    p.insert("cost".into(), json!(cost));
                    line.cost += cost;
                }
                let entry = if doc_type == "delivery_challan" {
                    transfer(Account::GoodsOnChallan, Account::Inventory, line.cost)
                } else {
                    cost_of_sale(line.cost)
                };
                self.post(("document", id), entry)?;
            }
            set(&mut ops[i], "cost_paise", json!(line.cost));
            if !line.parts.is_empty() {
                set(
                    &mut ops[i],
                    "parts_json",
                    json!(json!(line.parts).to_string()),
                );
            }
        }
        Ok(())
    }

    /// Goods move back with the value they moved with before.
    async fn cancelled(&mut self, ops: &mut [Op], id: &str) -> Result<()> {
        let source = ("document_cancel", id);
        let sql = "SELECT product_id,qty_e3,value_paise FROM inventory_movements WHERE org_id=$1 AND document_id=$2
                   AND kind IN ('sale','challan_out','sales_return') ORDER BY id";
        for r in self.db.tx.query(sql, &[&self.db.org, &id]).await? {
            let (product, qty, value): (String, i64, Paise) = (r.get(0), r.get(1), r.get(2));
            let against = match self.waiting.front().and_then(|i| ops[*i].text("kind")) {
                Some("challan_cancel") => Account::GoodsOnChallan,
                _ => Account::CostOfGoods,
            };
            if qty < 0 {
                let r = self.receive(ops, &product, -qty, -value).await?;
                self.post(
                    source,
                    stock_change(against, r.stock_value, r.cost_correction),
                )?;
            } else {
                let cost = self.out(ops, &product, qty).await?;
                self.post(source, stock_change(against, -cost, 0))?;
            }
        }
        let sql = "SELECT i.id,l.qty_e3,s.closed_ms IS NOT NULL FROM document_items i
                   JOIN document_links l ON l.org_id=i.org_id AND l.to_item_id=i.id AND l.relation='converted'
                   JOIN document_items f ON f.org_id=l.org_id AND f.id=l.from_item_id
                   JOIN documents d ON d.org_id=f.org_id AND d.id=f.document_id
                   JOIN document_status s ON s.org_id=d.org_id AND s.document_id=d.id
                   WHERE i.org_id=$1 AND i.document_id=$2 AND d.doc_type='delivery_challan' ORDER BY i.line_no";
        for r in self.db.tx.query(sql, &[&self.db.org, &id]).await? {
            let item = self.item(r.get(0)).await?;
            if r.get(2) {
                self.back(
                    ops,
                    &item,
                    r.get(1),
                    item.cost,
                    Account::CostOfGoods,
                    source,
                )
                .await?;
            } else {
                self.post(
                    source,
                    transfer(Account::GoodsOnChallan, Account::CostOfGoods, item.cost),
                )?;
            }
        }
        Ok(())
    }

    /// What was not billed of a challan comes back to the shelf.
    async fn closed(&mut self, ops: &mut [Op], id: &str) -> Result<()> {
        let sql = "SELECT i.id FROM document_items i JOIN documents d ON d.org_id=i.org_id AND d.id=i.document_id
                   WHERE i.org_id=$1 AND i.document_id=$2 AND d.doc_type='delivery_challan' ORDER BY i.id";
        for r in self.db.tx.query(sql, &[&self.db.org, &id]).await? {
            let from: String = r.get(0);
            let item = self.item(&from).await?;
            let (qty, cost) = self.left(&from, &item, "converted").await?;
            if qty > 0 {
                self.back(
                    ops,
                    &item,
                    qty,
                    cost,
                    Account::GoodsOnChallan,
                    ("document_close", id),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Puts goods of a line back on the shelf: the product, or the parts of a set.
    async fn back(
        &mut self,
        ops: &mut [Op],
        item: &Item,
        qty: i64,
        cost: Paise,
        against: Account,
        source: (&'static str, &str),
    ) -> Result<()> {
        let mut pieces = vec![];
        let (mut left, mut weight) = (cost, item.parts.iter().map(|p| num(p, "cost")).sum::<i64>());
        for p in &item.parts {
            let own = num(p, "cost");
            let part = if weight == own {
                left
            } else {
                proportion(left, own, weight.max(1))
            };
            (left, weight) = (left - part, weight - own);
            let product = p.get("product").and_then(Value::as_str).unwrap_or_default();
            pieces.push((
                product.to_string(),
                proportion(num(p, "qty"), qty, item.qty.max(1)),
                part,
            ));
        }
        if pieces.is_empty() {
            pieces.push((item.product.clone(), in_base(qty, item.unit_base), cost));
        }
        for (product, qty, cost) in pieces {
            let r = self.receive(ops, &product, qty, cost).await?;
            self.post(
                source,
                stock_change(against, r.stock_value, r.cost_correction),
            )?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------- shelves

    /// The next movements of the event, when they are of this product and make up this quantity.
    fn take(&mut self, ops: &[Op], product: &str, qty: i64) -> Option<(Shelf, Vec<usize>)> {
        let (mut found, mut left, mut place) = (vec![], qty, String::new());
        for i in &self.waiting {
            if left <= 0 || ops[*i].text("product_id") != Some(product) {
                break;
            }
            left -= ops[*i].number("qty_e3").unwrap_or(0).abs();
            place = ops[*i].text("warehouse_id").unwrap_or_default().to_string();
            found.push(*i);
        }
        // Nothing moved, as for a service.
        if found.is_empty() {
            return None;
        }
        self.waiting.drain(..found.len());
        Some(((place, product.to_string()), found))
    }

    /// Writes the value into the movements. The last one takes what is left.
    fn write(ops: &mut [Op], found: &[usize], value: Paise) {
        let qty = |o: &Op| o.number("qty_e3").unwrap_or(0).abs();
        let (mut qty_left, mut left) = (found.iter().map(|i| qty(&ops[*i])).sum::<i64>(), value);
        for i in found {
            let q = qty(&ops[*i]);
            let part = share(left, q, qty_left);
            (qty_left, left) = (qty_left - q, left - part);
            set(&mut ops[*i], "value_paise", json!(part));
        }
    }

    async fn out(&mut self, ops: &mut [Op], product: &str, qty: i64) -> Result<Paise> {
        let Some((shelf, found)) = self.take(ops, product, qty) else {
            return Ok(0);
        };
        let qty: i64 = found
            .iter()
            .map(|i| ops[*i].number("qty_e3").unwrap_or(0).abs())
            .sum();
        let sql = "SELECT purchase_price_e4 FROM products WHERE org_id=$1 AND id=$2";
        let price = self
            .db
            .tx
            .query_opt(sql, &[&self.db.org, &product])
            .await?
            .map_or(0, |r| r.get(0));
        let before = self.balance(&shelf).await?;
        let (mut after, mut cost) = before.issue(Qty(qty), Price(price));
        if self.fifo {
            let covered = qty.min(before.qty.0).max(0);
            let average = if covered > 0 {
                proportion(before.value, covered, before.qty.0)
            } else {
                0
            };
            let real = self.oldest(&shelf, covered);
            cost += real - average;
            after.value -= real - average;
        }
        self.balances.insert(shelf, after);
        Self::write(ops, &found, -cost);
        Ok(cost)
    }

    async fn receive(
        &mut self,
        ops: &mut [Op],
        product: &str,
        qty: i64,
        cost: Paise,
    ) -> Result<Receipt> {
        let Some((shelf, found)) = self.take(ops, product, qty) else {
            return Ok(Balance::default().receive(Qty(0), 0));
        };
        let before = self.balance(&shelf).await?;
        let r = before.receive(Qty(qty), cost);
        if self.fifo && r.after.qty.0 > 0 {
            let layer = if before.qty.0 >= 0 {
                (qty, r.stock_value)
            } else {
                (r.after.qty.0, r.after.value)
            };
            self.layers
                .entry(shelf.clone())
                .or_default()
                .push_back(layer);
        }
        self.balances.insert(shelf, r.after);
        Self::write(ops, &found, r.stock_value);
        Ok(r)
    }

    async fn balance(&mut self, shelf: &Shelf) -> Result<Balance> {
        if let Some(b) = self.balances.get(shelf) {
            return Ok(*b);
        }
        let sql = "SELECT qty_e3,value_paise FROM stock_balances WHERE org_id=$1 AND warehouse_id=$2 AND product_id=$3";
        let row = self
            .db
            .tx
            .query_opt(sql, &[&self.db.org, &shelf.0, &shelf.1])
            .await?;
        let b = row.map_or(Balance::default(), |r| Balance {
            qty: Qty(r.get(0)),
            value: r.get(1),
        });
        if self.fifo {
            // The newest receipts that make up what is on the shelf.
            let sql = "SELECT qty_e3,value_paise FROM inventory_movements WHERE org_id=$1 AND warehouse_id=$2
                       AND product_id=$3 AND qty_e3>0 ORDER BY id DESC LIMIT 1000";
            let (mut left, mut worth, mut layers) = (b.qty.0.max(0), b.value, VecDeque::new());
            for r in self
                .db
                .tx
                .query(sql, &[&self.db.org, &shelf.0, &shelf.1])
                .await?
            {
                if left == 0 {
                    break;
                }
                let (q, v): (i64, i64) = (r.get(0), r.get(1));
                let take = left.min(q);
                let part = proportion(v, take, q);
                layers.push_front((take, part));
                (left, worth) = (left - take, worth - part);
            }
            // The oldest layer takes the rest, so all layers together are worth what is on the shelf.
            match layers.front_mut() {
                Some(l) if left == 0 => l.1 += worth,
                _ if left > 0 => layers.push_front((left, worth)),
                _ => {}
            }
            self.layers.insert(shelf.clone(), layers);
        }
        self.balances.insert(shelf.clone(), b);
        Ok(b)
    }

    /// Uses up the oldest receipts and returns what they cost.
    fn oldest(&mut self, shelf: &Shelf, qty: i64) -> Paise {
        let layers = self.layers.entry(shelf.clone()).or_default();
        let (mut left, mut cost) = (qty, 0);
        while left > 0 {
            let Some((q, v)) = layers.pop_front() else {
                break;
            };
            let take = left.min(q);
            let part = share(v, take, q);
            if take < q {
                layers.push_front((q - take, v - part));
            }
            (left, cost) = (left - take, cost + part);
        }
        cost
    }

    // ---------------------------------------------------------------- earlier lines

    async fn item(&self, id: &str) -> Result<Item> {
        let sql = "SELECT to_jsonb(i) FROM document_items i WHERE org_id=$1 AND id=$2";
        let row = self.db.tx.query_opt(sql, &[&self.db.org, &id]).await?;
        match row.map(|r| r.get(0)) {
            Some(Value::Object(row)) => Ok(item_of(&row)),
            _ => Err(Error::Refused {
                reason: "missing",
                detail: "document_items".into(),
            }),
        }
    }

    async fn is_challan_line(&self, item: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM document_items i JOIN documents d ON d.org_id=i.org_id AND d.id=i.document_id
                   WHERE i.org_id=$1 AND i.id=$2 AND d.doc_type='delivery_challan')";
        Ok(self
            .db
            .tx
            .query_one(sql, &[&self.db.org, &item])
            .await?
            .get(0))
    }

    /// Quantity and cost of a line that later documents did not take yet.
    async fn left(&self, id: &str, item: &Item, relation: &str) -> Result<(i64, Paise)> {
        let sql = "SELECT coalesce(sum(l.qty_e3),0)::bigint,coalesce(sum(t.cost_paise),0)::bigint FROM document_links l
                   JOIN document_items t ON t.org_id=l.org_id AND t.id=l.to_item_id
                   JOIN document_status s ON s.org_id=t.org_id AND s.document_id=t.document_id
                   WHERE l.org_id=$1 AND l.from_item_id=$2 AND l.relation=$3 AND s.cancelled_ms IS NULL";
        let r = self
            .db
            .tx
            .query_one(sql, &[&self.db.org, &id, &relation])
            .await?;
        Ok((
            item.qty - r.get::<_, i64>(0),
            item.cost - r.get::<_, i64>(1),
        ))
    }

    // ---------------------------------------------------------------- books

    fn post<E>(
        &mut self,
        source: (&'static str, &str),
        journal: std::result::Result<Journal, E>,
    ) -> Result<()> {
        let book = self.books.entry((source.0, source.1.into())).or_default();
        for l in journal.map_err(bad)?.lines() {
            *book.entry(l.code.to_string()).or_default() += l.debit - l.credit;
        }
        Ok(())
    }

    async fn entries(self, e: &mut Event) -> Result<()> {
        let day = e.ops.iter().find_map(|o| match o.table.as_str() {
            "journal_entries" => o.text("entry_date").map(String::from),
            "documents" => o.text("doc_date").map(String::from),
            _ => None,
        });
        let (tx, org) = (self.db.tx, self.db.org);
        for ((kind, source), book) in self.books {
            let lines: Vec<(String, Paise)> = book.into_iter().filter(|l| l.1 != 0).collect();
            if lines.is_empty() {
                continue;
            }
            let day = match &day {
                Some(d) => d.clone(),
                None => {
                    let sql = "SELECT tz_offset_min FROM organizations WHERE id=$1";
                    let offset: i64 = tx.query_one(sql, &[&org]).await?.get(0);
                    let offset = i32::try_from(offset).unwrap_or(330);
                    Date::from_utc_ms(e.made_ms, offset).to_string()
                }
            };
            let id = fixed_id(&["cost", &e.id, kind, &source]);
            e.ops.push(crate::accounts::insert_op(
                "journal_entries",
                json!({
                    "id": id, "org_id": org, "entry_date": day, "source_type": kind, "source_id": source,
                    "created_ms": e.made_ms,
                }),
            ));
            for (n, (code, amount)) in lines.into_iter().enumerate() {
                let sql = "SELECT id FROM accounts WHERE org_id=$1 AND code=$2";
                let account: String = tx.query_one(sql, &[&org, &code]).await?.get(0);
                let row = json!({
                    "entry_id": id, "line_no": n as i64 + 1, "account_id": account,
                    "debit_paise": amount.max(0), "credit_paise": (-amount).max(0),
                });
                let Value::Object(row) = row else {
                    unreachable!("an object was written")
                };
                let key = ["entry_id", "line_no"].map(|k| (k.to_string(), row[k].clone()));
                e.ops.push(Op {
                    table: "journal_lines".into(),
                    key: Row::from_iter(key),
                    old: None,
                    new: Some(row),
                });
            }
        }
        Ok(())
    }
}

fn item_of(row: &Row) -> Item {
    let parts = row
        .get("parts_json")
        .and_then(Value::as_str)
        .unwrap_or("[]");
    Item {
        product: row
            .get("product_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
        qty: num(row, "qty_e3") + num(row, "free_qty_e3"),
        unit_base: row
            .get("unit_base_e3")
            .and_then(Value::as_i64)
            .unwrap_or(1000),
        cost: num(row, "cost_paise"),
        parts: serde_json::from_str(parts).unwrap_or_default(),
    }
}

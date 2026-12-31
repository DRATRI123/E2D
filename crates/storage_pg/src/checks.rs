//! What only the server can see, because it knows all devices: totals after a change, steps that
//! did not know of each other, and things that a person has to look at. What already happened in
//! the shop, such as a printed bill, is never refused here.
use crate::Result;
use crate::apply::Change;
use crate::error::refuse;
use bos_sync::tables::Table;
use bos_sync::{Op, Row};
use serde_json::{Value, json};
use std::collections::BTreeSet;

impl Change<'_> {
    async fn is_cancelled(&self, table: &str, key: &str, id: &str) -> Result<bool> {
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM {table} WHERE org_id=$1 AND {key}=$2 AND cancelled_ms IS NOT NULL)"
        );
        let st = self.db.tx.prepare_cached(&sql).await?;
        Ok(self
            .db
            .tx
            .query_one(&st, &[&self.db.org, &id])
            .await?
            .get(0))
    }

    /// Remembers which device changed what hangs on a bill or payment.
    async fn touch(&self, id: &str) -> Result<()> {
        let sql = "INSERT INTO srv.touched (org_id,id,device_id,seq) VALUES ($1,$2,$3,$4)
                   ON CONFLICT (org_id,id,device_id) DO UPDATE SET seq=excluded.seq";
        let st = self.db.tx.prepare_cached(sql).await?;
        self.db
            .tx
            .execute(&st, &[&self.db.org, &id, &self.e.device, &self.seq])
            .await?;
        Ok(())
    }

    /// A cancellation has to know everything that hangs on the bill. If another device added a
    /// payment meanwhile, the person looks again and cancels once more.
    pub(crate) async fn check_unseen(&self, t: &Table, op: &Op) -> Result<()> {
        let sql = "SELECT EXISTS (SELECT 1 FROM srv.touched WHERE org_id=$1 AND id=$2 AND device_id<>$3 AND seq>$4)";
        let st = self.db.tx.prepare_cached(sql).await?;
        let args: [&(dyn tokio_postgres::types::ToSql + Sync); 4] =
            [&self.db.org, &op.id(), &self.e.device, &self.e.base];
        if !self.db.tx.query_one(&st, &args).await?.get::<_, bool>(0) {
            return Ok(());
        }
        // Done already is the clearer answer.
        let now = self.db.get(t, &op.key).await?.unwrap_or_default();
        let done = t
            .once
            .iter()
            .any(|c| op.sets(c) && now.get(*c).is_some_and(|v| !v.is_null() && v != "waiting"));
        if done {
            Ok(())
        } else {
            refuse("changed_meanwhile", t.name)
        }
    }

    pub(crate) async fn after_add(&mut self, op: &Op) -> Result<()> {
        let text = |c: &str| op.text(c).unwrap_or_default().to_string();
        let n = |c: &str| op.number(c).unwrap_or(0);
        let tx = self.db.tx;
        match op.table.as_str() {
            "inventory_movements" => {
                let sql = "INSERT INTO stock_balances (org_id,warehouse_id,product_id,qty_e3,value_paise)
                           VALUES ($1,$2,$3,$4,$5) ON CONFLICT (org_id,warehouse_id,product_id) DO UPDATE
                           SET qty_e3=stock_balances.qty_e3+excluded.qty_e3,
                               value_paise=stock_balances.value_paise+excluded.value_paise";
                let st = tx.prepare_cached(sql).await?;
                let (place, product) = (text("warehouse_id"), text("product_id"));
                tx.execute(
                    &st,
                    &[
                        &self.db.org,
                        &place,
                        &product,
                        &n("qty_e3"),
                        &n("value_paise"),
                    ],
                )
                .await?;
                if let Some(batch) = op.text("batch_id") {
                    let sql = "INSERT INTO batch_balances (org_id,warehouse_id,batch_id,qty_e3) VALUES ($1,$2,$3,$4)
                               ON CONFLICT (org_id,warehouse_id,batch_id) DO UPDATE
                               SET qty_e3=batch_balances.qty_e3+excluded.qty_e3";
                    let st = tx.prepare_cached(sql).await?;
                    tx.execute(&st, &[&self.db.org, &place, &batch, &n("qty_e3")])
                        .await?;
                }
            }
            "settlements" => {
                for side in ["credit", "debit"] {
                    let of = |what: &str| op.text(&format!("{side}_{what}_id")).map(String::from);
                    let (table, key, column, id) = match (of("document"), of("payment")) {
                        (Some(d), _) => ("document_status", "document_id", "paid_paise", d),
                        (_, Some(p)) => ("payment_status", "payment_id", "used_paise", p),
                        _ => return refuse("bad_value", "settlements"),
                    };
                    if op.text("reverses_id").is_none()
                        && self.is_cancelled(table, key, &id).await?
                    {
                        return refuse("cancelled", table);
                    }
                    let sql = format!(
                        "UPDATE {table} SET {column}={column}+$3 WHERE org_id=$1 AND {key}=$2"
                    );
                    let st = tx.prepare_cached(&sql).await?;
                    tx.execute(&st, &[&self.db.org, &id, &n("amount_paise")])
                        .await?;
                    self.touch(&id).await?;
                }
            }
            "document_links" => {
                let sql = "SELECT document_id FROM document_items WHERE org_id=$1 AND id=$2";
                let st = tx.prepare_cached(sql).await?;
                let source: String = tx
                    .query_one(&st, &[&self.db.org, &text("from_item_id")])
                    .await?
                    .get(0);
                if self
                    .is_cancelled("document_status", "document_id", &source)
                    .await?
                {
                    if text("relation") != "converted" {
                        return refuse("cancelled", "document_status");
                    }
                    self.note(
                        "source_cancelled",
                        "documents",
                        &source,
                        "",
                        Value::Null,
                        Value::Null,
                    );
                }
                self.touch(&source).await?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) async fn after_edit(&mut self, t: &Table, op: &Op, now: &Row) -> Result<()> {
        match t.name {
            "document_status" | "payment_status" | "cheques" => self.touch(&op.id()).await?,
            "serials" => {
                // The device had it on the shelf, but it was gone already.
                let was = op
                    .old
                    .as_ref()
                    .and_then(|o| o.get("warehouse_id"))
                    .is_some_and(|v| !v.is_null());
                let goes = op.sets("warehouse_id") && op.text("warehouse_id").is_none();
                if was && goes && now.get("warehouse_id").is_none_or(Value::is_null) {
                    let no = now.get("serial_no").cloned().unwrap_or(Value::Null);
                    self.note("serial_twice", "serials", &op.id(), "", no, Value::Null);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Looks at the business after the change.
    pub(crate) async fn look(&mut self) -> Result<()> {
        let ops = &self.e.ops;
        let of = |table: &'static str| ops.iter().filter(move |o| o.table == table);
        let (tx, org) = (self.db.tx, self.db.org);
        let mut notes: Vec<(&str, &str, String, String, Value, Value)> = vec![];

        let mut shelves: BTreeSet<(String, String)> = BTreeSet::new();
        for m in of("inventory_movements") {
            // Selling below stock on purpose has a written reason.
            if m.number("qty_e3").unwrap_or(0) < 0
                && m.text("reason").unwrap_or_default().is_empty()
            {
                let id = |c: &str| m.text(c).unwrap_or_default().to_string();
                shelves.insert((id("warehouse_id"), id("product_id")));
            }
        }
        for (place, product) in shelves {
            let sql = "SELECT b.qty_e3 FROM stock_balances b JOIN products p ON p.org_id=b.org_id AND p.id=b.product_id
                       WHERE b.org_id=$1 AND b.warehouse_id=$2 AND b.product_id=$3 AND b.qty_e3<0 AND p.track_stock=1";
            let st = tx.prepare_cached(sql).await?;
            if let Some(r) = tx.query_opt(&st, &[&org, &place, &product]).await? {
                notes.push((
                    "stock_below_zero",
                    "products",
                    product,
                    place,
                    json!(r.get::<_, i64>(0)),
                    Value::Null,
                ));
            }
        }

        let ids = |table: &'static str, columns: &[&str]| -> Vec<String> {
            let own: BTreeSet<String> = of(table)
                .flat_map(|o| columns.iter().filter_map(|c| o.text(c).map(String::from)))
                .collect();
            own.into_iter().collect()
        };
        let docs = ids("settlements", &["credit_document_id", "debit_document_id"]);
        let sql = "SELECT d.id,s.paid_paise,d.payable_paise FROM documents d JOIN document_status s
                   ON s.org_id=d.org_id AND s.document_id=d.id WHERE d.org_id=$1 AND d.id=ANY($2) AND s.paid_paise>d.payable_paise";
        let st = tx.prepare_cached(sql).await?;
        for r in tx.query(&st, &[&org, &docs]).await? {
            let (paid, payable): (i64, i64) = (r.get(1), r.get(2));
            notes.push((
                "paid_twice",
                "documents",
                r.get(0),
                String::new(),
                json!(payable),
                json!(paid),
            ));
        }
        let pays = ids("settlements", &["credit_payment_id", "debit_payment_id"]);
        let sql = "SELECT p.id,s.used_paise,p.amount_paise FROM payments p JOIN payment_status s
                   ON s.org_id=p.org_id AND s.payment_id=p.id WHERE p.org_id=$1 AND p.id=ANY($2) AND s.used_paise>p.amount_paise";
        let st = tx.prepare_cached(sql).await?;
        for r in tx.query(&st, &[&org, &pays]).await? {
            let (used, amount): (i64, i64) = (r.get(1), r.get(2));
            notes.push((
                "used_twice",
                "payments",
                r.get(0),
                String::new(),
                json!(amount),
                json!(used),
            ));
        }

        let sources = ids("document_links", &["from_item_id"]);
        let sql = "SELECT i.document_id,l.relation,i.name,i.qty_e3+i.free_qty_e3,sum(l.qty_e3)::bigint FROM document_links l
                   JOIN document_items i ON i.org_id=l.org_id AND i.id=l.from_item_id
                   JOIN document_items t ON t.org_id=l.org_id AND t.id=l.to_item_id
                   JOIN document_status s ON s.org_id=t.org_id AND s.document_id=t.document_id
                   WHERE l.org_id=$1 AND l.from_item_id=ANY($2) AND l.relation<>'corrected' AND s.cancelled_ms IS NULL
                   GROUP BY 1,2,3,4 HAVING sum(l.qty_e3)>i.qty_e3+i.free_qty_e3";
        let st = tx.prepare_cached(sql).await?;
        for r in tx.query(&st, &[&org, &sources]).await? {
            let kind = if r.get::<_, &str>(1) == "returned" {
                "returned_more"
            } else {
                "converted_more"
            };
            let (all, taken): (i64, i64) = (r.get(3), r.get(4));
            notes.push((
                kind,
                "documents",
                r.get(0),
                r.get(2),
                json!(all),
                json!(taken),
            ));
        }

        for (kind, table, column) in [
            ("same_phone", "parties", "phone"),
            ("same_barcode", "products", "barcode"),
            ("same_sku", "products", "sku"),
        ] {
            for o in of(table).filter(|o| o.sets(column)) {
                let Some(value) = o.text(column).filter(|v| !v.is_empty()) else {
                    continue;
                };
                let sql = format!(
                    "SELECT x.id FROM {table} x JOIN {table} o ON o.org_id=x.org_id AND o.id=$2
                     WHERE x.org_id=$1 AND x.{column}=$3 AND o.{column}=$3 AND x.id<>$2 AND x.archived=0 AND o.archived=0 LIMIT 1"
                );
                let st = tx.prepare_cached(&sql).await?;
                if let Some(r) = tx.query_opt(&st, &[&org, &o.id(), &value]).await? {
                    let other: String = r.get(0);
                    notes.push((
                        kind,
                        table,
                        o.id(),
                        column.into(),
                        json!(value),
                        json!(other),
                    ));
                }
            }
        }
        for (kind, entity, id, field, kept, other) in notes {
            // One open question for one thing is enough.
            let sql = "SELECT EXISTS (SELECT 1 FROM attention WHERE org_id=$1 AND kind=$2 AND entity_id=$3 AND field=$4
                       AND resolved_ms IS NULL)";
            let st = tx.prepare_cached(sql).await?;
            if !tx
                .query_one(&st, &[&org, &kind, &id, &field])
                .await?
                .get::<_, bool>(0)
            {
                self.note(kind, entity, &id, &field, kept, other);
            }
        }
        Ok(())
    }
}

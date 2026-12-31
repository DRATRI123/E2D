//! Who may do what: every change is checked again here, whatever the app allowed.
use crate::apply::Change;
use crate::error::refuse;
use crate::{Error, Pg, Result};
use bos_sync::access::{
    COST_CODES, DocumentFact, EntryFact, Facts, Need, PaymentFact, Right, covered, needs,
};
use bos_sync::tables::{Mode, table};
use bos_sync::{Op, Row};
use deadpool_postgres::Transaction;
use serde_json::{Value, json};
use std::collections::BTreeSet;

impl Pg {
    /// What the rights need to know about records that the rows point to.
    pub(crate) async fn facts(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        ops: &[Op],
        lines: bool,
    ) -> Result<Facts> {
        let mut out = Facts::default();
        let (mut docs, mut pays) = Facts::wanted(ops);
        let codes: Vec<&str> = COST_CODES.to_vec();
        let st = tx
            .prepare_cached("SELECT id FROM accounts WHERE org_id=$1 AND code=ANY($2)")
            .await?;
        out.cost_accounts = tx
            .query(&st, &[&org, &codes])
            .await?
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        if lines {
            // In the first copy, lines and their parents come in different messages.
            let of = |tables: &[&str], c: &str| -> Vec<String> {
                let own: BTreeSet<String> = ops
                    .iter()
                    .filter(|o| tables.contains(&o.table.as_str()))
                    .filter_map(|o| Some(o.text(c)?.into()))
                    .collect();
                own.into_iter().collect()
            };
            let mut items = of(
                &["item_batches", "item_serials", "receipt_faults"],
                "item_id",
            );
            items.extend(of(&["document_links"], "to_item_id"));
            let st = tx
                .prepare_cached(
                    "SELECT id,document_id FROM document_items WHERE org_id=$1 AND id=ANY($2)",
                )
                .await?;
            for r in tx.query(&st, &[&org, &items]).await? {
                docs.insert(r.get(1));
                out.items.insert(r.get(0), r.get(1));
            }
            let mut entries = of(&["journal_entries"], "id");
            entries.extend(of(&["journal_lines"], "entry_id"));
            let st = tx
                .prepare_cached(
                    "SELECT e.id,e.source_type,e.source_id,EXISTS (SELECT 1 FROM journal_lines l
                       JOIN accounts a ON a.org_id=l.org_id AND a.id=l.account_id
                       WHERE l.org_id=e.org_id AND l.entry_id=e.id AND a.code=ANY($3))
                     FROM journal_entries e WHERE e.org_id=$1 AND e.id=ANY($2)",
                )
                .await?;
            for r in tx.query(&st, &[&org, &entries, &codes]).await? {
                let source: Option<String> = r.get(2);
                let source_id = source.unwrap_or_default();
                docs.insert(source_id.clone());
                pays.insert(source_id.clone());
                out.entries.insert(
                    r.get(0),
                    EntryFact {
                        source_type: r.get(1),
                        source_id,
                        cost: r.get(3),
                    },
                );
            }
        }
        let (docs, pays): (Vec<String>, Vec<String>) =
            (docs.into_iter().collect(), pays.into_iter().collect());
        let st = tx
            .prepare_cached(
                "SELECT d.id,d.doc_type,d.branch_id,d.user_id,EXISTS (SELECT 1 FROM prescriptions p
                   WHERE p.org_id=d.org_id AND p.document_id=d.id)
                 FROM documents d WHERE d.org_id=$1 AND d.id=ANY($2)",
            )
            .await?;
        for r in tx.query(&st, &[&org, &docs]).await? {
            let d = DocumentFact {
                doc_type: r.get(1),
                branch: r.get(2),
                user: r.get(3),
                health: r.get(4),
            };
            out.documents.insert(r.get(0), d);
        }
        let st = tx
            .prepare_cached(
                "SELECT id,side='supplier',user_id FROM payments WHERE org_id=$1 AND id=ANY($2)",
            )
            .await?;
        for r in tx.query(&st, &[&org, &pays]).await? {
            out.payments.insert(
                r.get(0),
                PaymentFact {
                    supplier: r.get(1),
                    user: r.get(2),
                },
            );
        }
        out.learn(ops);
        Ok(out)
    }
}

impl Change<'_> {
    pub(crate) async fn check_rights(&self) -> Result<()> {
        let facts = self
            .db
            .pg
            .facts(self.db.tx, self.db.org, &self.e.ops, false)
            .await?;
        let missing: Vec<Need> = needs(&self.e.ops, &facts)
            .into_iter()
            .filter(|n| !self.who.access.covers(n))
            .collect();
        self.check_staff().await?;
        self.check_answers().await?;
        if missing.is_empty() {
            return Ok(());
        }
        // Somebody with more rights allowed exactly this.
        for op in self
            .e
            .ops
            .iter()
            .filter(|o| o.table == "approvals" && o.sets("used_ms"))
        {
            let t = table("approvals").expect("a known table");
            let Some(row) = self.db.get(t, &op.key).await? else {
                continue;
            };
            let text = |c: &str| row.get(c).and_then(Value::as_str).unwrap_or_default();
            let fits = text("answer") == "approved"
                && row.get("used_ms").is_none_or(Value::is_null)
                && text("asked_by") == self.who.user
                && (text("entity_id") == self.e.entity_id
                    || self.e.ops.iter().any(|o| o.id() == text("entity_id")));
            if fits && covered(&missing, &serde_json::from_str(text("needs_json"))?) {
                return Ok(());
            }
        }
        Err(Error::NotAllowed)
    }

    /// Nobody gives more rights than they have, and only an owner makes or changes an owner.
    async fn check_staff(&self) -> Result<()> {
        if self.who.role == "owner" {
            return Ok(());
        }
        for op in self
            .e
            .ops
            .iter()
            .filter(|o| matches!(o.table.as_str(), "users" | "custom_roles"))
        {
            let t = table(&op.table).expect("a known table");
            let now = self.db.get(t, &op.key).await?.unwrap_or_default();
            let mut next = now.clone();
            next.extend(op.new.clone().unwrap_or_default());
            for row in [&now, &next] {
                let access = if op.table == "users" {
                    if row.get("role") == Some(&json!("owner")) {
                        return Err(Error::NotAllowed);
                    }
                    self.db.pg.access_of(self.db.tx, self.db.org, row).await?
                } else {
                    let user = Row::from_iter([("role".to_string(), json!("custom"))]);
                    bos_sync::access::Access::from_rows(&user, Some(row))
                };
                if !access.rights.is_subset(&self.who.access.rights) {
                    return Err(Error::NotAllowed);
                }
            }
        }
        Ok(())
    }

    /// The business always keeps one owner who is there. Two owners who step back at the same
    /// time, each without a line, would leave nobody.
    pub(crate) async fn check_last_owner(&self) -> Result<()> {
        let changes: Vec<&Op> = self.e.ops.iter().filter(|o| o.table == "users").collect();
        if changes.is_empty() {
            return Ok(());
        }
        let sql = "SELECT id FROM users WHERE org_id=$1 AND role='owner' AND ended_ms IS NULL";
        let rows = self.db.tx.query(sql, &[&self.db.org]).await?;
        let mut owners: BTreeSet<String> = rows.iter().map(|r| r.get(0)).collect();
        for op in changes {
            let t = table("users").expect("a known table");
            let mut row = self.db.get(t, &op.key).await?.unwrap_or_default();
            row.extend(op.new.clone().unwrap_or_default());
            let id = op.key["id"].as_str().unwrap_or_default().to_string();
            let gone = row.get("ended_ms").is_some_and(|v| !v.is_null());
            if row.get("role") == Some(&json!("owner")) && !gone {
                owners.insert(id);
            } else {
                owners.remove(&id);
            }
        }
        if owners.is_empty() {
            return refuse("last_owner", "");
        }
        Ok(())
    }

    /// Nobody allows somebody else what they may not do themselves, or answers their own question.
    async fn check_answers(&self) -> Result<()> {
        let answers = |o: &&Op| o.table == "approvals" && o.text("answer") == Some("approved");
        for op in self.e.ops.iter().filter(answers) {
            let t = table("approvals").expect("a known table");
            let row = self.db.get(t, &op.key).await?.unwrap_or_default();
            let text = |c: &str| row.get(c).and_then(Value::as_str).unwrap_or_default();
            let list: Vec<Value> = serde_json::from_str(text("needs_json"))?;
            let may = |n: &Value| {
                let right = Right::parse(n["right"].as_str().unwrap_or_default());
                right.is_some_and(|right| {
                    self.who.access.covers(&Need {
                        right,
                        what: if n["what"] == "discount" {
                            "discount"
                        } else {
                            "approval"
                        },
                        entity: String::new(),
                        amount: n["amount"].as_i64().unwrap_or(0),
                    })
                })
            };
            if row.is_empty() || text("asked_by") == self.who.user || !list.iter().all(may) {
                return Err(Error::NotAllowed);
            }
        }
        Ok(())
    }

    /// Nobody writes records in the name of somebody else.
    pub(crate) fn check_names(&self) -> Result<()> {
        for op in self.e.ops.iter().filter(|o| o.is_insert()) {
            let t = table(&op.table).expect("checked above");
            if op.table == "attention" {
                return refuse("bad_format", "attention");
            }
            if t.mode == Mode::Edit {
                continue;
            }
            let other = |c: &str, own: &str| {
                op.new
                    .as_ref()
                    .and_then(|n| n.get(c))
                    .is_some_and(|v| !v.is_null() && v != own)
            };
            if other("device_id", &self.e.device)
                || other("user_id", &self.e.user)
                || other("asked_by", &self.e.user)
            {
                return refuse("other_device", t.name);
            }
        }
        for op in self
            .e
            .ops
            .iter()
            .filter(|o| o.table == "approvals" && o.is_update())
        {
            if op.sets("answered_by") && op.text("answered_by") != Some(&self.e.user) {
                return refuse("other_device", "approvals");
            }
        }
        Ok(())
    }

    /// A changed app could sell below the price without asking. The bill is real, so it is kept,
    /// and somebody looks at it. The cheapest price of any list counts, as prices may have
    /// changed since the phone got them.
    pub(crate) async fn check_prices(&mut self) -> Result<()> {
        let e = self.e;
        let access = &self.who.access;
        let Some(limit) = access.limits.discount_bp else {
            return Ok(());
        };
        if e.ops
            .iter()
            .any(|o| o.table == "approvals" && o.sets("used_ms"))
        {
            return Ok(());
        }
        let sql = "SELECT least(p.selling_price_e4,
                     (SELECT min(u.selling_price_e4*1000/u.base_qty_e3) FROM product_units u WHERE u.org_id=p.org_id AND u.product_id=p.id),
                     (SELECT min(i.price_e4) FROM price_list_items i WHERE i.org_id=p.org_id AND i.product_id=p.id))
                     *(10000-coalesce((SELECT max(percent_off_bp) FROM price_lists WHERE org_id=p.org_id AND archived=0),0))/10000,
                     p.price_includes_tax FROM products p WHERE p.org_id=$1 AND p.id=$2";
        let st = self.db.tx.prepare_cached(sql).await?;
        for doc in e
            .ops
            .iter()
            .filter(|o| o.table == "documents" && o.is_insert())
        {
            let id = doc.id();
            let sells = ["tax_invoice", "bill_of_supply", "delivery_challan"];
            if !sells.contains(&doc.text("doc_type").unwrap_or_default()) {
                continue;
            }
            for l in e
                .ops
                .iter()
                .filter(|o| o.table == "document_items" && o.text("document_id") == Some(&id))
            {
                // The price of an order or quotation was looked at when that came in.
                let link =
                    |o: &&Op| o.table == "document_links" && o.text("to_item_id") == Some(&l.id());
                if e.ops.iter().any(|o| link(&o)) {
                    continue;
                }
                let product = l.text("product_id").unwrap_or_default();
                let Some(r) = self.db.tx.query_opt(&st, &[&self.db.org, &product]).await? else {
                    continue;
                };
                let n = |c: &str| i128::from(l.number(c).unwrap_or(0));
                let plain = |price: i128, with_tax: bool| {
                    if with_tax {
                        price * 10_000 / (10_000 + n("rate_bp"))
                    } else {
                        price
                    }
                };
                let usual = plain(r.get::<_, i64>(0).into(), r.get::<_, i64>(1) == 1);
                let usual = usual * n("unit_base_e3") / 1000;
                let asked = plain(n("unit_price_e4"), n("price_includes_tax") == 1);
                // Two hundredths of a rupee may come from rounding.
                if asked + 200 < usual * i128::from(10_000 - limit) / 10_000 {
                    let (asked, usual) = (n("unit_price_e4") as i64, r.get::<_, i64>(0));
                    self.note(
                        "low_price",
                        "documents",
                        &id,
                        product,
                        json!(asked),
                        json!(usual),
                    );
                }
            }
        }
        Ok(())
    }
}

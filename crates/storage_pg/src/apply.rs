//! Applies one change of a device. The changes of a business stand in one line: the row of the
//! business is locked, the change is checked and merged, and what it really did is written down
//! under the next number. Every device then does the same things in the same order.
use crate::error::{as_refusal, refuse};
use crate::rows::Rows;
use crate::{Error, Pg, Result, Who, enter};
use bos_sync::access::{
    COST_CODES, DocumentFact, EntryFact, Facts, Need, PaymentFact, covered, needs,
};
use bos_sync::tables::{Mode, Rule, Table, order, table};
use bos_sync::wire::{Ack, Outcome, Part};
use bos_sync::{Event, Op, Row, SCHEMA, fixed_id, key_text, merge};
use deadpool_postgres::Transaction;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Tables whose rows are only added, but where two devices may add the same one.
const SAME_ON_ALL: [&str; 2] = ["bank_statement_lines", "files"];
/// Rows that belong to a list of another record. The app removes and adds them while editing.
const LIST_ROWS: [&str; 5] = [
    "product_units",
    "combo_items",
    "price_list_items",
    "reconciliations",
    "period_locks",
];

/// Who vouches for a change.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Trust {
    /// The rights of the person decide.
    Rights,
    /// The owner has looked at it, or the server made it itself.
    Owner,
}

pub(crate) struct Change<'a> {
    pub db: Rows<'a>,
    pub who: &'a Who,
    pub e: &'a Event,
    pub seq: i64,
    /// What the change really did, for the other devices.
    pub done: Vec<Op>,
    /// Questions for a person that came up on the way.
    pub notes: Vec<Op>,
}

impl Pg {
    /// Takes changes in the order in which the device made them. A refused one does not stop the
    /// rest, unless they build on it.
    pub async fn push(&self, who: &Who, events: &[Event]) -> Result<Vec<Ack>> {
        let mut out = vec![];
        for e in events {
            if e.schema > SCHEMA {
                return Err(Error::NewerApp);
            }
            let ack = |outcome, seq, reason: &str, detail: String| Ack {
                id: e.id.clone(),
                outcome,
                seq,
                reason: reason.into(),
                detail,
            };
            out.push(match self.push_one(who, e).await.map_err(as_refusal) {
                Ok((Outcome::Held, _)) => ack(Outcome::Held, 0, "held", String::new()),
                Ok((outcome, seq)) => ack(outcome, seq, "", String::new()),
                Err(Error::Refused { reason, detail }) => ack(Outcome::Refused, 0, reason, detail),
                Err(other) => return Err(other),
            });
        }
        Ok(out)
    }

    async fn push_one(&self, who: &Who, e: &Event) -> Result<(Outcome, i64)> {
        if e.device != who.device || e.user != who.user || e.id.is_empty() {
            return refuse("other_device", "");
        }
        if !who.removed {
            match self.apply(who, e, Trust::Rights).await {
                // The person had the right when it was made, or somebody tampers with the app. The
                // owner decides, so that no bill of a real customer is lost.
                Err(Error::NotAllowed) => {}
                other => return other,
            }
        }
        self.hold(
            who,
            e,
            if who.removed {
                "removed"
            } else {
                "not_allowed"
            },
        )
        .await
    }

    /// Applies one change in one transaction.
    pub(crate) async fn apply(&self, who: &Who, e: &Event, trust: Trust) -> Result<(Outcome, i64)> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let head = self.lock_line(&tx, &who.org).await?;
        if let Some(seq) = self.known(&tx, &who.org, &e.id).await? {
            return Ok((Outcome::Already, seq));
        }
        let done = self.apply_in(&tx, who, e, trust, head + 1).await?;
        self.write_down(&tx, who, e, head + 1, &done).await?;
        tx.commit().await?;
        Ok((Outcome::Accepted, head + 1))
    }

    /// Only one change of a business at a time, so the numbers have no gaps.
    pub(crate) async fn lock_line(&self, tx: &Transaction<'_>, org: &str) -> Result<i64> {
        let st = tx
            .prepare_cached("SELECT head FROM srv.orgs WHERE org_id=$1 FOR UPDATE")
            .await?;
        tx.query_opt(&st, &[&org])
            .await?
            .map(|r| r.get(0))
            .ok_or(Error::NotFound)
    }

    pub(crate) async fn known(
        &self,
        tx: &Transaction<'_>,
        org: &str,
        event: &str,
    ) -> Result<Option<i64>> {
        let st = tx
            .prepare_cached("SELECT seq FROM srv.events WHERE org_id=$1 AND id=$2")
            .await?;
        Ok(tx.query_opt(&st, &[&org, &event]).await?.map(|r| r.get(0)))
    }

    pub(crate) async fn apply_in(
        &self,
        tx: &Transaction<'_>,
        who: &Who,
        e: &Event,
        trust: Trust,
        seq: i64,
    ) -> Result<Vec<Op>> {
        let mut c = Change {
            db: Rows {
                pg: self,
                tx,
                org: &who.org,
            },
            who,
            e,
            seq,
            done: vec![],
            notes: vec![],
        };
        c.run(trust).await?;
        Ok(c.done)
    }

    pub(crate) async fn write_down(
        &self,
        tx: &Transaction<'_>,
        who: &Who,
        e: &Event,
        seq: i64,
        done: &[Op],
    ) -> Result<()> {
        let sent = {
            let mut ops: Vec<&Op> = e.ops.iter().collect();
            ops.sort_by_key(|o| place(o));
            ops.len() == done.len() && ops.iter().zip(done).all(|(a, b)| **a == *b)
        };
        let st = tx
            .prepare_cached(
                "INSERT INTO srv.events (org_id,seq,id,schema,device_id,user_id,made_ms,received_ms,kind,entity_id,
                   reason,ops,same) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
            )
            .await?;
        let ops = serde_json::to_value(done)?;
        tx.execute(
            &st,
            &[
                &who.org,
                &seq,
                &e.id,
                &e.schema,
                &e.device,
                &e.user,
                &e.made_ms,
                &self.now(),
                &e.kind,
                &e.entity_id,
                &e.reason,
                &ops,
                &sent,
            ],
        )
        .await?;
        let st = tx
            .prepare_cached("UPDATE srv.orgs SET head=$2 WHERE org_id=$1")
            .await?;
        tx.execute(&st, &[&who.org, &seq]).await?;
        Ok(())
    }

    /// Rows of the first copy of a business. They are the start of the line, so other devices load
    /// them like any other change.
    pub async fn first_part(&self, who: &Who, part: &Part) -> Result<i64> {
        let t = table(&part.table).ok_or(Error::Invalid("table"))?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let head = self.lock_line(&tx, &who.org).await?;
        if self.is_ready(&tx, &who.org).await? {
            return Err(Error::Invalid("first copy"));
        }
        let key = |row: &Row| -> Row {
            t.key
                .iter()
                .filter_map(|k| Some((k.to_string(), row.get(*k)?.clone())))
                .collect()
        };
        let Some(first) = part.rows.first() else {
            return Ok(head);
        };
        // The same part sent twice has the same id.
        let id = fixed_id(&["first", &who.org, t.name, &key_text(&key(first))]);
        if let Some(seq) = self.known(&tx, &who.org, &id).await? {
            return Ok(seq);
        }
        let db = Rows {
            pg: self,
            tx: &tx,
            org: &who.org,
        };
        let mut ops = Vec::with_capacity(part.rows.len());
        for row in &part.rows {
            let mut row = row.clone();
            row.retain(|c, _| !t.derived.contains(&c.as_str()));
            db.check(t, &row)?;
            if t.name == "organizations" && row.get("id") != Some(&json!(who.org)) {
                return refuse("other_business", t.name);
            }
            ops.push(Op {
                table: t.name.into(),
                key: key(&row),
                old: None,
                new: Some(row),
            });
        }
        let rows: Vec<Row> = ops.iter().filter_map(|o| o.new.clone()).collect();
        db.insert_all(t, &rows).await.map_err(as_refusal)?;
        let e = Event {
            id,
            schema: SCHEMA,
            device: who.device.clone(),
            user: who.user.clone(),
            base: 0,
            made_ms: self.now(),
            kind: "first_copy".into(),
            entity_id: t.name.into(),
            reason: String::new(),
            ops: vec![],
        };
        self.write_down(&tx, who, &e, head + 1, &ops).await?;
        tx.commit().await?;
        Ok(head + 1)
    }

    pub(crate) async fn is_ready(&self, tx: &Transaction<'_>, org: &str) -> Result<bool> {
        let row = tx
            .query_opt("SELECT ready FROM srv.orgs WHERE org_id=$1", &[&org])
            .await?;
        Ok(row.ok_or(Error::NotFound)?.get(0))
    }

    /// The first copy is complete. Now the totals are worked out and other devices may join.
    pub async fn first_done(&self, who: &Who) -> Result<()> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        self.lock_line(&tx, &who.org).await?;
        if self.is_ready(&tx, &who.org).await? {
            return Ok(());
        }
        let own = tx
            .query_one("SELECT count(*) FROM organizations", &[])
            .await?;
        if own.get::<_, i64>(0) != 1 {
            return Err(Error::Invalid("first copy"));
        }
        tx.batch_execute(
            "INSERT INTO stock_balances (org_id,warehouse_id,product_id,qty_e3,value_paise)
               SELECT org_id,warehouse_id,product_id,sum(qty_e3),sum(value_paise) FROM inventory_movements GROUP BY 1,2,3;
             INSERT INTO batch_balances (org_id,warehouse_id,batch_id,qty_e3)
               SELECT org_id,warehouse_id,batch_id,sum(qty_e3) FROM inventory_movements WHERE batch_id IS NOT NULL
               GROUP BY 1,2,3;
             UPDATE document_status d SET paid_paise=s.v FROM (
               SELECT id,sum(v)::bigint v FROM (
                 SELECT credit_document_id id,amount_paise v FROM settlements
                 UNION ALL SELECT debit_document_id,amount_paise FROM settlements) x GROUP BY id) s
               WHERE s.id=d.document_id AND s.v<>0;
             UPDATE payment_status p SET used_paise=s.v FROM (
               SELECT id,sum(v)::bigint v FROM (
                 SELECT credit_payment_id id,amount_paise v FROM settlements
                 UNION ALL SELECT debit_payment_id,amount_paise FROM settlements) x GROUP BY id) s
               WHERE s.id=p.payment_id AND s.v<>0;",
        )
        .await?;
        tx.execute(
            "UPDATE srv.orgs SET ready=true WHERE org_id=$1",
            &[&who.org],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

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

/// Deleted rows first, then new ones, parents before children.
fn place(o: &Op) -> (bool, bool, usize) {
    (!o.is_delete(), !o.is_insert(), order(&o.table))
}

impl Change<'_> {
    async fn run(&mut self, trust: Trust) -> Result<()> {
        for op in &self.e.ops {
            let Some(t) = table(&op.table) else {
                return refuse("bad_format", op.table.clone());
            };
            let whole =
                t.key.iter().all(|k| op.key.contains_key(*k)) && op.key.len() == t.key.len();
            if !whole || (op.old.is_none() && op.new.is_none()) {
                return refuse("bad_format", t.name);
            }
            self.db.check(t, &op.key)?;
            self.db.check(t, op.new.as_ref().unwrap_or(&Row::new()))?;
            let new = op.new.as_ref().filter(|_| op.is_insert());
            if new.is_some_and(|n| op.key.iter().any(|(k, v)| n.get(k) != Some(v))) {
                return refuse("bad_format", t.name);
            }
        }
        if trust == Trust::Rights {
            self.check_rights().await?;
            self.check_names()?;
        }
        self.check_period().await?;
        self.check_books()?;
        let e = self.e;
        let mut ops: Vec<&Op> = e.ops.iter().collect();
        ops.sort_by_key(|o| place(o));
        for op in ops {
            let t = table(&op.table).expect("checked above");
            if op.is_delete() {
                self.remove(t, op).await?;
            } else if op.is_insert() {
                self.add(t, op).await?;
            } else {
                self.edit(t, op).await?;
            }
        }
        self.look().await?;
        let t = table("attention").expect("a known table");
        for op in std::mem::take(&mut self.notes) {
            let row = op.new.as_ref().expect("a new row has values");
            if self.db.get(t, &op.key).await?.is_none() {
                self.db.insert(t, row).await?;
                self.done.push(op);
            }
        }
        Ok(())
    }

    async fn check_rights(&self) -> Result<()> {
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

    /// Nobody writes records in the name of somebody else.
    fn check_names(&self) -> Result<()> {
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

    async fn check_period(&self) -> Result<()> {
        // Closing a year writes its entries and moves the lock in one step.
        if self.e.ops.iter().any(|o| o.table == "period_locks") {
            return Ok(());
        }
        let days =
            self.e
                .ops
                .iter()
                .filter(|o| o.is_insert())
                .filter_map(|o| match o.table.as_str() {
                    "journal_entries" => o.text("entry_date"),
                    "documents" => o.text("doc_date"),
                    _ => None,
                });
        let Some(first) = days.min() else {
            return Ok(());
        };
        let st = self
            .db
            .tx
            .prepare_cached("SELECT locked_until FROM period_locks WHERE org_id=$1")
            .await?;
        match self.db.tx.query_opt(&st, &[&self.db.org]).await? {
            Some(r) if first <= r.get::<_, &str>(0) => refuse("period_locked", first),
            _ => Ok(()),
        }
    }

    /// Every ledger entry has two sides that are equal.
    fn check_books(&self) -> Result<()> {
        let of = |id: &str| {
            let lines = self
                .e
                .ops
                .iter()
                .filter(|l| l.table == "journal_lines" && l.text("entry_id") == Some(id));
            lines.fold((0, 0i64, 0i64), |(n, d, c), l| {
                (
                    n + 1,
                    d + l.number("debit_paise").unwrap_or(0),
                    c + l.number("credit_paise").unwrap_or(0),
                )
            })
        };
        let new = |table: &'static str| {
            self.e
                .ops
                .iter()
                .filter(move |o| o.table == table && o.is_insert())
        };
        let entries: BTreeSet<String> = new("journal_entries").map(Op::id).collect();
        for id in &entries {
            let (lines, debit, credit) = of(id);
            if lines < 2 || debit != credit {
                return refuse("bad_value", "journal_entries");
            }
        }
        if new("journal_lines").any(|l| !entries.contains(l.text("entry_id").unwrap_or_default())) {
            return refuse("posted", "journal_lines");
        }
        Ok(())
    }

    // ---------------------------------------------------------------- rows

    async fn remove(&mut self, t: &Table, op: &Op) -> Result<()> {
        let Some(now) = self.db.get(t, &op.key).await? else {
            return Ok(());
        };
        match t.mode {
            Mode::Append => return refuse("posted", t.name),
            // Somebody else works on it by now.
            Mode::Draft if now.get("device_id") != Some(&json!(self.e.device)) => {
                self.done.push(Op {
                    old: None,
                    new: Some(now),
                    ..op.clone()
                });
                return Ok(());
            }
            _ => {}
        }
        self.db.delete(t, &op.key).await?;
        self.done.push(op.clone());
        Ok(())
    }

    async fn add(&mut self, t: &Table, op: &Op) -> Result<()> {
        let mut op = op.clone();
        let new = op.new.as_mut().expect("a new row has values");
        if t.name == "organizations" {
            return refuse("other_business", t.name);
        }
        if let Some(now) = self.db.get(t, &op.key).await? {
            if t.mode != Mode::Edit && !SAME_ON_ALL.contains(&t.name) {
                return refuse("taken", t.name);
            }
            // Two devices made the same batch, day or setting.
            op.old = Some(Row::new());
            return self.join(t, &op, now).await;
        }
        // Two different records with the same name, after somebody renamed one.
        let name = match t.name {
            "batches" => Some(("product_id", "batch_no")),
            "serials" => Some(("product_id", "serial_no")),
            "accounts" => Some(("org_id", "code")),
            _ => None,
        };
        if let Some((group, name)) = name {
            let text = |c: &str| {
                new.get(c)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let sql = format!(
                "SELECT EXISTS (SELECT 1 FROM {} WHERE org_id=$1 AND {group}=$2 AND {name}=$3)",
                t.name
            );
            let st = self.db.tx.prepare_cached(&sql).await?;
            let (own, mut n, mut free) = (text(name), 2, text(name));
            while self
                .db
                .tx
                .query_one(&st, &[&self.db.org, &text(group), &free])
                .await?
                .get(0)
            {
                free = format!("{own} ({n})");
                n += 1;
            }
            new.insert(name.into(), json!(free));
        }
        self.db.insert(t, new).await?;
        self.done.push(op.clone());
        self.after_add(&op).await
    }

    async fn edit(&mut self, t: &Table, op: &Op) -> Result<()> {
        let Some(now) = self.db.get(t, &op.key).await? else {
            if LIST_ROWS.contains(&t.name) || t.mode == Mode::Draft {
                // Somebody took the row off the list meanwhile. The sender takes it off as well.
                self.done.push(Op {
                    old: op.old.clone(),
                    new: None,
                    ..op.clone()
                });
                if t.mode != Mode::Draft {
                    let new = op.new.clone().unwrap_or_default();
                    self.note(
                        "removed",
                        t.name,
                        &op.id(),
                        "",
                        Value::Null,
                        Value::Object(new),
                    );
                }
                return Ok(());
            }
            return refuse("missing", t.name);
        };
        if t.mode == Mode::Draft {
            return self.edit_draft(t, op, now).await;
        }
        if op
            .new
            .iter()
            .flatten()
            .any(|(c, _)| t.rule(c) == Rule::Once)
        {
            self.check_unseen(t, op).await?;
        }
        self.join(t, op, now).await
    }

    /// Merges the change into the row as it is now.
    async fn join(&mut self, t: &Table, op: &Op, now: Row) -> Result<()> {
        let m = merge(t, &now, op);
        if let Some(column) = m.already {
            return refuse("already_done", format!("{}.{column}", t.name));
        }
        let mut set = m.set;
        if !m.conflicts.is_empty() && set.keys().all(|k| k == "updated_ms") {
            set.clear();
        }
        self.db.update(t, &op.key, &set).await?;
        for c in m.conflicts {
            let kind = if c.ask { "two_values" } else { "server_kept" };
            self.note(kind, t.name, &op.id(), &c.column, c.kept.clone(), c.other);
            // The sender still shows its own value and has to learn the one that stays.
            set.insert(c.column, c.kept);
        }
        if !set.is_empty() {
            let old = set
                .keys()
                .map(|c| (c.clone(), now.get(c).cloned().unwrap_or(Value::Null)))
                .collect();
            // Unchanged: keep it as it was sent, so the server can say "exactly as sent".
            let same = op.new.as_ref() == Some(&set);
            let old = if same { op.old.clone() } else { Some(old) };
            self.done.push(Op {
                table: t.name.into(),
                key: op.key.clone(),
                old,
                new: Some(set),
            });
        }
        self.after_edit(t, op, &now).await
    }

    async fn edit_draft(&mut self, t: &Table, op: &Op, now: Row) -> Result<()> {
        let new = op.new.clone().unwrap_or_default();
        let mine = now.get("device_id") == Some(&json!(self.e.device));
        let takes = op.text("device_id") == Some(&self.e.device);
        if mine || takes {
            self.db.update(t, &op.key, &new).await?;
            self.done.push(op.clone());
            return Ok(());
        }
        // Another device took the draft over while this one still worked on it. Its work becomes a
        // draft of its own, and the other one stays as it is.
        let copy = fixed_id(&["draft", &op.id(), &self.e.device]);
        let key = Row::from_iter([("id".to_string(), json!(copy))]);
        let mut row = now.clone();
        row.extend(new);
        row.insert("id".into(), json!(copy));
        row.insert("device_id".into(), json!(self.e.device));
        row.insert("user_id".into(), json!(self.e.user));
        if self.db.get(t, &key).await?.is_some() {
            self.db.delete(t, &key).await?;
            self.done.push(Op {
                table: t.name.into(),
                key: key.clone(),
                old: Some(row.clone()),
                new: None,
            });
        }
        self.db.insert(t, &row).await?;
        self.done.push(Op {
            table: t.name.into(),
            key,
            old: None,
            new: Some(row),
        });
        self.done.push(Op {
            old: op.old.clone(),
            new: Some(now),
            ..op.clone()
        });
        Ok(())
    }

    /// Writes down something that a person has to look at.
    pub(crate) fn note(
        &mut self,
        kind: &str,
        entity: &str,
        id: &str,
        field: &str,
        kept: Value,
        other: Value,
    ) {
        let row = json!({
            "id": fixed_id(&[&self.e.id, kind, entity, id, field]),
            "org_id": self.db.org,
            "kind": kind,
            "entity": entity,
            "entity_id": id,
            "field": field,
            "kept_json": kept.to_string(),
            "other_json": other.to_string(),
            "event_id": self.e.id,
            "device_id": self.e.device,
            "user_id": self.e.user,
            "created_ms": self.db.pg.now(),
        });
        let Value::Object(row) = row else { return };
        let key = Row::from_iter([("id".to_string(), row["id"].clone())]);
        self.notes.push(Op {
            table: "attention".into(),
            key,
            old: None,
            new: Some(row),
        });
    }
}

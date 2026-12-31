//! Applies one change of a device. The changes of a business stand in one line: the row of the
//! business is locked, the change is checked and merged, and what it really did is written down
//! under the next number. Every device then does the same things in the same order.
use crate::error::{as_refusal, refuse};
use crate::rows::Rows;
use crate::value::Valuer;
use crate::{Error, Pg, Result, Who, enter};
use bos_sync::access::Right;
use bos_sync::tables::{Mode, Rule, Table, order, table};
use bos_sync::wire::{Ack, Outcome};
use bos_sync::{Event, Op, Row, SCHEMA, fixed_id, merge};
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
        let db = Rows {
            pg: self,
            tx,
            org: &who.org,
        };
        // This device does not know what goods cost.
        let valued = match e.blind || !who.access.has(Right::SeeCost) {
            true => Some(Valuer::run(db, e).await?),
            false => None,
        };
        let e = valued.as_ref().unwrap_or(e);
        let mut c = Change {
            db,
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
            let nameless = op.key.get("id").is_some_and(|id| id == "");
            if !whole || nameless || (op.old.is_none() && op.new.is_none()) {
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
            self.check_prices().await?;
        }
        self.check_last_owner().await?;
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

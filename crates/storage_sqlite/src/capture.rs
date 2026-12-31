//! Records which rows an action changed. The database does it with temporary triggers, so no use
//! case can forget a row. The rows become one event for the server and show which rights are needed.
use crate::db::Action;
use crate::{Error, Result};
use bos_sync::access::{COST_CODES, DocumentFact, Facts, Need, PaymentFact, Right, covered, needs};
use bos_sync::tables::{TABLES, Table, order, table};
use bos_sync::{Event, Op, Row, SCHEMA};
use rusqlite::{Connection, OptionalExtension, ToSql, params};
use serde_json::Value;

/// Columns of a table that travel, in the order of the table.
pub(crate) fn columns(conn: &Connection, t: &Table) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached("SELECT name FROM pragma_table_xinfo(?1)")?;
    let all = st.query_map([t.name], |r| r.get::<_, String>(0))?;
    let all = all.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(all
        .into_iter()
        .filter(|c| !t.derived.contains(&c.as_str()))
        .collect())
}

fn json_of(prefix: &str, columns: &[String]) -> String {
    let pairs: Vec<String> = columns
        .iter()
        .map(|c| format!("'{c}',{prefix}{c}"))
        .collect();
    format!("json_object({})", pairs.join(","))
}

fn key_of(prefix: &str, t: &Table) -> String {
    let columns: Vec<String> = t.key.iter().map(|k| format!("{prefix}{k}")).collect();
    format!("json_array({})", columns.join(","))
}

pub(crate) fn is_linked(conn: &Connection) -> Result<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM sync_state WHERE key='linked')";
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

/// Ends the connection with the server in a copy of the data. Only its address stays, so the app
/// can offer to sign in again.
pub(crate) fn unlink(conn: &Connection) -> Result<()> {
    if is_linked(conn)? {
        conn.execute_batch(
            "BEGIN;
             DELETE FROM sync_outbox; DELETE FROM sync_inbox; DELETE FROM sync_shadow;
             DELETE FROM sync_state WHERE key<>'server';
             COMMIT;",
        )?;
    }
    Ok(())
}

/// Starts recording on this connection when the business is on a server.
pub(crate) fn prepare(conn: &Connection) -> Result<()> {
    if !is_linked(conn)? {
        return Ok(());
    }
    let mut sql = String::from(
        "CREATE TEMP TABLE IF NOT EXISTS touched
           (n INTEGER PRIMARY KEY, tbl TEXT NOT NULL, k TEXT NOT NULL, old TEXT, UNIQUE (tbl, k));",
    );
    for t in TABLES {
        let all = columns(conn, t)?;
        for (when, row, old) in [
            ("INSERT", "NEW.", "NULL".to_string()),
            ("UPDATE", "OLD.", json_of("OLD.", &all)),
            ("DELETE", "OLD.", json_of("OLD.", &all)),
        ] {
            let (name, key) = (t.name, key_of(row, t));
            // Only the first change of a row counts: it holds the state before the action.
            sql += &format!(
                "CREATE TEMP TRIGGER IF NOT EXISTS touch_{name}_{when} AFTER {when} ON main.{name} BEGIN
                   INSERT INTO touched (tbl,k,old) SELECT '{name}',{key},{old}
                   WHERE NOT EXISTS (SELECT 1 FROM touched WHERE tbl='{name}' AND k={key}); END;"
            );
        }
    }
    conn.execute_batch(&sql)?;
    Ok(())
}

pub(crate) fn sql_value(v: &Value) -> Box<dyn ToSql> {
    match v {
        Value::Null => Box::new(rusqlite::types::Null),
        Value::Bool(b) => Box::new(*b),
        Value::Number(n) => Box::new(n.as_i64()),
        Value::String(s) => Box::new(s.clone()),
        other => Box::new(other.to_string()),
    }
}

pub(crate) fn where_key(t: &Table) -> String {
    let parts: Vec<String> = t.key.iter().map(|k| format!("{k}=?")).collect();
    parts.join(" AND ")
}

/// The travelling columns of one row as it is now.
pub(crate) fn read_row(conn: &Connection, t: &Table, key: &Row) -> Result<Option<Row>> {
    let all = columns(conn, t)?;
    let sql = format!(
        "SELECT {} FROM {} WHERE {}",
        json_of("", &all),
        t.name,
        where_key(t)
    );
    let values: Vec<_> = t.key.iter().map(|k| sql_value(&key[*k])).collect();
    let text: Option<String> = conn
        .prepare_cached(&sql)?
        .query_row(rusqlite::params_from_iter(values), |r| r.get(0))
        .optional()?;
    Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
}

/// The changed rows since the last call, parents first, and starts again with an empty list.
fn take(conn: &Connection) -> Result<Vec<Op>> {
    let mut ops = vec![];
    {
        let mut st = conn.prepare_cached("SELECT tbl,k,old FROM touched ORDER BY n")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (name, key, old): (String, String, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?);
            let t = table(&name).ok_or(Error::Invalid("table"))?;
            let values: Vec<Value> = serde_json::from_str(&key)?;
            let key: Row = t.key.iter().map(|k| k.to_string()).zip(values).collect();
            let mut old: Option<Row> = old.map(|o| serde_json::from_str(&o)).transpose()?;
            let mut new = read_row(conn, t, &key)?;
            match (&mut old, &mut new) {
                (None, None) => continue,
                (None, Some(n)) => n.retain(|_, v| !v.is_null()),
                (Some(_), None) => {}
                (Some(o), Some(n)) => {
                    n.retain(|c, v| o.get(c) != Some(v));
                    o.retain(|c, _| n.contains_key(c));
                    if n.is_empty() {
                        continue;
                    }
                }
            }
            ops.push(Op {
                table: name,
                key,
                old,
                new,
            });
        }
    }
    conn.execute("DELETE FROM touched", [])?;
    ops.sort_by_key(|o| (!o.is_delete(), order(&o.table)));
    Ok(ops)
}

/// Forgets recorded changes: they came from the server.
pub(crate) fn forget(conn: &Connection) -> Result<()> {
    if is_linked(conn)? {
        conn.execute("DELETE FROM touched", [])?;
    }
    Ok(())
}

/// What the rights need to know about records that the rows point to.
pub(crate) fn facts(conn: &Connection, ops: &[Op]) -> Result<Facts> {
    let mut out = Facts::default();
    let (documents, payments) = Facts::wanted(ops);
    let mut st = conn.prepare_cached(
        "SELECT d.doc_type,d.branch_id,d.user_id,EXISTS (SELECT 1 FROM prescriptions p WHERE p.document_id=d.id)
         FROM documents d WHERE d.id=?1",
    )?;
    for id in documents {
        let row = st.query_row([&id], |r| {
            Ok(DocumentFact {
                doc_type: r.get(0)?,
                branch: r.get(1)?,
                user: r.get(2)?,
                health: r.get(3)?,
            })
        });
        if let Some(d) = row.optional()? {
            out.documents.insert(id, d);
        }
    }
    let mut st = conn.prepare_cached("SELECT side='supplier',user_id FROM payments WHERE id=?1")?;
    for id in payments {
        let row = st.query_row([&id], |r| {
            Ok(PaymentFact {
                supplier: r.get(0)?,
                user: r.get(1)?,
            })
        });
        if let Some(p) = row.optional()? {
            out.payments.insert(id, p);
        }
    }
    let list = COST_CODES.map(|c| format!("'{c}'")).join(",");
    let mut st = conn.prepare_cached(&format!("SELECT id FROM accounts WHERE code IN ({list})"))?;
    out.cost_accounts = st
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    out.learn(ops);
    Ok(out)
}

impl Action<'_> {
    /// Checks the rights of the person and puts the changed rows into the outbox, inside the
    /// transaction of the action.
    pub(crate) fn queue_changes(&self) -> Result<()> {
        let mut ops = take(&self.tx)?;
        if ops.is_empty() {
            return Ok(());
        }
        let (kind, entity, reason) = self
            .said
            .borrow()
            .clone()
            .unwrap_or_else(|| (ops[0].table.clone(), ops[0].id(), String::new()));
        let mut missing: Vec<Need> = vec![];
        let all = needs(&ops, &facts(&self.tx, &ops)?).into_iter();
        for n in all
            .chain(self.extra.take())
            .filter(|n| !self.ctx.access.covers(n))
        {
            let same =
                |m: &&mut Need| m.right == n.right && m.what == n.what && m.entity == n.entity;
            match missing.iter_mut().find(same) {
                Some(m) => m.amount = m.amount.max(n.amount),
                None => missing.push(n),
            }
        }
        if !missing.is_empty() {
            // The bill, payment, person or product itself: its id is the same at the next try.
            let lasting = missing.iter().map(|n| &n.entity).find(|id| {
                ops.iter().any(|o| {
                    matches!(
                        o.table.as_str(),
                        "documents"
                            | "document_status"
                            | "payments"
                            | "payment_status"
                            | "parties"
                            | "products"
                    ) && o.id() == **id
                })
            });
            self.use_approval(lasting.unwrap_or(&entity), &missing)?;
            ops.extend(take(&self.tx)?);
        }
        let event = Event {
            id: self.id(),
            schema: SCHEMA,
            device: self.ctx.device.clone(),
            user: self.ctx.user.clone(),
            base: crate::link::number(&self.tx, "cursor")?,
            made_ms: self.now,
            kind,
            entity_id: entity,
            reason,
            blind: !self.ctx.access.has(Right::SeeCost),
            ops,
        };
        self.tx.execute(
            "INSERT INTO sync_outbox (event_id,body_json) VALUES (?1,?2)",
            params![event.id, serde_json::to_string(&event)?],
        )?;
        Ok(())
    }

    /// A right that the changed rows do not show, such as a price below the usual one.
    pub(crate) fn require(&self, right: Right, what: &'static str, entity: &str, amount: i64) {
        self.extra.borrow_mut().push(Need {
            right,
            what,
            entity: entity.into(),
            amount,
        });
    }

    /// Uses up an approval that covers everything that is missing.
    fn use_approval(&self, entity: &str, missing: &[Need]) -> Result<()> {
        let mut st = self.tx.prepare(
            "SELECT id,needs_json FROM approvals
             WHERE entity_id=?1 AND asked_by=?2 AND answer='approved' AND used_ms IS NULL ORDER BY id",
        )?;
        let mut rows = st.query([entity, &self.ctx.user])?;
        while let Some(r) = rows.next()? {
            if covered(missing, &serde_json::from_str(&r.get::<_, String>(1)?)?) {
                self.tx.execute(
                    "UPDATE approvals SET used_ms=?2 WHERE id=?1",
                    params![r.get::<_, String>(0)?, self.now],
                )?;
                return Ok(());
            }
        }
        Err(Error::NotAllowed {
            entity: entity.into(),
            needs: missing.to_vec(),
        })
    }
}

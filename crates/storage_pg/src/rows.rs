//! Reading and writing single rows of any business table. Table and column names come from the
//! fixed list in the sync crate and from the database itself, never from a message.
use crate::error::refuse;
use crate::{Pg, Result};
use bos_sync::Row;
use bos_sync::tables::Table;
use deadpool_postgres::Transaction;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(crate) struct Rows<'a> {
    pub pg: &'a Pg,
    pub tx: &'a Transaction<'a>,
    pub org: &'a str,
}

impl Rows<'_> {
    /// `t` is the table and `r` the values that were sent.
    fn same_row(t: &Table) -> String {
        let own = if t.name == "organizations" {
            vec![]
        } else {
            vec!["org_id"]
        };
        let keys = own
            .into_iter()
            .chain(t.key.iter().copied().filter(|k| *k != "org_id"));
        keys.map(|k| format!("t.{k}=r.{k}"))
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    pub fn columns(&self, t: &Table) -> &[String] {
        self.pg
            .columns
            .get(t.name)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn with_org(&self, t: &Table, row: &Row) -> Value {
        let mut row = row.clone();
        if t.name != "organizations" {
            row.insert("org_id".into(), json!(self.org));
        }
        Value::Object(row)
    }

    /// Names that may be written, checked against the table.
    pub fn check(&self, t: &Table, row: &Row) -> Result<()> {
        let known = self.columns(t);
        for (c, v) in row {
            if !known.contains(c) || t.derived.contains(&c.as_str()) {
                return refuse("bad_format", format!("{}.{c}", t.name));
            }
            if c == "org_id" && v != self.org {
                return refuse("other_business", t.name);
            }
            if v.is_object() || v.is_array() || v.is_boolean() {
                return refuse("bad_format", format!("{}.{c}", t.name));
            }
        }
        Ok(())
    }

    pub async fn get(&self, t: &Table, key: &Row) -> Result<Option<Row>> {
        let shown: Vec<String> = self
            .columns(t)
            .iter()
            .filter(|c| !t.derived.contains(&c.as_str()))
            .map(|c| format!("t.{c}"))
            .collect();
        let n = t.name;
        let sql = format!(
            "SELECT (SELECT to_jsonb(x) FROM (SELECT {}) x) FROM {n} t JOIN jsonb_populate_record(NULL::{n},$1) r ON {}",
            shown.join(","),
            Self::same_row(t)
        );
        let st = self.tx.prepare_cached(&sql).await?;
        let found = self.tx.query_opt(&st, &[&self.with_org(t, key)]).await?;
        Ok(found.map(|r| match r.get(0) {
            Value::Object(row) => row,
            _ => Row::new(),
        }))
    }

    pub async fn insert(&self, t: &Table, row: &Row) -> Result<()> {
        let row = self.with_org(t, row);
        let used: Vec<String> = row
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| !v.is_null())
            .map(|(c, _)| c.clone())
            .collect();
        let sql = format!(
            "INSERT INTO {0} ({1}) SELECT {1} FROM jsonb_populate_record(NULL::{0},$1)",
            t.name,
            used.join(",")
        );
        let st = self.tx.prepare_cached(&sql).await?;
        self.tx.execute(&st, &[&row]).await?;
        Ok(())
    }

    /// Many rows of one table at once, for the first copy of a business.
    pub async fn insert_all(&self, t: &Table, rows: &[Row]) -> Result<()> {
        let mut used: Vec<&str> = vec![];
        for c in self.columns(t) {
            let sent = rows.iter().any(|r| r.get(c).is_some_and(|v| !v.is_null()));
            if (sent || (c == "org_id" && t.name != "organizations"))
                && !t.derived.contains(&c.as_str())
            {
                used.push(c);
            }
        }
        let list = used.join(",");
        // A column that only some rows have gets its default in the others.
        let mut defaults = self.pg.defaults.get(t.name).cloned().unwrap_or_default();
        defaults.retain(|c, _| used.contains(&c.as_str()));
        let rows: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut row = defaults.clone();
                row.extend(
                    r.iter()
                        .filter(|(_, v)| !v.is_null())
                        .map(|(c, v)| (c.clone(), v.clone())),
                );
                self.with_org(t, &row)
            })
            .collect();
        let sql = format!(
            "INSERT INTO {0} ({list}) SELECT {list} FROM jsonb_populate_recordset(NULL::{0},$1)",
            t.name
        );
        let st = self.tx.prepare_cached(&sql).await?;
        self.tx.execute(&st, &[&Value::Array(rows)]).await?;
        Ok(())
    }

    pub async fn update(&self, t: &Table, key: &Row, set: &Row) -> Result<()> {
        if set.is_empty() {
            return Ok(());
        }
        let columns: Vec<String> = set.keys().map(|c| format!("{c}=r.{c}")).collect();
        let n = t.name;
        let sql = format!(
            "UPDATE {n} t SET {} FROM jsonb_populate_record(NULL::{n},$1) r WHERE {}",
            columns.join(","),
            Self::same_row(t)
        );
        let mut row = set.clone();
        row.extend(key.iter().map(|(c, v)| (c.clone(), v.clone())));
        let st = self.tx.prepare_cached(&sql).await?;
        self.tx.execute(&st, &[&self.with_org(t, &row)]).await?;
        Ok(())
    }

    pub async fn delete(&self, t: &Table, key: &Row) -> Result<()> {
        let n = t.name;
        let sql = format!(
            "DELETE FROM {n} t USING jsonb_populate_record(NULL::{n},$1) r WHERE {}",
            Self::same_row(t)
        );
        let st = self.tx.prepare_cached(&sql).await?;
        self.tx.execute(&st, &[&self.with_org(t, key)]).await?;
        Ok(())
    }
}

//! Database steps. They only go forward, each in one transaction.
use crate::{Error, Result, hash};
use bos_sync::Row;
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio_postgres::{Config, NoTls};

const MIGRATIONS: &[(i64, &str)] = &[(
    1,
    include_str!("../../../migrations/postgres/0001_init.sql"),
)];

/// Columns of the business tables, and the default values that are a plain number or text.
#[derive(Default)]
pub(crate) struct Shape {
    pub columns: HashMap<String, Vec<String>>,
    pub defaults: HashMap<String, Row>,
}

pub(crate) async fn migrate(config: &Config) -> Result<Shape> {
    let (mut client, connection) = config.connect(NoTls).await?;
    let running = tokio::spawn(connection);
    // Two servers that start together wait for each other.
    client
        .batch_execute("SELECT pg_advisory_lock(724001)")
        .await?;
    client
        .batch_execute(
            "CREATE SCHEMA IF NOT EXISTS setup;
             CREATE TABLE IF NOT EXISTS setup.steps (version bigint PRIMARY KEY, sha256 text NOT NULL,
               done_at timestamptz NOT NULL DEFAULT now());
             DO $$ BEGIN
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname='bos_app') THEN CREATE ROLE bos_app NOLOGIN; END IF;
               IF NOT pg_has_role(current_user,'bos_app','SET') THEN
                 EXECUTE format('GRANT bos_app TO %I WITH SET TRUE', current_user);
               END IF;
             EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
             END $$;",
        )
        .await?;
    let known: HashMap<i64, String> = client
        .query("SELECT version,sha256 FROM setup.steps", &[])
        .await?
        .into_iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    if known
        .keys()
        .any(|v| *v > MIGRATIONS[MIGRATIONS.len() - 1].0)
    {
        return Err(Error::NewerServer);
    }
    for (version, sql) in MIGRATIONS {
        if known.contains_key(version) {
            continue;
        }
        let tx = client.transaction().await?;
        tx.batch_execute(sql).await?;
        tx.execute(
            "INSERT INTO setup.steps (version,sha256) VALUES ($1,$2)",
            &[version, &hash(sql)],
        )
        .await?;
        tx.commit().await?;
    }
    let mut shape = Shape::default();
    let sql = "SELECT table_name::text,column_name::text,column_default::text FROM information_schema.columns
               WHERE table_schema='public' ORDER BY table_name,ordinal_position";
    for r in client.query(sql, &[]).await? {
        let (table, column): (String, String) = (r.get(0), r.get(1));
        if let Some(v) = r.get::<_, Option<String>>(2).and_then(|d| plain(&d)) {
            shape
                .defaults
                .entry(table.clone())
                .or_default()
                .insert(column.clone(), v);
        }
        shape.columns.entry(table).or_default().push(column);
    }
    client
        .batch_execute("SELECT pg_advisory_unlock(724001)")
        .await?;
    drop(client);
    running.abort();
    Ok(shape)
}

/// `0` or `'normal'::text` as a value.
fn plain(default: &str) -> Option<Value> {
    match default.strip_prefix('\'') {
        Some(rest) => rest.split('\'').next().map(|t| json!(t)),
        None => default.parse::<i64>().ok().map(|n| json!(n)),
    }
}

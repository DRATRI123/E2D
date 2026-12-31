//! The database of the phone and the database of the server describe the same business.
mod server;
use bos_sync::tables::TABLES;
use server::common::shop;
use server::*;
use std::collections::BTreeMap;

/// Columns that one side has for itself.
const OWN: &[(&str, &str, &str)] = &[
    // The phone keeps a key for its search, and pictures in the row.
    ("phone", "files", "content"),
];

#[tokio::test(flavor = "multi_thread")]
async fn both_databases_have_the_same_columns() {
    let server = Server::start().await;
    let (raw, x) = (server.raw().await, shop("regular"));
    let phone = x.raw();
    let mut wrong = vec![];
    let names = TABLES
        .iter()
        .map(|t| t.name)
        .chain(["stock_balances", "batch_balances"]);
    for table in names {
        let mut st = phone
            .prepare("SELECT name,type,\"notnull\" OR pk>0 FROM pragma_table_xinfo(?1)")
            .unwrap();
        let here: BTreeMap<String, (String, bool)> = st
            .query_map([table], |r| {
                Ok((
                    r.get(0)?,
                    (r.get::<_, String>(1)?.to_uppercase(), r.get(2)?),
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let sql = "SELECT column_name::text,data_type::text,is_nullable='NO' FROM information_schema.columns
                   WHERE table_schema='public' AND table_name=$1";
        let there: BTreeMap<String, (String, bool)> = raw
            .query(sql, &[&table])
            .await
            .unwrap()
            .iter()
            .map(|r| (r.get(0), (r.get(1), r.get(2))))
            .collect();
        for (column, (kind, needed)) in &here {
            if OWN.contains(&("phone", table, column.as_str())) {
                continue;
            }
            let expected = match kind.as_str() {
                "INTEGER" => "bigint",
                "BLOB" => "bytea",
                _ => "text",
            };
            match there.get(column) {
                None => wrong.push(format!("{table}.{column}: not on the server")),
                Some((k, _)) if k != expected && !(k == "boolean" && kind == "INTEGER") => {
                    wrong.push(format!("{table}.{column}: {kind} and {k}"));
                }
                Some((_, n)) if n != needed => {
                    wrong.push(format!("{table}.{column}: needed {needed} and {n}"));
                }
                _ => {}
            }
        }
        // Every row on the server names its business.
        for column in there.keys().filter(|c| !here.contains_key(*c)) {
            if column != "org_id" {
                wrong.push(format!("{table}.{column}: not on the phone"));
            }
        }
    }
    assert!(wrong.is_empty(), "{:#?}", wrong);
}

/// A second start finds everything done, and an older server does not touch a newer database.
#[tokio::test(flavor = "multi_thread")]
async fn database_steps_run_once() {
    let server = Server::start().await;
    bos_storage_pg::Pg::open(&server.url).await.unwrap();
    let raw = server.raw().await;
    raw.batch_execute("INSERT INTO setup.steps (version,sha256) VALUES (999,'x')")
        .await
        .unwrap();
    let e = bos_storage_pg::Pg::open(&server.url).await.err().unwrap();
    assert!(matches!(e, bos_storage_pg::Error::NewerServer), "{e:?}");
}

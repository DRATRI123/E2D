//! Compares two databases table by table.
use bos_sync::tables::TABLES;
use rusqlite::Connection;
use std::collections::BTreeMap;

pub type Dump = BTreeMap<String, Vec<String>>;

/// Every row of every table that all devices share, and the totals.
pub fn dump(c: &Connection) -> Dump {
    let mut out = BTreeMap::new();
    let totals = [
        (
            "stock_balances",
            "warehouse_id,product_id,qty_e3,value_paise",
            "qty_e3<>0 OR value_paise<>0",
        ),
        (
            "batch_balances",
            "warehouse_id,batch_id,qty_e3",
            "qty_e3<>0",
        ),
        (
            "account_balances",
            "account_id,balance_paise",
            "balance_paise<>0",
        ),
        ("reservations", "item_id,product_id,qty_e3", "1"),
        (
            "cost_layers",
            "warehouse_id,product_id,sum(qty_e3),sum(value_paise)",
            "1 GROUP BY warehouse_id,product_id",
        ),
    ];
    let mut read = |name: &str, columns: &str, filter: &str| {
        let mut st = c
            .prepare(&format!(
                "SELECT json_array({columns}) FROM {name} WHERE {filter}"
            ))
            .unwrap();
        let mut rows: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        rows.sort();
        out.insert(name.to_string(), rows);
    };
    for t in TABLES {
        let mut st = c
            .prepare("SELECT name FROM pragma_table_xinfo(?1)")
            .unwrap();
        let all: Vec<String> = st
            .query_map([t.name], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        // Derived columns count too, apart from the copies in the change log.
        let used: Vec<String> = all
            .into_iter()
            .filter(|c| !["before_json", "after_json", "content"].contains(&c.as_str()))
            .collect();
        read(t.name, &used.join(","), "1");
    }
    for (name, columns, filter) in totals {
        read(name, columns, filter);
    }
    out
}

pub fn compare(a: &Dump, b: &Dump, skip: &[&str]) {
    for (name, rows) in a.iter().filter(|(n, _)| !skip.contains(&n.as_str())) {
        let other = &b[name];
        if rows != other {
            let only = |x: &Vec<String>, y: &Vec<String>| {
                x.iter()
                    .filter(|r| !y.contains(r))
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            panic!(
                "{name}: {} and {} rows\n here {:#?}\nthere {:#?}",
                rows.len(),
                other.len(),
                only(rows, other),
                only(other, rows)
            );
        }
    }
}

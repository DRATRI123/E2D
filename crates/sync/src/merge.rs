use crate::tables::{Mode, Rule, Table};
use crate::{Op, Row};
use serde_json::Value;

/// Two devices gave the same column different values.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub column: String,
    /// The value that stays for now.
    pub kept: Value,
    /// The value that came later.
    pub other: Value,
    /// A person has to decide. False: the rule decided, this is only for information.
    pub ask: bool,
}

/// What a change does to the row that is on the server.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merged {
    /// Columns to write.
    pub set: Row,
    pub conflicts: Vec<Conflict>,
    /// The column of a step that was already done by somebody else.
    pub already: Option<String>,
}

/// Merges a changed row into the current one, column by column. The sender's old value tells
/// whether it knew the current one. The phone clock plays no part.
pub fn merge(table: &Table, current: &Row, op: &Op) -> Merged {
    let mut out = Merged::default();
    let empty = Row::new();
    let (old, new) = (
        op.old.as_ref().unwrap_or(&empty),
        op.new.as_ref().unwrap_or(&empty),
    );
    for (column, value) in new {
        let c = column.as_str();
        if table.derived.contains(&c) || table.key.contains(&c) {
            continue;
        }
        let now = current.get(c).unwrap_or(&Value::Null);
        if now == value {
            // Doing a step twice is a second cancellation, not the same one. A repeated new row is.
            if table.rule(c) == Rule::Once && old.contains_key(c) && old.get(c) != Some(now) {
                out.already.get_or_insert(column.clone());
            }
            continue;
        }
        if old.get(c) == Some(now) {
            // Bills and payments themselves never change, whatever a device sends.
            if table.mode != Mode::Append || table.rule(c) != Rule::Ask {
                out.set.insert(column.clone(), value.clone());
            }
            continue;
        }
        match table.rule(c) {
            Rule::Latest => {
                out.set.insert(column.clone(), value.clone());
            }
            Rule::Once => {
                out.already.get_or_insert(column.clone());
            }
            _ if table.mode == Mode::Append => {}
            // Putting something away wins over editing it.
            _ if c == "archived" => {
                if value.as_i64() == Some(1) {
                    out.set.insert(column.clone(), value.clone());
                }
            }
            rule => out.conflicts.push(Conflict {
                column: column.clone(),
                kept: now.clone(),
                other: value.clone(),
                ask: rule == Rule::Ask,
            }),
        }
    }
    if out.already.is_some() {
        out.set.clear();
        out.conflicts.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::table;
    use proptest::prelude::*;
    use serde_json::json;

    fn row(v: Value) -> Row {
        v.as_object().unwrap().clone()
    }

    fn change(t: &str, old: Value, new: Value) -> Op {
        Op {
            table: t.into(),
            key: row(json!({"id":"1"})),
            old: Some(row(old)),
            new: Some(row(new)),
        }
    }

    #[test]
    fn different_columns_go_together_and_the_same_one_asks() {
        let t = table("parties").unwrap();
        let now = row(json!({"name":"Asha","phone":"2","address":"x","credit_limit_paise":5}));
        let m = merge(
            t,
            &now,
            &change("parties", json!({"address":"x"}), json!({"address":"y"})),
        );
        assert_eq!((m.set, m.conflicts.len()), (row(json!({"address":"y"})), 0));
        let m = merge(
            t,
            &now,
            &change("parties", json!({"phone":"1"}), json!({"phone":"3"})),
        );
        assert!(m.set.is_empty());
        assert_eq!(
            m.conflicts[0],
            Conflict {
                column: "phone".into(),
                kept: json!("2"),
                other: json!("3"),
                ask: true
            }
        );
        let m = merge(
            t,
            &now,
            &change(
                "parties",
                json!({"credit_limit_paise":1}),
                json!({"credit_limit_paise":9}),
            ),
        );
        assert!(!m.conflicts[0].ask);
    }

    #[test]
    fn a_step_happens_once_and_archive_wins() {
        let t = table("document_status").unwrap();
        let cancelled = row(json!({"cancelled_ms":10,"cancel_reason":"a","closed_ms":null}));
        for ms in [10, 20] {
            let op = change(
                "document_status",
                json!({"cancelled_ms":null,"cancel_reason":""}),
                json!({"cancelled_ms":ms,"cancel_reason":"b"}),
            );
            let m = merge(t, &cancelled, &op);
            assert_eq!(
                (m.already.as_deref(), m.set.len()),
                (Some("cancelled_ms"), 0)
            );
        }
        let t = table("products").unwrap();
        let kept = |now: i64, old: i64, new: i64| {
            merge(
                t,
                &row(json!({"archived":now})),
                &change("products", json!({"archived":old}), json!({"archived":new})),
            )
            .set
        };
        assert_eq!(kept(0, 0, 1).len(), 1);
        assert_eq!(kept(1, 1, 0).len(), 1);
    }

    #[test]
    fn posted_rows_never_change() {
        let t = table("payments").unwrap();
        let now = row(json!({"amount_paise":100}));
        for old in [100, 50] {
            let m = merge(
                t,
                &now,
                &change(
                    "payments",
                    json!({"amount_paise":old}),
                    json!({"amount_paise":1}),
                ),
            );
            assert_eq!(m, Merged::default());
        }
    }

    proptest! {
        /// Whatever arrives: no value is lost silently, and sending a change again adds nothing.
        #[test]
        fn nothing_is_lost(now in 0i64..4, old in 0i64..4, new in 0i64..4, col in prop::sample::select(vec!["name","selling_price_e4","purchase_price_e4"])) {
            let t = table("products").unwrap();
            let one = |v: i64| row(json!({ col: v }));
            let op = Op { table: "products".into(), key: row(json!({"id":"1"})), old: Some(one(old)), new: Some(one(new)) };
            let m = merge(t, &one(now), &op);
            let seen = m.set.get(col).is_some() || m.conflicts.iter().any(|c| c.other == json!(new)) || now == new;
            prop_assert!(seen);
            let mut after = one(now);
            after.extend(m.set.clone());
            prop_assert_eq!(merge(t, &after, &op).set, Row::new());
        }
    }
}

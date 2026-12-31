use super::*;
use crate::Op;

fn insert(table: &str, v: Value) -> Op {
    let new = v.as_object().unwrap().clone();
    let t = crate::tables::table(table).unwrap();
    let key = t
        .key
        .iter()
        .map(|k| (k.to_string(), new[*k].clone()))
        .collect();
    Op {
        table: table.into(),
        key,
        old: None,
        new: Some(new),
    }
}

fn update(table: &str, k: Value, old: Value, new: Value) -> Op {
    let row = |v: Value| v.as_object().unwrap().clone();
    Op {
        table: table.into(),
        key: row(k),
        old: Some(row(old)),
        new: Some(row(new)),
    }
}

fn sale(discount: i64) -> Vec<Op> {
    vec![
        insert(
            "documents",
            json!({"id":"d","doc_type":"tax_invoice","branch_id":"b","user_id":"u","payable_paise":900}),
        ),
        insert(
            "document_items",
            json!({"id":"i","document_id":"d","gross_paise":1000,"line_discount_paise":discount,"invoice_discount_paise":0,"cost_paise":600,"parts_json":"[{\"product\":\"q\",\"cost\":600}]"}),
        ),
        insert(
            "inventory_movements",
            json!({"id":"m","document_id":"d","kind":"sale","product_id":"p","value_paise":-600}),
        ),
        insert(
            "journal_entries",
            json!({"id":"e1","source_type":"document","source_id":"d"}),
        ),
        insert(
            "journal_lines",
            json!({"entry_id":"e1","line_no":1,"account_id":"sales"}),
        ),
        insert(
            "journal_entries",
            json!({"id":"e2","source_type":"document","source_id":"d"}),
        ),
        insert(
            "journal_lines",
            json!({"entry_id":"e2","line_no":1,"account_id":"stock"}),
        ),
    ]
}

fn facts(ops: &[Op]) -> Facts {
    let mut f = Facts {
        cost_accounts: ["stock".to_string()].into(),
        ..Default::default()
    };
    f.learn(ops);
    f
}

fn missing(role: Role, ops: &[Op]) -> Vec<Right> {
    let who = Access::of(role, Scope::All);
    needs(ops, &facts(ops))
        .into_iter()
        .filter(|n| !who.covers(n))
        .map(|n| n.right)
        .collect()
}

#[test]
fn a_cashier_sells_but_only_with_a_small_discount() {
    assert!(missing(Role::Cashier, &sale(100)).is_empty());
    assert_eq!(missing(Role::Cashier, &sale(150)), [Right::ChangePrice]);
    assert!(missing(Role::Owner, &sale(900)).is_empty());
    assert!(!missing(Role::ViewOnly, &sale(0)).is_empty());
}

#[test]
fn stock_and_ledger_rows_cannot_hide_behind_a_bill() {
    let mut ops = sale(0);
    ops.push(insert(
        "inventory_movements",
        json!({"id":"m2","document_id":"other","kind":"sale","product_id":"p"}),
    ));
    ops.push(insert(
        "journal_entries",
        json!({"id":"e3","source_type":"document","source_id":"other"}),
    ));
    assert_eq!(
        missing(Role::Cashier, &ops),
        [Right::AdjustStock, Right::Books]
    );
    let price = [update(
        "products",
        json!({"id":"p"}),
        json!({"selling_price_e4":5}),
        json!({"selling_price_e4":1}),
    )];
    assert_eq!(missing(Role::Cashier, &price), [Right::EditPrices]);
    let role = [update(
        "users",
        json!({"id":"u"}),
        json!({"role":"cashier"}),
        json!({"role":"owner"}),
    )];
    assert_eq!(missing(Role::Manager, &role), [Right::Staff]);
    let unknown = [Op {
        table: "secrets".into(),
        key: Row::new(),
        old: None,
        new: Some(Row::new()),
    }];
    assert_eq!(missing(Role::Cashier, &unknown), [Right::Staff]);
}

#[test]
fn a_cashier_never_receives_cost() {
    let mut ops = sale(0);
    ops.push(insert(
        "products",
        json!({"id":"p","name":"Neem","purchase_price_e4":4321}),
    ));
    ops.push(insert(
        "documents",
        json!({"id":"b","doc_type":"purchase_invoice","branch_id":"b","user_id":"u"}),
    ));
    ops.push(insert(
        "document_items",
        json!({"id":"bi","document_id":"b","taxable_paise":4321}),
    ));
    ops.push(insert(
        "item_batches",
        json!({"item_id":"bi","batch_id":"x"}),
    ));
    let who = Access::of(Role::Cashier, Scope::All);
    let seen = visible_ops(&ops, &who, &facts(&ops));
    let text = serde_json::to_string(&seen).unwrap();
    for secret in ["600", "4321", "stock", "purchase", "\"bi\""] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    assert!(text.contains("\"e1\"") && !text.contains("\"e2\""));
    assert_eq!(visible_ops(&ops, &Access::everything(), &facts(&ops)), ops);
}

#[test]
fn a_change_of_hidden_columns_only_is_not_sent() {
    let ops = [update(
        "products",
        json!({"id":"p"}),
        json!({"purchase_price_e4":1,"updated_ms":1}),
        json!({"purchase_price_e4":2,"updated_ms":2}),
    )];
    assert!(
        visible_ops(
            &ops,
            &Access::of(Role::Cashier, Scope::All),
            &Facts::default()
        )
        .is_empty()
    );
}

#[test]
fn branch_and_own_records() {
    let ops = sale(0);
    let f = facts(&ops);
    for (scope, seen) in [
        (Scope::Branch("b".into()), true),
        (Scope::Branch("c".into()), false),
        (Scope::Own("u".into()), true),
        (Scope::Own("v".into()), false),
    ] {
        let out = visible_ops(&ops, &Access::of(Role::Salesperson, scope), &f);
        assert_eq!(out.iter().any(|o| o.table == "documents"), seen);
        // The number on the shelf is right for everybody.
        assert!(out.iter().any(|o| o.table == "inventory_movements"));
    }
}

#[test]
fn roles_from_rows() {
    let user = json!({"id":"u","role":"cashier","scope":"all"});
    let custom = json!({"rights_json":"[\"sell\",\"buy\",\"from_the_future\"]","limits_json":"{\"discount_bp\":500}"});
    let a = Access::from_rows(user.as_object().unwrap(), None);
    assert!(a.has(Right::Sell) && !a.has(Right::SeeCost));
    let c = Access::from_rows(user.as_object().unwrap(), custom.as_object());
    assert_eq!(c.rights, [Right::Sell, Right::Buy, Right::SeeCost].into());
    assert_eq!(c.limits.discount_bp, Some(500));
    assert_ne!(a.view_key(), c.view_key());
    for r in Right::ALL {
        assert_eq!(Right::parse(&r.code()), Some(*r));
    }
    for r in Role::ALL {
        assert_eq!(Role::parse(&r.code()), Some(r));
    }
    assert!(
        Access::from_rows(json!({"role":"new_role"}).as_object().unwrap(), None)
            .rights
            .is_empty()
    );
}

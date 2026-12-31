//! Two businesses on one server never see or touch each other, not even with a changed app.
mod server;
use bos_storage_sqlite::*;
use bos_sync::wire::Outcome;
use bos_sync::{Event, Op};
use serde_json::{Value, json};
use server::common::shop_of;
use server::common::world::World;
use server::*;

fn world(seed: u64) -> World {
    let mut w = World::with(shop_of("regular", seed * 1000), seed, Costing::Average);
    for _ in 0..60 {
        let _ = w.step();
    }
    w
}

/// Below the app: the database itself shows and takes only rows of the business that is set.
#[tokio::test(flavor = "multi_thread")]
async fn the_database_keeps_businesses_apart() {
    let server = Server::start().await;
    let a = first_device(&server, world(1), "first").await;
    let b = first_device(&server, world(2), "second").await;
    let (org_a, org_b) = (session(&a.w.x).org, session(&b.w.x).org);
    let raw = server.raw().await;
    let sql = "SELECT n.nspname||'.'||c.relname, c.relrowsecurity AND c.relforcerowsecurity,
                 EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid=c.oid AND a.attname='org_id' AND NOT a.attisdropped)
               FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE c.relkind='r' AND n.nspname IN ('public','srv')";
    let tables: Vec<(String, bool, bool)> = raw
        .query(sql, &[])
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect();
    // These are needed before the business is known. They hold hashes and ids only.
    let open = [
        "orgs",
        "logins",
        "sessions",
        "invites",
        "setup_codes",
        "meta",
    ];
    let open: Vec<String> = open.iter().map(|t| format!("srv.{t}")).collect();
    raw.batch_execute("SET ROLE bos_app").await.unwrap();
    let mut filled = 0;
    for (name, protected, has_org) in &tables {
        assert_eq!(!protected, open.contains(name), "{name}");
        if !protected {
            continue;
        }
        let org = if *has_org { "org_id" } else { "id" };
        let set = |to: String| {
            let raw = &raw;
            async move {
                let sql = "SELECT set_config('app.org_id',$1,false)";
                raw.execute(sql, &[&to]).await.unwrap();
            }
        };
        let count = |filter: String| {
            let raw = &raw;
            async move {
                let sql = format!("SELECT count(*) FROM {name} WHERE {filter}");
                raw.query_one(&sql, &[]).await.unwrap().get::<_, i64>(0)
            }
        };
        set(String::new()).await;
        assert_eq!(count("true".into()).await, 0, "{name} without a business");
        set(org_a.clone()).await;
        filled += i32::from(count("true".into()).await > 0);
        assert_eq!(count(format!("{org}<>'{org_a}'")).await, 0, "{name}");
        // A row of the other business can be neither changed nor removed nor added.
        let change = format!("UPDATE {name} SET {org}={org} WHERE {org}='{org_b}'");
        if let Ok(n) = raw.execute(&change, &[]).await {
            assert_eq!(n, 0, "{name}");
        }
        let steal = format!(
            "INSERT INTO {name} SELECT (jsonb_populate_record(t, '{{\"{org}\":\"{org_b}\"}}')).* FROM {name} t LIMIT 1"
        );
        if count("true".into()).await > 0 {
            let e = raw.execute(&steal, &[]).await.unwrap_err();
            let e = e.as_db_error().unwrap().message().to_string();
            assert!(
                e.contains("row-level security") || e.contains("permission denied"),
                "{name}: {e}"
            );
        }
    }
    assert!(filled > 30, "only {filled} tables have rows");
}

fn event(d: &Device, n: u32, ops: Vec<Op>) -> Event {
    let (org, user, device, _) = d.w.x.s.own_ids().unwrap();
    let at = d.at();
    let audit = json!({
        "id": format!("audit-{n}"), "org_id": org, "user_id": user, "device_id": device,
        "action": "party.saved", "entity": "party", "entity_id": "x", "reason": "", "created_ms": at,
    });
    let audit = Op {
        table: "audit_logs".into(),
        key: serde_json::from_value(json!({"id": format!("audit-{n}")})).unwrap(),
        old: None,
        new: serde_json::from_value(audit).unwrap(),
    };
    let mut all = ops;
    all.push(audit);
    Event {
        id: format!("event-{n}"),
        schema: bos_sync::SCHEMA,
        device,
        user,
        base: d.w.x.s.connection().unwrap().cursor,
        made_ms: at,
        kind: "party.saved".into(),
        entity_id: "x".into(),
        reason: String::new(),
        blind: false,
        ops: all,
    }
}

/// Above the database: a changed app that names records of another business gets nowhere.
#[tokio::test(flavor = "multi_thread")]
async fn forged_changes_reach_no_other_business() {
    let server = Server::start().await;
    let a = first_device(&server, world(1), "first").await;
    let b = first_device(&server, world(2), "second").await;
    let (ids_a, ids_b) = (session(&a.w.x), session(&b.w.x));
    let read = |sql: &str| {
        a.w.x
            .raw()
            .query_row(sql, [], |r| r.get::<_, String>(0))
            .unwrap()
    };
    let party = read("SELECT id FROM parties LIMIT 1");
    let product = read("SELECT id FROM products LIMIT 1");
    let row = |v: Value| serde_json::from_value(v).unwrap();
    let edit = |table: &str, id: &str, old: Value, new: Value| Op {
        table: table.into(),
        key: row(json!({ "id": id })),
        old: Some(row(old)),
        new: Some(row(new)),
    };
    let add = |table: &str, id: &str, new: Value| Op {
        table: table.into(),
        key: row(json!({ "id": id })),
        old: None,
        new: Some(row(new)),
    };
    let user = |id: &str, org: &str| json!({"id": id, "org_id": org, "name": "Thief", "role": "owner", "scope": "all"});
    let forged = [
        vec![edit(
            "parties",
            &party,
            json!({"name": "P"}),
            json!({"name": "Stolen"}),
        )],
        vec![edit(
            "organizations",
            &ids_a.org,
            json!({"name": "A"}),
            json!({"name": "Stolen"}),
        )],
        vec![edit(
            "products",
            &product,
            json!({"archived": 0}),
            json!({"archived": 1}),
        )],
        vec![add("users", "thief", user("thief", &ids_a.org))],
        vec![edit(
            "users",
            &ids_a.user,
            json!({"name": "A"}),
            json!({"name": "Stolen"}),
        )],
        vec![edit(
            "devices",
            &ids_a.device,
            json!({"removed_ms": null}),
            json!({"removed_ms": 5}),
        )],
    ];
    let before = a.dump();
    let who = b.who(&server).await;
    for (n, ops) in forged.into_iter().enumerate() {
        let what = format!("{ops:?}");
        let e = event(&b, n as u32, ops);
        let ack = server.pg.push(&who, &[e]).await.unwrap().remove(0);
        assert_eq!(ack.outcome, Outcome::Refused, "{what}: {ack:?}");
        println!("{} {}", ack.reason, ack.detail);
        assert_ne!(ack.reason, "bad_format", "{what}");
    }
    // The same message without a forged part is fine, so nothing else was wrong with it.
    let honest = add(
        "parties",
        "own-party",
        json!({"id": "own-party", "org_id": ids_b.org, "name": "Own", "created_ms": 1, "updated_ms": 1}),
    );
    let ack = server
        .pg
        .push(&who, &[event(&b, 40, vec![honest])])
        .await
        .unwrap()
        .remove(0);
    assert_eq!(ack.outcome, Outcome::Accepted, "{ack:?}");
    // A record without an id would swallow the next one without an id.
    let nameless =
        json!({"id": "", "org_id": ids_b.org, "name": "Nobody", "created_ms": 1, "updated_ms": 1});
    let e = event(&b, 41, vec![add("parties", "", nameless)]);
    let ack = server.pg.push(&who, &[e]).await.unwrap().remove(0);
    assert_eq!(
        (ack.outcome, ack.reason.as_str()),
        (Outcome::Refused, "bad_format")
    );
    // In the name of a person or device of the other business.
    for (n, change) in ["user", "device"].iter().enumerate() {
        let mut e = event(&b, 50 + n as u32, vec![]);
        match *change {
            "user" => e.user = ids_a.user.clone(),
            _ => e.device = ids_a.device.clone(),
        }
        let ack = server.pg.push(&who, &[e]).await.unwrap().remove(0);
        assert_eq!(ack.outcome, Outcome::Refused, "{change}: {ack:?}");
    }
    // Reading: invitations, backups and pictures by the id of the other business.
    assert!(server.pg.invite(&who, &ids_a.user).await.is_err());
    let mut file = bos_security::backup::MAGIC.to_vec();
    file.extend([7; 100]);
    let backup = server
        .pg
        .put_backup(&a.who(&server).await, &file)
        .await
        .unwrap();
    assert!(server.pg.backup(&who, &backup.id).await.is_err());
    assert_eq!(server.pg.backups(&who).await.unwrap().len(), 0);
    // Nothing of the other business is in the feed either.
    let mut after = 0;
    loop {
        let p = server.pg.pull(&who, after, true).await.unwrap();
        let text = serde_json::to_string(&p.events).unwrap();
        for id in [&ids_a.org, &ids_a.user, &ids_a.device, &party, &product] {
            assert!(!text.contains(id.as_str()));
        }
        after = p.next;
        if p.next >= p.head {
            break;
        }
    }
    let mut a = a;
    a.sync(&server).await;
    server::common::compare::compare(&before, &a.dump(), &[]);
    same_on_server(&server, &a).await;
}

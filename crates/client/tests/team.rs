//! Staff, approvals, lost phones, long absences and a server from a backup.
mod net;
use bos_documents::DocStatus;
use bos_storage_sqlite::*;
use net::server::PASSWORD;
use net::server::common::compare::{compare, dump};
use net::server::common::*;
use net::*;
use std::sync::atomic::Ordering::SeqCst;

const DAY: i64 = 86_400_000;

fn soap(rupees: i64, stock: i64) -> (Shop, String) {
    let mut x = shop("unregistered");
    let p = x.product("Soap", rupees, rupees / 2, stock, "EXEMPT");
    (x, p)
}

fn bill(p: &Phone, product: &str, rupees: i64) -> BillInput {
    let s = p.s();
    BillInput {
        id: s.new_id(),
        lines: vec![BillLineInput {
            product_id: product.into(),
            qty_e3: 1000,
            unit_price_e4: rupees * 10_000,
            ..Default::default()
        }],
        payments: vec![cash(&s, rupees)],
        ..Default::default()
    }
}

fn sell(p: &Phone, product: &str, rupees: i64) -> BillRow {
    let b = bill(p, product, rupees);
    p.s().finalize_bill(&b).unwrap().row
}

fn code(e: Error) -> (&'static str, String) {
    e.code()
}

/// A price far below the usual one needs a yes from somebody who may do it.
#[test]
fn a_big_discount_needs_an_approval() {
    let net = Net::start();
    let (x, p) = soap(100, 50);
    let owner = net.first(x, "asha");
    let till = net.staff(&owner, "Ravi", "cashier", 3);
    // Up to 10 percent nobody has to ask.
    sell(&till, &p, 92);
    let cheap = bill(&till, &p, 60);
    let e = till.s().finalize_bill(&cheap).unwrap_err();
    let Error::NotAllowed { entity, needs } = e else {
        panic!("{e:?}")
    };
    assert_eq!(
        (entity.as_str(), needs[0].amount),
        (cheap.id.as_str(), 4000)
    );
    let needs: Vec<AskedNeed> = needs.into_iter().map(Into::into).collect();
    let ask = till
        .s()
        .ask_approval(&entity, &needs, "Soap for 60", "Old customer")
        .unwrap();
    // Nobody says yes to himself.
    let e = till.s().answer_approval(&ask, true, "").unwrap_err();
    assert_eq!(code(e).0, "not_allowed");
    till.sync();
    owner.sync();
    let open = owner.s().approvals(true).unwrap();
    assert_eq!(
        (
            open.len(),
            open[0].title.as_str(),
            open[0].asked_by.as_str()
        ),
        (1, "Soap for 60", "Ravi")
    );
    assert_eq!(
        (open[0].needs[0].right.as_str(), open[0].needs[0].amount),
        ("change_price", 4000)
    );
    // Still waiting: the bill cannot be made.
    assert!(till.s().finalize_bill(&cheap).is_err());
    owner.s().answer_approval(&ask, true, "ok").unwrap();
    owner.sync();
    till.sync();
    assert_eq!(till.s().approvals(false).unwrap()[0].answer, "approved");
    // Yes to 40 percent is no yes to 60 percent, and not to another bill.
    let mut cheaper = cheap.clone();
    cheaper.lines[0].unit_price_e4 = 400_000;
    cheaper.payments = vec![cash(&till.s(), 40)];
    assert!(till.s().finalize_bill(&cheaper).is_err());
    let made = till.s().finalize_bill(&cheap).unwrap().row;
    let again = bill(&till, &p, 60);
    assert!(till.s().finalize_bill(&again).is_err());
    till.sync();
    owner.sync();
    assert_eq!(owner.s().bill(&made.id).unwrap().row.number, made.number);
    assert!(owner.s().approvals(false).unwrap()[0].used);
    assert_eq!(till.s().sync_info().unwrap().refused, 0);
    assert!(owner.questions().is_empty());
}

/// What a changed app does without the right waits for the owner, or is shown to the owner.
#[test]
fn a_changed_app_does_not_get_past_the_server() {
    let net = Net::start();
    let (x, p) = soap(100, 50);
    let owner = net.first(x, "asha");
    let first = sell(&owner, &p, 100);
    owner.sync();
    let till = net.staff(&owner, "Ravi", "cashier", 3);
    // The app on this phone now believes that Ravi is the owner.
    till.tamper("UPDATE users SET role='owner'");
    let back = cash(&till.s(), 100);
    till.s()
        .cancel_bill(&first.id, "gone", Some(&back))
        .unwrap();
    let cheap = sell(&till, &p, 10);
    till.sync();
    owner.sync();
    // The cancellation did not happen anywhere else.
    assert_ne!(
        owner.s().bill(&first.id).unwrap().row.status,
        DocStatus::Cancelled
    );
    let held = owner.signed().held().unwrap();
    assert_eq!(
        (held.len(), held[0].reason.as_str(), held[0].kind.as_str()),
        (1, "not_allowed", "document.cancelled")
    );
    // The bill is real, and the owner is told about its price.
    assert_eq!(owner.s().bill(&cheap.id).unwrap().row.payable_paise, 1000);
    assert_eq!(owner.questions(), ["low_price"]);
    owner.signed().decide(&held[0].id, false).unwrap();
    assert!(owner.signed().held().unwrap().is_empty());
    till.sync();
    let refused = till.s().refused().unwrap();
    assert_eq!(refused.len(), 1);
    till.s().take_back(&refused[0].event_id).unwrap();
    till.sync();
    assert_ne!(
        till.s().bill(&first.id).unwrap().row.status,
        DocStatus::Cancelled
    );
    assert_eq!(till.s().check_data().unwrap(), []);
}

/// Roles: nobody makes himself or others bigger than he is.
#[test]
fn rights_cannot_grow() {
    let net = Net::start();
    let (x, _) = soap(100, 50);
    let owner = net.first(x, "asha");
    let admin = net.staff(&owner, "Bela", "administrator", 3);
    let till = net.staff(&owner, "Ravi", "cashier", 4);
    owner.sync();
    admin.sync();
    let find = |d: &Phone, name: &str| {
        let list = d.s().people().unwrap();
        list.into_iter()
            .find(|p| p.person.name == name)
            .unwrap()
            .person
    };
    // A cashier changes nobody, not even the own name.
    let mut me = find(&till, "Ravi");
    me.role = "manager".into();
    assert_eq!(
        code(till.s().save_person(&me).unwrap_err()).0,
        "not_allowed"
    );
    // An administrator makes everybody but an owner.
    let mut own = find(&admin, "Bela");
    own.role = "owner".into();
    assert_eq!(
        code(admin.s().save_person(&own).unwrap_err()).0,
        "not_allowed"
    );
    let boss = owner
        .s()
        .people()
        .unwrap()
        .into_iter()
        .find(|p| p.me)
        .unwrap()
        .person;
    assert_eq!(
        code(admin.s().set_person_left(&boss.id, true).unwrap_err()).0,
        "not_allowed"
    );
    // The last owner stays.
    assert_eq!(
        code(owner.s().set_person_left(&boss.id, true).unwrap_err()).0,
        "required"
    );
    let mut less = boss.clone();
    less.role = "cashier".into();
    assert_eq!(
        code(owner.s().save_person(&less).unwrap_err()).0,
        "required"
    );
    // An own role with an own limit, given to Ravi. His phone learns it by itself.
    let role = CustomRole {
        id: owner.s().new_id(),
        name: "Counter".into(),
        rights: ["sell", "receive_money", "sell_cancel"]
            .map(String::from)
            .to_vec(),
        limits: Limits {
            discount_bp: Some(500),
            ..Default::default()
        },
    };
    owner.s().save_custom_role(&role).unwrap();
    let mut ravi = find(&owner, "Ravi");
    ravi.role = "custom".into();
    ravi.role_id = Some(role.id.clone());
    owner.s().save_person(&ravi).unwrap();
    owner.sync();
    till.sync();
    let now = till.s().access().unwrap();
    assert_eq!((now.rights.len(), now.limits.discount_bp), (3, Some(500)));
    // Somebody who left is signed out everywhere.
    owner.s().set_person_left(&ravi.id, true).unwrap();
    owner.sync();
    till.try_sync().unwrap_err();
    assert!(!till.s().sync_info().unwrap().problem.is_empty());
}

/// A lost phone is signed out. The bills it still brings wait for the owner; none is lost.
#[test]
fn two_owners_cannot_both_step_back() {
    let net = Net::start();
    let (x, _) = soap(100, 50);
    let a = net.first(x, "asha");
    let b = net.staff(&a, "Bela", "owner", 3);
    a.sync();
    b.sync();
    // Both without a line, and each phone still sees the other owner.
    for d in [&a, &b] {
        let people = d.s().people().unwrap();
        let mut me = people.into_iter().find(|p| p.me).unwrap().person;
        me.role = "manager".into();
        d.s().save_person(&me).unwrap();
    }
    a.sync();
    b.sync();
    let info = b.s().sync_info().unwrap();
    assert_eq!((info.waiting, info.refused), (0, 1));
    let (id, reason): (String, String) = b
        .raw()
        .query_row(
            "SELECT event_id,reason FROM sync_outbox WHERE state='refused'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(reason, "last_owner");
    b.s().take_back(&id).unwrap();
    b.sync();
    a.sync();
    for d in [&a, &b] {
        let people = d.s().people().unwrap();
        let owners: Vec<_> = people
            .iter()
            .filter(|p| p.person.role == "owner")
            .map(|p| p.person.name.as_str())
            .collect();
        assert_eq!(owners, ["Bela"]);
    }
}

#[test]
fn a_removed_phone_brings_its_bills_to_the_owner() {
    let net = Net::start();
    let (x, p) = soap(100, 50);
    let owner = net.first(x, "asha");
    let till = net.staff(&owner, "Ravi", "cashier", 3);
    owner.sync();
    let id = owner
        .s()
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.person == "Ravi")
        .unwrap()
        .id;
    let (one, two) = (sell(&till, &p, 100), sell(&till, &p, 100));
    owner.s().remove_device(&id).unwrap();
    owner.sync();
    let e = till.try_sync().unwrap_err();
    assert_eq!(e.code(), "removed");
    let held = owner.signed().held().unwrap();
    assert_eq!(
        held.iter().map(|h| h.title.clone()).collect::<Vec<_>>(),
        [one.number.clone(), two.number.clone()]
    );
    owner.signed().decide(&held[0].id, true).unwrap();
    owner.signed().decide(&held[1].id, false).unwrap();
    owner.sync();
    assert_eq!(owner.s().bill(&one.id).unwrap().row.number, one.number);
    assert!(owner.s().bill(&two.id).is_err());
    assert_eq!(owner.s().product(&p).unwrap().stock_e3, 49_000);
    assert_eq!(owner.s().check_data().unwrap(), []);
    // It gets nothing new any more.
    sell(&owner, &p, 100);
    owner.sync();
    assert!(till.try_sync().is_err());
    assert_eq!(till.s().product(&p).unwrap().stock_e3, 48_000);
}

/// A phone without network for 90 days sends all its work and gets all the others did.
#[test]
fn a_phone_signs_in_again_as_itself() {
    let net = Net::start();
    let (x, p) = soap(100, 50);
    let owner = net.first(x, "asha");
    let till = net.staff(&owner, "Ravi", "cashier", 3);
    let row = sell(&till, &p, 100);
    // The server forgot all sign-ins.
    net.rt.block_on(async {
        let raw = net.server.raw().await;
        raw.batch_execute("SET ROLE bos_app; UPDATE srv.sessions SET ended_ms=1")
            .await
            .unwrap();
    });
    assert_eq!(till.try_sync().unwrap_err().code(), "not_signed_in");
    let again = |login: &str, password: &str| {
        let p = bos_client::Person {
            login: login.into(),
            password: password.into(),
        };
        bos_client::sign_in_again(&till.store, &till.client, &p)
    };
    assert_eq!(
        again("ravi", "wrong password").unwrap_err().code(),
        "wrong_password"
    );
    // Another person does not take over the phone of Ravi.
    assert_eq!(again("asha", PASSWORD).unwrap_err().code(), "not_allowed");
    again("ravi", PASSWORD).unwrap();
    till.sync();
    bos_client::sign_in_again(&owner.store, &owner.client, &who("asha")).unwrap();
    owner.sync();
    assert_eq!(owner.s().bill(&row.id).unwrap().row.number, row.number);
    assert_eq!(owner.s().devices().unwrap().len(), 2);
}

#[test]
fn ninety_days_offline() {
    let net = Net::start();
    let (x, p) = soap(100, 5000);
    let a = net.first(x, "asha");
    let b = net.next(&a, "asha", "", 2);
    let (mut at_a, mut at_b) = (0, 0);
    for day in 0..90 {
        for d in [&a, &b] {
            d.now.fetch_add(DAY, SeqCst);
        }
        net.server.now.fetch_add(DAY, SeqCst);
        sell(&a, &p, 100);
        at_a += 1;
        for _ in 0..1 + day % 4 {
            sell(&b, &p, 100);
            at_b += 1;
        }
        // Only one of them is ever online.
        if day % 10 == 0 {
            a.sync();
        }
    }
    assert_eq!(b.s().sync_info().unwrap().waiting, at_b);
    for d in [&b, &a, &b] {
        d.sync();
    }
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    assert_eq!(
        a.s().product(&p).unwrap().stock_e3,
        (5000 - at_a - at_b) * 1000
    );
}

/// The server is lost and comes back from an older backup. The phones bring the rest again.
#[test]
fn a_server_from_a_backup_gets_everything_again() {
    let net = Net::start();
    let (x, p) = soap(100, 500);
    let mut a = net.first(x, "asha");
    let mut b = net.next(&a, "asha", "", 2);
    for d in [&a, &b] {
        for _ in 0..5 {
            sell(d, &p, 100);
        }
        d.sync();
    }
    // This is the backup. Then work goes on, and all of it reaches the old server.
    let old = Net::with(
        bos_server::Options {
            tries_per_minute: 1000,
            ..Default::default()
        },
        Some(&net.server),
    );
    let mut late = vec![];
    for _ in 0..3 {
        for d in [&a, &b] {
            for _ in 0..4 {
                late.push(sell(d, &p, 100).number);
            }
            d.sync();
        }
    }
    a.sync();
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    let before = dump(&a.raw());
    let numbers = |d: &Phone| -> i64 {
        d.raw()
            .query_row("SELECT count(*) FROM documents", [], |r| r.get(0))
            .unwrap()
    };
    // The old server is gone. The administrator tells the new one that it was restored.
    old.rt.block_on(old.server.pg.restored()).unwrap();
    a.client = old.client();
    b.client = old.client();
    for d in [&a, &b, &a, &b] {
        d.sync();
    }
    assert_eq!(numbers(&a), 10 + 24);
    let skip = ["audit_logs"];
    compare(&before, &dump(&a.raw()), &skip);
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    // And it goes on.
    let last = sell(&b, &p, 100);
    b.sync();
    a.sync();
    assert_eq!(a.s().bill(&last.id).unwrap().row.number, last.number);
    assert!(!late.contains(&last.number));
}

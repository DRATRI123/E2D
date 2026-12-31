//! Pictures, backups on the server, and the daily work of the team, over the network.
mod net;
use bos_storage_sqlite::*;
use net::server::common::compare::{compare, dump};
use net::server::common::*;
use net::*;
use std::sync::atomic::Ordering::SeqCst;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a small picture";

fn sell(p: &Phone, product: &str, rupees: i64) -> BillRow {
    let mut s = p.s();
    let bill = BillInput {
        id: s.new_id(),
        lines: vec![BillLineInput {
            product_id: product.into(),
            qty_e3: 1000,
            unit_price_e4: rupees * 10_000,
            ..Default::default()
        }],
        payments: vec![cash(&s, rupees)],
        ..Default::default()
    };
    s.finalize_bill(&bill).unwrap().row
}

#[test]
fn pictures_reach_every_device_once() {
    let net = Net::start();
    let a = net.first(shop("unregistered"), "asha");
    let b = net.next(&a, "asha", "", 2);
    let logo = a.s().save_picture(PNG).unwrap();
    let mut look = a.s().doc_settings().unwrap();
    look.logo = logo.clone();
    a.s().set_doc_settings(&look).unwrap();
    // The other phone knows the name first and says honestly that the picture is not here yet.
    a.sync();
    b.sync();
    assert_eq!(b.s().doc_settings().unwrap().logo, logo);
    assert_eq!(b.s().picture(&logo).unwrap().as_deref(), Some(PNG));
    assert_eq!(b.s().wanted_pictures().unwrap(), Vec::<String>::new());
    assert_eq!(a.signed().space().unwrap().pictures, PNG.len() as i64);
    // Loading everything again keeps the pictures: this phone may be the only one that has them.
    let other = b.s().save_picture(b"\xFF\xD8\xFF another").unwrap();
    assert_eq!(b.s().load_again().unwrap_err().code().0, "not_sent");
    b.sync();
    b.s().load_again().unwrap();
    let kept: i64 = b
        .raw()
        .query_row(
            "SELECT count(*) FROM files WHERE length(content)>0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 2);
    b.sync();
    a.sync();
    assert!(a.s().picture(&other).unwrap().is_some());
    compare(&dump(&a.raw()), &dump(&b.raw()), &[]);
    // Something else under the name of a picture is not taken.
    assert!(
        b.s()
            .put_wanted_picture(&logo, b"\x89PNG\r\n\x1a\n false")
            .is_err()
    );
}

#[test]
fn a_new_phone_starts_from_a_backup_on_the_server() {
    let net = Net::start();
    let mut x = shop("unregistered");
    let p = x.product("Soap", 100, 50, 50, "EXEMPT");
    let a = net.first(x, "asha");
    let till = net.staff(&a, "Ravi", "cashier", 3);
    // Without a backup password nothing leaves the phone.
    assert!(a.s().set_server_backup(true).is_err());
    a.s().set_backup_password("a long password").unwrap();
    a.s().set_server_backup(true).unwrap();
    assert!(a.s().server_backup().unwrap().due);
    sell(&a, &p, 100);
    a.sync();
    let work = a.path.with_extension("to-server");
    a.signed().send_backup(&work).unwrap();
    assert!(!work.exists());
    assert!(!a.s().server_backup().unwrap().due);
    a.now.fetch_add(86_400_000, SeqCst);
    assert!(a.s().server_backup().unwrap().due);
    // Only the last three of each device are kept.
    for _ in 0..4 {
        a.signed().send_backup(&work).unwrap();
    }
    let list = a.signed().backups().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(till.signed().backups().unwrap_err().code(), "not_allowed");
    assert_eq!(
        till.signed()
            .get_backup(&list[0].id, &work)
            .unwrap_err()
            .code(),
        "not_allowed"
    );
    assert!(!work.exists());

    // A phone that opens the backup is not the old device: it speaks to no server by itself.
    let file = a.path.with_extension("from-server");
    a.signed().get_backup(&list[0].id, &file).unwrap();
    let (path, e) = (temp_db(), env(77));
    let mut s = open(&path, &e);
    let info = prepare_restore(&file, "a long password", &path, &KEY, Box::new(e.clone())).unwrap();
    assert_eq!((info.documents > 0, info.problems), (true, 0));
    s.finish_restore(Box::new(e.clone())).unwrap();
    let info = s.sync_info().unwrap();
    assert_eq!(info.state, LinkState::Off);
    assert_eq!(info.server, a.s().sync_info().unwrap().server);
    let c = s.connection().unwrap();
    assert_eq!(
        (c.access_token.as_str(), c.refresh_token.as_str()),
        ("", "")
    );
    // To work with the others it puts its data aside and signs in.
    let phone = Phone::new(
        Shop {
            s,
            env: e.clone(),
            path,
        },
        net.client(),
    );
    let sign_in = || {
        bos_client::join(
            &phone.store,
            &phone.client,
            &net.code(""),
            &who("asha"),
            "New",
        )
    };
    assert_eq!(sign_in().unwrap_err().code(), "already_set_up");
    phone.s().start_empty(Box::new(e.clone())).unwrap();
    sign_in().unwrap();
    phone.sync();
    a.sync();
    compare(&dump(&a.raw()), &dump(&phone.raw()), &[]);
    sell(&phone, &p, 100);
    phone.sync();
    a.sync();
    compare(&dump(&a.raw()), &dump(&phone.raw()), &[]);
    // The data from before is still there.
    assert!(phone.s().backup_state().unwrap().can_undo_restore);
}

#[test]
fn attendance_tasks_and_targets() {
    let net = Net::start();
    let mut x = shop("unregistered");
    let p = x.product("Soap", 100, 50, 50, "EXEMPT");
    let owner = net.first(x, "asha");
    let till = net.staff(&owner, "Ravi", "cashier", 3);
    owner.sync();
    let id = |d: &Phone, name: &str| {
        let all = d.s().people().unwrap();
        all.into_iter()
            .find(|p| p.person.name == name)
            .unwrap()
            .person
            .id
    };
    let (ravi, today) = (id(&owner, "Ravi"), till.s().today());
    let boss = owner
        .s()
        .people()
        .unwrap()
        .into_iter()
        .find(|p| p.me)
        .unwrap()
        .person
        .id;

    // Ravi marks his own day once. He changes neither it nor the day of somebody else.
    till.s()
        .mark_attendance(&ravi, today, "present", "")
        .unwrap();
    assert_eq!(
        till.s()
            .mark_attendance(&ravi, today, "half", "")
            .unwrap_err()
            .code()
            .0,
        "not_allowed"
    );
    assert_eq!(
        till.s()
            .mark_attendance(&boss, today, "absent", "")
            .unwrap_err()
            .code()
            .0,
        "not_allowed"
    );
    let tomorrow = today.add_days(1);
    assert!(
        owner
            .s()
            .mark_attendance(&ravi, tomorrow, "leave", "")
            .is_err()
    );
    till.sync();
    owner.sync();
    owner
        .s()
        .mark_attendance(&ravi, today, "half", "left at two")
        .unwrap();
    owner.sync();
    till.sync();
    let row = till
        .s()
        .attendance(today)
        .unwrap()
        .into_iter()
        .find(|r| r.user_id == ravi)
        .unwrap();
    assert_eq!(
        (row.state.as_str(), row.note.as_str()),
        ("half", "left at two")
    );
    let month = today.to_string()[..7].to_string();
    let sum = &owner.s().attendance_month(&month).unwrap()[0];
    assert_eq!((sum.present, sum.half), (0, 1));

    // A task for Ravi, late since yesterday.
    let task = Task {
        id: owner.s().new_id(),
        title: "Clean the shelf".into(),
        for_user: Some(ravi.clone()),
        due_on: Some(today.add_days(-1)),
        ..Default::default()
    };
    owner.s().save_task(&task).unwrap();
    let own = Task {
        id: owner.s().new_id(),
        title: "Pay rent".into(),
        for_user: Some(boss),
        ..Default::default()
    };
    owner.s().save_task(&own).unwrap();
    owner.sync();
    till.sync();
    let mine = till.s().tasks(true, false).unwrap();
    assert_eq!(
        (mine.len(), mine[0].task.title.as_str(), mine[0].late),
        (1, "Clean the shelf", true)
    );
    till.s().finish_task(&task.id, true).unwrap();
    till.sync();
    owner.sync();
    let done = owner.s().tasks(false, true).unwrap();
    assert_eq!((done.len(), done[0].done_by.as_str()), (1, "Ravi"));

    // Targets, and what was billed.
    owner.s().set_target(Some(&ravi), &month, 500_000).unwrap();
    owner.s().set_target(None, &month, 900_000).unwrap();
    assert_eq!(
        till.s().set_target(None, &month, 1).unwrap_err().code().0,
        "not_allowed"
    );
    sell(&till, &p, 100);
    sell(&owner, &p, 100);
    till.sync();
    owner.sync();
    let t = owner.s().targets(&month).unwrap();
    assert_eq!((t[0].target_paise, t[0].billed_paise), (900_000, 20_000));
    let r = t.iter().find(|r| r.name == "Ravi").unwrap();
    assert_eq!((r.target_paise, r.billed_paise), (500_000, 10_000));
    assert!(owner.s().targets("2026-13").is_err());

    // The owner sees who did what. The cashier does not.
    let log = owner.s().activity(Some(&ravi), None, 50).unwrap();
    assert!(
        log.iter()
            .any(|l| l.event == "task.done" && l.title == "Clean the shelf")
    );
    assert!(log.iter().all(|l| l.person == "Ravi"));
    let next = owner.s().activity(None, Some(&log[0].id), 5).unwrap();
    assert!(next.iter().all(|l| l.id < log[0].id));
    assert_eq!(
        till.s().activity(None, None, 5).unwrap_err().code().0,
        "not_allowed"
    );
}

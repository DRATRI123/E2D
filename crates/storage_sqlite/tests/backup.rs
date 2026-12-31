//! SPEC scenario 14: back up, lose the phone, restore, continue with safe numbers.
mod common;
use bos_domain::Qty;
use bos_storage_sqlite::*;
use common::*;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PASSWORD: &str = "neem and tulsi";

fn code<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().code().0
}

fn sell(x: &mut Shop, product: &str) -> String {
    let mut b = x.bill(None, &[(product, 1, 100)]);
    b.payments = vec![cash(&x.s, 105)];
    x.s.finalize_bill(&b).unwrap().row.number
}

fn backup_to(x: &Shop) -> PathBuf {
    let to = x.path.with_file_name("shop.bosbackup");
    x.s.backup_job().unwrap().run(&to).unwrap();
    to
}

fn prepare(x: &Shop, file: &Path, secret: &str) -> Result<BackupInfo> {
    prepare_restore(file, secret, &x.path, &KEY, Box::new(x.env.clone()))
}

#[test]
fn scenario_14_restore_on_a_new_phone() {
    let mut old = shop("regular");
    let p = old.product("Neem", 100, 60, 10, "GST5");
    assert_eq!(code(old.s.backup_job().map(|_| ())), "no_backup_password");
    assert_eq!(code(old.s.set_backup_password("short")), "weak_password");
    let recovery = old.s.set_backup_password(PASSWORD).unwrap();
    old.s.set_pin("", "4821").unwrap();
    sell(&mut old, &p);
    let file = old.path.with_file_name("shop.bosbackup");
    let made = old.s.backup_job().unwrap().run(&file).unwrap();
    assert_eq!(
        (made.documents, made.products, made.business.as_str()),
        (1, 1, "Asha Ayurved")
    );
    // Nothing readable in the file, and no work files left.
    let bytes = std::fs::read(&file).unwrap();
    for word in ["SQLite format", "Asha", "Neem"] {
        assert!(
            !bytes.windows(word.len()).any(|w| w == word.as_bytes()),
            "{word}"
        );
    }
    assert!(!file.with_extension("part").exists());
    // These bills were made after the backup and are lost with the phone.
    assert_eq!(sell(&mut old, &p), "A1/26-27/00002");

    // Another phone with another database key.
    let path = temp_db();
    let env = env(99);
    let key = [9; 32];
    let mut s = Store::open(&path, &key, Box::new(env.clone())).unwrap();
    let get = |secret: &str| prepare_restore(&file, secret, &path, &key, Box::new(env.clone()));
    assert_eq!(code(get("wrong password")), "wrong_backup_password");
    let seen = get(&recovery).unwrap();
    assert_eq!(
        (&seen.business, seen.documents, seen.problems),
        (&made.business, 1, 0)
    );
    assert!(
        s.business().unwrap().is_none(),
        "nothing changes before the owner says yes"
    );
    s.finish_restore(Box::new(env.clone())).unwrap();

    assert!(!s.has_pin().unwrap(), "the PIN belongs to the old phone");
    assert_eq!(s.product(&p).unwrap().stock_e3, 9_000);
    assert_eq!(s.check_data().unwrap(), []);
    let mut b = old.bill(None, &[(&p, 1, 100)]);
    b.payments = vec![cash(&s, 105)];
    let number = s.finalize_bill(&b).unwrap().row.number;
    // Never A1/26-27/00002 again, and still at most 16 characters.
    assert!(
        number.ends_with("/26-27/00001") && !number.starts_with("A1"),
        "{number}"
    );
    assert_eq!(number.len(), 15);
    // Backups go on with the same password and need no new setup.
    assert!(s.backup_state().unwrap().password_set);
    let second = path.with_file_name("again.bosbackup");
    assert_eq!(s.backup_job().unwrap().run(&second).unwrap().documents, 2);
    prepare_restore(&second, PASSWORD, &path, &key, Box::new(env)).unwrap();
    drop(s);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn restore_keeps_the_current_data_and_can_be_undone() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    x.s.set_backup_password(PASSWORD).unwrap();
    sell(&mut x, &p);
    let file = backup_to(&x);
    sell(&mut x, &p);
    x.s.set_pin("", "4821").unwrap();
    let env = || Box::new(x.env.clone());
    assert_eq!(code(x.s.finish_restore(env())), "not_found");
    prepare(&x, &file, PASSWORD).unwrap();
    x.s.finish_restore(env()).unwrap();
    assert_eq!((x.stock(&p), count(&x.raw(), "documents")), (9, 1));
    assert!(x.s.has_pin().unwrap(), "this phone keeps its own PIN");
    assert!(x.s.backup_state().unwrap().can_undo_restore);
    let after = sell(&mut x, &p);
    assert!(!after.starts_with("A1"));

    x.s.undo_restore(Box::new(x.env.clone())).unwrap();
    assert_eq!((x.stock(&p), count(&x.raw(), "documents")), (8, 2));
    assert_eq!(sell(&mut x, &p), "A1/26-27/00003");
    // And back again: the bill made in between is still there.
    x.s.undo_restore(Box::new(x.env.clone())).unwrap();
    assert_eq!((x.stock(&p), count(&x.raw(), "documents")), (8, 2));
    assert!(
        x.s.bills(&BillFilter::default(), None, 9)
            .unwrap()
            .iter()
            .any(|b| b.number == after)
    );
    x.assert_sound();
}

#[test]
fn damaged_files_are_refused() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    x.s.set_backup_password(PASSWORD).unwrap();
    sell(&mut x, &p);
    let file = backup_to(&x);
    let good = std::fs::read(&file).unwrap();
    let mut flipped = good.clone();
    flipped[good.len() / 2] ^= 1;
    let mut head = good.clone();
    head[60] ^= 1;
    for (bad, expected) in [
        (&good[..good.len() - 100], "backup_damaged"),
        (&good[..50], "backup_damaged"),
        (&flipped[..], "backup_damaged"),
        (&b"PK holiday photo"[..], "backup_damaged"),
        (&head[..], "wrong_backup_password"),
    ] {
        std::fs::write(&file, bad).unwrap();
        assert_eq!(code(prepare(&x, &file, PASSWORD)), expected);
        assert!(!x.path.with_file_name("restore").exists());
    }
    assert_eq!(x.stock(&p), 9);
    // A new password does not open older files.
    std::fs::write(&file, &good).unwrap();
    x.s.set_backup_password("another password").unwrap();
    assert_eq!(
        code(prepare(&x, &file, "another password")),
        "wrong_backup_password"
    );
    prepare(&x, &file, PASSWORD).unwrap();
}

#[test]
fn a_backup_from_r1_data_can_be_restored() {
    // An R1 database gets its key as a backup file would, then opens with the new structure.
    let path = temp_db();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/r1_shop.db"),
        &path,
    )
    .unwrap();
    let env = env(5);
    let mut x = Shop {
        s: open(&path, &env),
        env,
        path,
    };
    x.s.set_backup_password(PASSWORD).unwrap();
    let file = backup_to(&x);
    let i = prepare(&x, &file, PASSWORD).unwrap();
    assert_eq!((i.documents, i.problems), (60, 0));
}

/// Child process: backs up and restores until it is killed.
#[test]
fn crash_child() {
    let Ok(path) = std::env::var("BOS_RESTORE_DB") else {
        return;
    };
    let env = env(std::process::id() as u64);
    let mut x = Shop {
        s: open(path.as_ref(), &env),
        env,
        path: path.into(),
    };
    let p = x.s.products("", None, 1).unwrap()[0].id.clone();
    println!("ready");
    loop {
        x.s.adjust_stock(&p, Qty::whole(3), "refill").unwrap();
        sell(&mut x, &p);
        let file = backup_to(&x);
        prepare(&x, &file, PASSWORD).unwrap();
        x.s.finish_restore(Box::new(x.env.clone())).unwrap();
        println!("restored");
    }
}

#[test]
fn killing_the_app_during_restore_keeps_the_data() {
    let mut x = shop("regular");
    let p = x.product("Neem", 100, 60, 10, "GST5");
    x.s.set_backup_password(PASSWORD).unwrap();
    sell(&mut x, &p);
    let mut wait_ms = 3;
    for _ in 0..14 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_child", "--nocapture"])
            .env("BOS_RESTORE_DB", &x.path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        while !lines.next().unwrap().unwrap().contains("ready") {}
        std::thread::sleep(std::time::Duration::from_millis(wait_ms));
        wait_ms = wait_ms * 7 / 5 + 11;
        child.kill().unwrap();
        child.wait().unwrap();
        let s = open(&x.path, &x.env);
        assert_eq!(s.business().unwrap().unwrap().name, "Asha Ayurved");
        assert_eq!(s.check_data().unwrap(), []);
        let raw = x.raw();
        assert!(count(&raw, "documents") >= 1);
        let ok: String = raw
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ok, "ok");
    }
}

//! The very first opening of a database in a process, from many threads at once.
//! The app does this when a background job and a screen start together.
mod common;
use std::process::Command;
use std::sync::Barrier;

const CHILD: &str = "BOS_FIRST_OPEN_CHILD";

#[test]
fn many_threads_open_their_first_database_together() {
    if std::env::var_os(CHILD).is_some() {
        let start = Barrier::new(8);
        std::thread::scope(|s| {
            for n in 0..8 {
                let start = &start;
                s.spawn(move || {
                    let (path, env) = (common::temp_db(), common::env(n));
                    start.wait();
                    drop(common::open(&path, &env));
                    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
                });
            }
        });
        return;
    }
    // Only the first opening in a process is special, so each try needs a new process.
    let me = std::env::current_exe().unwrap();
    for n in 0..25 {
        let done = Command::new(&me).env(CHILD, "1").output().unwrap();
        assert!(
            done.status.success(),
            "try {n}: {}",
            String::from_utf8_lossy(&done.stdout)
        );
    }
}

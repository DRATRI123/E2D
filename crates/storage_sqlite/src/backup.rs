//! Encrypted backup to one file, and restore. See docs/adr/0004.
use crate::capture;
use crate::db::{Change, Env, hex, open_file, rows_json};
use crate::setup::put_setting;
use crate::{Error, Result, Store};
use bos_security::backup::{HEADER_LEN, Header, new_key, unlock};
use bos_sync::access::Right;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Settings that belong to this phone and not to the business.
const OF_THIS_PHONE: &str = "('pin_hash','pin_failed','pin_last_try_ms','ui.backup_folder')";

/// Everything needed to write a backup without holding up the app.
pub struct BackupJob {
    path: PathBuf,
    key: [u8; 32],
    data_key: [u8; 32],
    locks: Vec<u8>,
    now: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupInfo {
    pub business: String,
    pub made_ms: i64,
    pub documents: i64,
    pub products: i64,
    pub parties: i64,
    /// Date of the newest document, empty when there is none.
    pub last_date: String,
    /// Differences found by the data check. Zero is normal.
    pub problems: u32,
}

#[derive(Debug, Clone, Default)]
pub struct BackupState {
    pub password_set: bool,
    /// Time of the last backup that was checked after saving.
    pub last_ms: Option<i64>,
    /// The data from before the last restore is still here.
    pub can_undo_restore: bool,
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

fn damaged(why: &str) -> Error {
    Error::BackupDamaged(why.into())
}

/// Copies the whole database into a new file with another key.
fn export(conn: &Connection, to: &Path, key: &[u8; 32]) -> Result<()> {
    let to = to.to_str().ok_or(Error::Invalid("path"))?;
    conn.execute(
        &format!("ATTACH DATABASE ?1 AS copy KEY \"x'{}'\"", hex(key)),
        [to],
    )?;
    let done = conn
        .query_row("SELECT sqlcipher_export('copy')", [], |_| Ok(()))
        .map_err(Error::from);
    conn.execute_batch("DETACH DATABASE copy")?;
    done?;
    File::open(to)?.sync_all()?;
    Ok(())
}

/// Every page has the right checksum and the structure is whole.
fn check_file(conn: &Connection) -> Result<()> {
    let mut st = conn.prepare("PRAGMA cipher_integrity_check")?;
    if st.query([])?.next()?.is_some() {
        return Err(damaged("page"));
    }
    let ok: String = conn.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if ok == "ok" {
        Ok(())
    } else {
        Err(damaged("structure"))
    }
}

fn info(conn: &Connection, made_ms: i64) -> Result<BackupInfo> {
    let count = |t: &str| conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0));
    Ok(BackupInfo {
        business: conn
            .query_row("SELECT name FROM organizations", [], |r| r.get(0))
            .optional()?
            .ok_or_else(|| damaged("no business"))?,
        made_ms,
        documents: count("documents")?,
        products: count("products")?,
        parties: count("parties")?,
        last_date: conn.query_row(
            "SELECT coalesce(max(doc_date),'') FROM documents",
            [],
            |r| r.get(0),
        )?,
        problems: 0,
    })
}

/// Copies the rest of a file and returns its length and SHA-256.
fn copy_hashed(from: &mut impl Read, to: &mut impl Write) -> Result<(u64, [u8; 32])> {
    let (mut hash, mut length, mut buffer) = (Sha256::new(), 0, vec![0; 1 << 16]);
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            return Ok((length, hash.finalize().into()));
        }
        hash.update(&buffer[..n]);
        to.write_all(&buffer[..n])?;
        length += n as u64;
    }
}

/// Reads the header, checks the body and writes it to `to`.
fn unpack(file: &Path, to: &Path) -> Result<Header> {
    let mut from = File::open(file)?;
    let mut head = [0; HEADER_LEN];
    from.read_exact(&mut head).map_err(|_| damaged("header"))?;
    let header = Header::parse(&head)?;
    if copy_hashed(&mut from, &mut File::create(to)?)? != (header.body_len, header.body_sha256) {
        return Err(damaged("length"));
    }
    Ok(header)
}

impl BackupJob {
    /// Writes the backup and then opens it again to prove that it works.
    pub fn run(&self, to: &Path) -> Result<BackupInfo> {
        let work = to.with_extension("part");
        let done = self.write(to, &work);
        let _ = fs::remove_file(&work);
        if done.is_err() {
            let _ = fs::remove_file(to);
        }
        done
    }

    fn write(&self, to: &Path, work: &Path) -> Result<BackupInfo> {
        let _ = fs::remove_file(work);
        {
            // A second connection sees one moment of the data while the app goes on working.
            let conn = open_file(&self.path, &self.key)?;
            conn.busy_timeout(std::time::Duration::from_secs(10))?;
            export(&conn, work, &self.data_key)?;
            // A backup opens no door to the server.
            let copy = open_file(work, &self.data_key)?;
            copy.execute(
                "DELETE FROM sync_state WHERE key IN ('access_token','refresh_token')",
                [],
            )?;
            copy.close().map_err(|(_, e)| e)?;
        }
        let mut out = File::create(to)?;
        out.write_all(&[0; HEADER_LEN])?;
        let (body_len, body_sha256) = copy_hashed(&mut File::open(work)?, &mut out)?;
        let header = Header {
            locks: self.locks.clone(),
            made_ms: self.now,
            body_len,
            body_sha256,
        };
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&header.to_bytes())?;
        out.sync_all()?;

        fs::remove_file(work)?;
        unpack(to, work)?;
        let copy = open_file(work, &self.data_key).map_err(|_| damaged("key"))?;
        check_file(&copy)?;
        info(&copy, self.now)
    }
}

/// Folder beside the database where a restore is prepared. The app never opens it.
fn work_dir(db: &Path) -> PathBuf {
    db.with_file_name("restore")
}

fn prepared_db(db: &Path) -> PathBuf {
    work_dir(db).join("shop.db")
}

fn safety_copy(db: &Path) -> PathBuf {
    db.with_extension("before-restore.bak")
}

/// Opens and checks a backup and prepares it for this phone. Current data is not touched.
pub fn prepare_restore(
    file: &Path,
    secret: &str,
    db: &Path,
    key: &[u8; 32],
    env: Box<dyn Env>,
) -> Result<BackupInfo> {
    let dir = work_dir(db);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let done = (|| {
        let body = dir.join("body");
        let header = unpack(file, &body)?;
        let data_key = unlock(&header.locks, secret)?;
        {
            let conn = open_file(&body, &data_key).map_err(|_| damaged("key"))?;
            check_file(&conn)?;
            export(&conn, &prepared_db(db), key)?;
        }
        fs::remove_file(&body)?;
        // Opening also brings an older backup to the current structure.
        let store = Store::open(&prepared_db(db), key, env)?;
        // Two phones must never speak to a server as the same device.
        capture::unlink(&store.conn)?;
        let mut i = info(&store.conn, header.made_ms)?;
        i.problems = store.check_data()?.len() as u32;
        Ok(i)
    })();
    if done.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    done
}

impl Store {
    pub(crate) fn local(&self, key: &str) -> Result<Option<String>> {
        let sql = "SELECT value FROM local_settings WHERE key=?1";
        Ok(self.conn.query_row(sql, [key], |r| r.get(0)).optional()?)
    }

    pub fn backup_state(&self) -> Result<BackupState> {
        Ok(BackupState {
            password_set: self.local("backup_key")?.is_some(),
            last_ms: self.local("backup_last_ms")?.and_then(|v| v.parse().ok()),
            can_undo_restore: safety_copy(&self.path).exists(),
        })
    }

    /// Sets or changes the password for new backups and gives the new recovery key. Older
    /// files keep their own password.
    pub fn set_backup_password(&mut self, password: &str) -> Result<String> {
        self.context()?;
        let k = new_key(password, || self.env.random())?;
        let tx = self.conn.transaction()?;
        put_setting(&tx, "backup_key", &hex(&k.data_key))?;
        put_setting(&tx, "backup_locks", &hex(&k.locks))?;
        tx.commit()?;
        Ok(k.recovery_key)
    }

    pub fn backup_job(&self) -> Result<BackupJob> {
        // The phone of a cashier holds only a part of the business.
        self.may_look(Right::Settings)?;
        let bytes = |key: &str| -> Result<Vec<u8>> {
            self.local(key)?
                .and_then(|v| unhex(&v))
                .ok_or(Error::NoBackupPassword)
        };
        Ok(BackupJob {
            path: self.path.clone(),
            key: self.key,
            data_key: bytes("backup_key")?
                .try_into()
                .map_err(|_| Error::NoBackupPassword)?,
            locks: bytes("backup_locks")?,
            now: self.env.now_ms(),
        })
    }

    /// Called when the file has reached the place that the owner chose.
    pub fn backup_saved(&self, made_ms: i64) -> Result<()> {
        put_setting(&self.conn, "backup_last_ms", &made_ms.to_string())
    }

    /// Replaces the current data by the prepared backup. The current data stays as a safety copy.
    pub fn finish_restore(&mut self, env: Box<dyn Env>) -> Result<()> {
        self.swap_in(env, true)
    }

    /// Goes back to the data from before the last restore. What was restored becomes the
    /// safety copy, so nothing is lost.
    pub fn undo_restore(&mut self, env: Box<dyn Env>) -> Result<()> {
        let dir = work_dir(&self.path);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        fs::copy(safety_copy(&self.path), prepared_db(&self.path))?;
        self.swap_in(env, false)
    }

    /// Puts the data of this phone aside as the safety copy and starts empty, to load a business
    /// from a server. [`Store::undo_restore`] goes back.
    pub fn start_empty(&mut self, env: Box<dyn Env>) -> Result<()> {
        if self.sync_info()?.waiting > 0 {
            return Err(Error::NotSent);
        }
        let dir = work_dir(&self.path);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        drop(open_file(&prepared_db(&self.path), &self.key)?);
        self.swap_in(env, false)
    }

    fn swap_in(&mut self, env: Box<dyn Env>, new_device: bool) -> Result<()> {
        let (db, key, next) = (self.path.clone(), self.key, prepared_db(&self.path));
        if !next.exists() {
            return Err(Error::NotFound("backup"));
        }
        let mut new = Store::open(&next, &key, env)?;
        new.take_phone_settings(self)?;
        if new_device {
            new.use_new_series(self.ctx.as_ref().map(|c| c.series.as_str()))?;
        }
        let Store { conn, env, .. } = new;
        close(conn)?;
        File::open(&next)?.sync_all()?;

        let has_data = self.ctx.is_some();
        let current = std::mem::replace(&mut self.conn, Connection::open_in_memory()?);
        let swapped = (|| -> Result<()> {
            close(current)?;
            if has_data {
                let safe = safety_copy(&db);
                let part = safe.with_extension("part");
                fs::copy(&db, &part)?;
                File::open(&part)?.sync_all()?;
                fs::rename(&part, &safe)?;
            }
            // A left-over journal would be applied to the wrong file. It is empty after closing.
            for end in ["-wal", "-shm"] {
                let mut name = db.clone().into_os_string();
                name.push(end);
                let _ = fs::remove_file(name);
            }
            // One step for the file system: after a power cut either the old or the new data is there.
            fs::rename(&next, &db)?;
            if let Some(dir) = db.parent() {
                File::open(dir)?.sync_all()?;
            }
            Ok(())
        })();
        // The old data opens again when something failed before the rename.
        *self = Store::open(&db, &key, env)?;
        let _ = fs::remove_dir_all(work_dir(&db));
        swapped
    }

    fn take_phone_settings(&mut self, old: &Store) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!("DELETE FROM local_settings WHERE key IN {OF_THIS_PHONE}"),
            [],
        )?;
        let mut st = old.conn.prepare(&format!(
            "SELECT key,value FROM local_settings WHERE key IN {OF_THIS_PHONE}"
        ))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            put_setting(&tx, &r.get::<_, String>(0)?, &r.get::<_, String>(1)?)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The lost phone may have used more numbers than the backup knows. A restored copy
    /// therefore numbers its documents with letters that were never used.
    fn use_new_series(&mut self, also_used: Option<&str>) -> Result<()> {
        const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let id = self.action(|a| {
            let mut st = a.tx.prepare("SELECT series FROM devices")?;
            let mut used = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            used.extend(also_used.map(String::from));
            let series = loop {
                let s: String =
                    a.env.random()[..3].iter().map(|b| LETTERS[*b as usize % 32] as char).collect();
                // A1C would look like a credit note of series A1.
                if !used.iter().any(|u| s.starts_with(u.as_str())) {
                    break s;
                }
            };
            let id = a.id();
            a.tx.execute(
                "INSERT INTO devices (id,org_id,branch_id,name,series) SELECT ?1,org_id,branch_id,'Phone '||(SELECT count(*)+1 FROM devices),?2
                 FROM devices WHERE id=?3",
                params![id, series, a.ctx.device],
            )?;
            let after = json!({ "devices": rows_json(&a.tx, "devices", "id", &id)? });
            a.record("device.restored", &id, Change { after, ..Default::default() })?;
            put_setting(&a.tx, "device_id", &id)?;
            Ok(id)
        })?;
        debug_assert!(!id.is_empty());
        Ok(())
    }
}

/// Moves everything from the journal into the database file and closes it.
fn close(conn: Connection) -> Result<()> {
    conn.flush_prepared_statement_cache();
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    if busy != 0 {
        return Err(Error::Busy);
    }
    conn.close().map_err(|(_, e)| e.into())
}

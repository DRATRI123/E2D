use crate::setup::put_setting;
use crate::{Error, Result, Store};
use bos_security::{hash_pin, verify_pin, wait_seconds};
use rusqlite::OptionalExtension;

impl Store {
    fn secret(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM local_settings WHERE key=?1",
                [key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn has_pin(&self) -> Result<bool> {
        Ok(self.secret("pin_hash")?.is_some())
    }

    /// Sets, changes or (with an empty new PIN) removes the app lock.
    pub fn set_pin(&mut self, current: &str, new: &str) -> Result<()> {
        if self.has_pin()? {
            self.check_pin(current)?;
        }
        if new.is_empty() {
            self.conn
                .execute("DELETE FROM local_settings WHERE key='pin_hash'", [])?;
            return Ok(());
        }
        let hash = hash_pin(new, &self.env.random())?;
        put_setting(&self.conn, "pin_hash", &hash)
    }

    /// The try is counted before the PIN is compared, so closing the app gives no free tries.
    pub fn check_pin(&mut self, pin: &str) -> Result<()> {
        let Some(hash) = self.secret("pin_hash")? else {
            return Ok(());
        };
        let number = |v: Option<String>| v.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let failed = number(self.secret("pin_failed")?);
        let last = number(self.secret("pin_last_try_ms")?);
        let now = self.env.now_ms();
        // A clock set back must not shorten the wait, so a negative gap counts as zero.
        let left = wait_seconds(failed) - (now - last).max(0) / 1000;
        if left > 0 {
            return Err(Error::WrongPin { wait_seconds: left });
        }
        let tx = self.conn.transaction()?;
        put_setting(&tx, "pin_failed", &(failed + 1).to_string())?;
        put_setting(&tx, "pin_last_try_ms", &now.to_string())?;
        tx.commit()?;
        if !verify_pin(pin, &hash) {
            return Err(Error::WrongPin {
                wait_seconds: wait_seconds(failed + 1),
            });
        }
        put_setting(&self.conn, "pin_failed", "0")
    }
}

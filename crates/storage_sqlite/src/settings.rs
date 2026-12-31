//! Settings of the business that appear on documents, and the pictures they use.
use crate::db::{Action, Change};
use crate::setup::{clean, clean_lines};
use crate::{Error, Result, Store};
use bos_documents::PrintOptions;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// A logo or signature must stay small: it is printed on every bill and kept in every backup.
const MAX_PICTURE: usize = 400_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSettings {
    /// Account details as they are printed.
    pub bank: String,
    pub upi_id: String,
    pub upi_name: String,
    pub terms: String,
    /// Days until a bill is due. None when bills have no due date.
    pub due_days: Option<i64>,
    pub show_earlier_due: bool,
    /// A customer over the credit limit cannot get a bill, not even with a reason.
    pub stop_over_limit: bool,
    /// Content keys of pictures saved with `save_picture`.
    pub logo: String,
    pub signature: String,
    pub print: PrintOptions,
}

/// `name@bank`, as banks write it.
fn upi_ok(id: &str) -> bool {
    let word = |s: &str, extra: &str| {
        s.len() >= 2
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    id.split_once('@')
        .is_some_and(|(a, b)| word(a, ".-_") && word(b, "."))
        && id.len() <= 100
}

pub(crate) fn read<T: for<'a> Deserialize<'a> + Default>(
    conn: &rusqlite::Connection,
    org: &str,
    key: &str,
) -> Result<T> {
    let text: Option<String> = conn
        .prepare_cached("SELECT value_json FROM org_settings WHERE org_id=?1 AND key=?2")?
        .query_row([org, key], |r| r.get(0))
        .optional()?;
    Ok(match text {
        Some(t) => serde_json::from_str(&t)?,
        None => T::default(),
    })
}

impl Store {
    pub fn doc_settings(&self) -> Result<DocSettings> {
        read(&self.conn, &self.context()?.org, "documents")
    }

    /// Applies to new documents only. Old ones keep the details they were made with.
    pub fn set_doc_settings(&mut self, s: &DocSettings) -> Result<()> {
        let s = DocSettings {
            bank: clean_lines(&s.bank),
            upi_id: s.upi_id.trim().to_string(),
            upi_name: clean(&s.upi_name),
            terms: clean_lines(&s.terms),
            ..s.clone()
        };
        if !s.upi_id.is_empty() && !upi_ok(&s.upi_id) {
            return Err(Error::Invalid("upi_id"));
        }
        if s.due_days.is_some_and(|d| !(0..=3650).contains(&d)) {
            return Err(Error::Invalid("due_days"));
        }
        for key in [&s.logo, &s.signature] {
            if !key.is_empty() && self.picture(key)?.is_none() {
                return Err(Error::NotFound("picture"));
            }
        }
        self.action(|a| a.put_setting("documents", &serde_json::to_value(&s)?))
    }

    /// Stores a PNG or JPEG once and returns its content key.
    pub fn save_picture(&mut self, content: &[u8]) -> Result<String> {
        let mime = match content {
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
            _ => return Err(Error::Invalid("picture")),
        };
        if content.len() > MAX_PICTURE {
            return Err(Error::PictureTooLarge);
        }
        let key: String = Sha256::digest(content)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        self.act(|a| {
            // A picture that is known from another device but not loaded yet gets its content.
            a.tx.execute(
                "INSERT INTO files VALUES (?1,?2,?3,?4) ON CONFLICT (sha256) DO UPDATE SET content=excluded.content",
                params![key, mime, content, a.now],
            )?;
            Ok(())
        })?;
        Ok(key)
    }

    pub fn picture(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT content FROM files WHERE sha256=?1 AND length(content)>0",
                [key],
                |r| r.get(0),
            )
            .optional()?)
    }
}

impl Action<'_> {
    pub(crate) fn put_setting(&self, key: &str, value: &Value) -> Result<()> {
        let before: Value = read(&self.tx, &self.ctx.org, key)?;
        self.tx.execute(
            "INSERT INTO org_settings VALUES (?1,?2,?3,?4) ON CONFLICT (org_id,key)
             DO UPDATE SET value_json=excluded.value_json,updated_ms=excluded.updated_ms",
            params![self.ctx.org, key, value.to_string(), self.now],
        )?;
        self.record(
            "setting.updated",
            key,
            Change {
                before: Some(before),
                after: value.clone(),
                reason: "",
            },
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn upi_ids() {
        for ok in ["ramesh@okicici", "9876543210@ybl", "shop.name-1@upi"] {
            assert!(super::upi_ok(ok), "{ok}");
        }
        for bad in [
            "ramesh",
            "@upi",
            "a b@upi",
            "ramesh@",
            "x@y@z",
            "a&am=1@upi",
        ] {
            assert!(!super::upi_ok(bad), "{bad}");
        }
    }
}

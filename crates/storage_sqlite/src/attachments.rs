//! Pictures kept with a bill, a payment or a product: the supplier's paper, a delivery proof.
use crate::setup::clean;
use crate::{Error, Result, Store};
use rusqlite::{OptionalExtension, params};

const PLACES: [(&str, &str); 4] = [
    ("document", "documents"),
    ("payment", "payments"),
    ("product", "products"),
    ("party", "parties"),
];
/// More than anybody needs, and little enough for the backup.
const MOST: i64 = 10;

#[derive(Debug, Clone)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    /// Key of the picture.
    pub picture: String,
    pub created_ms: i64,
}

impl Store {
    pub fn attachments(&self, entity: &str, entity_id: &str) -> Result<Vec<Attachment>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id,name,sha256,created_ms FROM attachments WHERE entity=?1 AND entity_id=?2 AND removed_ms IS NULL ORDER BY id",
        )?;
        let rows = st.query_map([entity, entity_id], |r| {
            Ok(Attachment {
                id: r.get(0)?,
                name: r.get(1)?,
                picture: r.get(2)?,
                created_ms: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps a PNG or JPEG with a record. Returns the id of the attachment.
    pub fn attach(
        &mut self,
        entity: &str,
        entity_id: &str,
        name: &str,
        content: &[u8],
    ) -> Result<String> {
        let table = PLACES
            .iter()
            .find(|p| p.0 == entity)
            .ok_or(Error::Invalid("record"))?
            .1;
        let org = self.context()?.org;
        let known: bool = self.conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id=?1 AND org_id=?2)"),
            [entity_id, &org],
            |r| r.get(0),
        )?;
        if !known {
            return Err(Error::NotFound("record"));
        }
        if self.attachments(entity, entity_id)?.len() as i64 >= MOST {
            return Err(Error::Invalid("attachments"));
        }
        let picture = self.save_picture(content)?;
        self.action(|a| {
            let id = a.id();
            a.changed("attachments", "attachment.added", &id, || {
                a.tx.execute(
                    "INSERT INTO attachments (id,org_id,entity,entity_id,sha256,name,created_ms) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![id, a.ctx.org, entity, entity_id, picture, clean(name), a.now],
                )?;
                Ok(())
            })?;
            Ok(id)
        })
    }

    /// The picture stays in the file for the change log; it is only not shown any more.
    pub fn remove_attachment(&mut self, id: &str) -> Result<()> {
        self.action(|a| {
            a.changed("attachments", "attachment.removed", id, || {
                a.tx.execute(
                    "UPDATE attachments SET removed_ms=?2 WHERE id=?1 AND removed_ms IS NULL",
                    params![id, a.now],
                )?;
                Ok(())
            })
        })
    }

    /// Opens an attachment. A picture on a bill with a prescription counts as health data.
    pub fn attachment(&self, id: &str) -> Result<Vec<u8>> {
        let (entity, of, picture): (String, String, String) = self
            .conn
            .query_row(
                "SELECT entity,entity_id,sha256 FROM attachments WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("record"))?;
        if entity == "document" {
            let health: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM prescriptions WHERE document_id=?1)",
                [&of],
                |r| r.get(0),
            )?;
            if health {
                self.log_health("picture", &of)?;
            }
        }
        self.picture(&picture)?.ok_or(Error::NotFound("picture"))
    }
}

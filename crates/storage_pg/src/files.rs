//! Pictures of the business, and copies of the phone's encrypted backup.
use crate::{Error, Pg, Result, Who, enter};
use bos_sync::access::Right;
use sha2::{Digest, Sha256};

pub const MAX_PICTURE: usize = 4 << 20;
/// Newest backups that are kept for each device.
const KEEP_BACKUPS: i64 = 3;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupRow {
    pub id: String,
    pub device: String,
    pub made_ms: i64,
    pub size: i64,
    pub sha256: String,
}

fn sha(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Pg {
    /// Stores the content of a picture whose record is here already.
    pub async fn put_picture(&self, who: &Who, sha256: &str, content: &[u8]) -> Result<()> {
        if who.removed {
            return Err(Error::Removed);
        }
        if content.len() > MAX_PICTURE || sha(content) != sha256 {
            return Err(Error::Invalid("picture"));
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let sql = "SELECT mime,content='' FROM files WHERE org_id=$1 AND sha256=$2";
        let r = tx
            .query_opt(sql, &[&who.org, &sha256])
            .await?
            .ok_or(Error::NotFound)?;
        let fits = match r.get::<_, &str>(0) {
            "image/png" => content.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => content.starts_with(b"\xFF\xD8\xFF"),
            _ => false,
        };
        if !fits {
            return Err(Error::Invalid("picture"));
        }
        if r.get::<_, bool>(1) {
            let sql = "UPDATE files SET content=$3 WHERE org_id=$1 AND sha256=$2";
            tx.execute(sql, &[&who.org, &sha256, &content]).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn picture(&self, who: &Who, sha256: &str) -> Result<Vec<u8>> {
        if who.removed {
            return Err(Error::Removed);
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        // A picture of a prescription is only for people who may see prescriptions.
        let sql = "SELECT content,EXISTS (SELECT 1 FROM attachments a JOIN prescriptions p
                     ON p.org_id=a.org_id AND p.document_id=a.entity_id WHERE a.org_id=f.org_id AND a.sha256=f.sha256)
                   FROM files f WHERE org_id=$1 AND sha256=$2 AND content<>''";
        let r = tx
            .query_opt(sql, &[&who.org, &sha256])
            .await?
            .ok_or(Error::NotFound)?;
        if r.get::<_, bool>(1) && !who.access.has(Right::SeePrescriptions) {
            return Err(Error::NotFound);
        }
        Ok(r.get(0))
    }

    /// Pictures that the server knows by name but does not have yet.
    pub async fn missing_pictures(&self, who: &Who) -> Result<Vec<String>> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let rows = tx
            .query(
                "SELECT sha256 FROM files WHERE content='' ORDER BY created_ms LIMIT 1000",
                &[],
            )
            .await?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    fn may_backup(who: &Who) -> Result<()> {
        if who.removed || !who.access.has(Right::Settings) {
            return Err(Error::NotAllowed);
        }
        Ok(())
    }

    /// Keeps a backup file of the phone. It is locked with the owner's backup password, which the
    /// server never sees.
    pub async fn put_backup(&self, who: &Who, content: &[u8]) -> Result<BackupRow> {
        Self::may_backup(who)?;
        if !content.starts_with(bos_security::backup::MAGIC) {
            return Err(Error::Invalid("backup"));
        }
        let row = BackupRow {
            id: crate::new_id(self.now()),
            device: who.device.clone(),
            made_ms: self.now(),
            size: content.len() as i64,
            sha256: sha(content),
        };
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        tx.execute(
            "INSERT INTO srv.backups (org_id,id,device_id,made_ms,size,sha256,content) VALUES ($1,$2,$3,$4,$5,$6,$7)",
            &[&who.org, &row.id, &row.device, &row.made_ms, &row.size, &row.sha256, &content],
        )
        .await?;
        tx.execute(
            "DELETE FROM srv.backups WHERE org_id=$1 AND device_id=$2 AND id NOT IN
               (SELECT id FROM srv.backups WHERE org_id=$1 AND device_id=$2 ORDER BY id DESC LIMIT $3)",
            &[&who.org, &who.device, &KEEP_BACKUPS],
        )
        .await?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn backups(&self, who: &Who) -> Result<Vec<BackupRow>> {
        Self::may_backup(who)?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let sql = "SELECT id,device_id,made_ms,size,sha256 FROM srv.backups ORDER BY id DESC";
        let rows = tx.query(sql, &[]).await?;
        Ok(rows
            .iter()
            .map(|r| BackupRow {
                id: r.get(0),
                device: r.get(1),
                made_ms: r.get(2),
                size: r.get(3),
                sha256: r.get(4),
            })
            .collect())
    }

    pub async fn backup(&self, who: &Who, id: &str) -> Result<Vec<u8>> {
        Self::may_backup(who)?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let sql = "SELECT content FROM srv.backups WHERE org_id=$1 AND id=$2";
        Ok(tx
            .query_opt(sql, &[&who.org, &id])
            .await?
            .ok_or(Error::NotFound)?
            .get(0))
    }

    /// Bytes that the business uses on the server: pictures and backups.
    pub async fn space(&self, who: &Who) -> Result<(i64, i64)> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let sql = "SELECT (SELECT coalesce(sum(length(content)),0)::bigint FROM files),
                          (SELECT coalesce(sum(size),0)::bigint FROM srv.backups)";
        let r = tx.query_one(sql, &[]).await?;
        Ok((r.get(0), r.get(1)))
    }
}

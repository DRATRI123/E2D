//! What a device downloads, and changes that wait for the owner.
use crate::apply::Trust;
use crate::error::as_refusal;
use crate::{Error, Pg, Result, Who, enter};
use bos_sync::access::{Right, visible_ops};
use bos_sync::wire::{Outcome, Pulled, Remote};
use bos_sync::{Event, Op};
use serde_json::Value;

/// Bytes of one answer, roughly.
const PULL_BYTES: usize = 3 << 20;
const PULL_EVENTS: i64 = 200;

/// A change that waits for the owner.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HeldRow {
    pub id: String,
    pub device: String,
    pub user: String,
    /// removed or not_allowed
    pub reason: String,
    pub kind: String,
    /// Bill or receipt number, or a name.
    pub title: String,
    pub made_ms: i64,
    pub received_ms: i64,
}

impl Pg {
    /// Changes after a number, without what the person may not see. `loading`: the device starts
    /// empty and needs its own changes too.
    pub async fn pull(&self, who: &Who, after: i64, loading: bool) -> Result<Pulled> {
        if who.removed {
            return Err(Error::Removed);
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let r = tx
            .query_one(
                "SELECT head,ready FROM srv.orgs WHERE org_id=$1",
                &[&who.org],
            )
            .await?;
        let (head, ready): (i64, bool) = (r.get(0), r.get(1));
        if !ready {
            return Err(Error::NotReady);
        }
        let st = tx
            .prepare_cached(
                "SELECT seq,id,schema,device_id,user_id,made_ms,kind,entity_id,reason,ops,same FROM srv.events
                 WHERE org_id=$1 AND seq>$2 ORDER BY seq LIMIT $3",
            )
            .await?;
        let mut out = Pulled {
            events: vec![],
            next: after.min(head),
            head,
        };
        let mut size = 0;
        for r in tx.query(&st, &[&who.org, &after, &PULL_EVENTS]).await? {
            let ops: Value = r.get(9);
            size += ops.to_string().len();
            if size > PULL_BYTES && !out.events.is_empty() {
                break;
            }
            let mut e = Event {
                id: r.get(1),
                schema: r.get(2),
                device: r.get(3),
                user: r.get(4),
                base: 0,
                made_ms: r.get(5),
                kind: r.get(6),
                entity_id: r.get(7),
                reason: r.get(8),
                blind: false,
                ops: vec![],
            };
            let seq: i64 = r.get(0);
            out.next = seq;
            let own = e.device == who.device;
            // The sender has it already, unless the server did something else.
            if loading || !(own && r.get::<_, bool>(10)) {
                let ops: Vec<Op> = serde_json::from_value(ops)?;
                let lines = e.kind == "first_copy" || e.kind == "device.accepted";
                let facts = self.facts(&tx, &who.org, &ops, lines).await?;
                e.ops = visible_ops(&ops, &who.access, &facts);
                if e.ops.is_empty() && !own {
                    continue;
                }
            }
            out.events.push(Remote { seq, event: e });
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- waiting for the owner

    pub(crate) async fn hold(
        &self,
        who: &Who,
        e: &Event,
        reason: &'static str,
    ) -> Result<(Outcome, i64)> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        if let Some(seq) = self.known(&tx, &who.org, &e.id).await? {
            return Ok((Outcome::Already, seq));
        }
        let sql = "SELECT decision FROM srv.held WHERE org_id=$1 AND id=$2";
        if let Some(r) = tx.query_opt(sql, &[&who.org, &e.id]).await? {
            if r.get::<_, &str>(0) == "refused" {
                return Err(Error::Refused {
                    reason: "owner_refused",
                    detail: String::new(),
                });
            }
            return Ok((Outcome::Held, 0));
        }
        let count = tx
            .query_one(
                "SELECT count(*) FROM srv.held WHERE decided_ms IS NULL",
                &[],
            )
            .await?;
        if count.get::<_, i64>(0) > 5_000 {
            return Err(Error::Refused {
                reason: "not_allowed",
                detail: String::new(),
            });
        }
        tx.execute(
            "INSERT INTO srv.held (org_id,id,device_id,user_id,received_ms,reason,body) VALUES ($1,$2,$3,$4,$5,$6,$7)",
            &[&who.org, &e.id, &e.device, &e.user, &self.now(), &reason, &serde_json::to_value(e)?],
        )
        .await?;
        tx.commit().await?;
        Ok((Outcome::Held, 0))
    }

    pub async fn held(&self, who: &Who) -> Result<Vec<HeldRow>> {
        self.may_decide(who)?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let sql = "SELECT id,device_id,user_id,reason,body,received_ms FROM srv.held WHERE decided_ms IS NULL
                   ORDER BY received_ms,id LIMIT 500";
        let mut out = vec![];
        for r in tx.query(sql, &[]).await? {
            let e: Event = serde_json::from_value(r.get(4))?;
            out.push(HeldRow {
                id: r.get(0),
                device: r.get(1),
                user: r.get(2),
                reason: r.get(3),
                title: bos_sync::title_of(&e.ops),
                kind: e.kind,
                made_ms: e.made_ms,
                received_ms: r.get(5),
            });
        }
        Ok(out)
    }

    /// The owner takes or refuses a change that waited.
    pub async fn decide(&self, who: &Who, id: &str, accept: bool) -> Result<()> {
        self.may_decide(who)?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let head = self.lock_line(&tx, &who.org).await?;
        let sql =
            "SELECT body FROM srv.held WHERE org_id=$1 AND id=$2 AND decided_ms IS NULL FOR UPDATE";
        let r = tx
            .query_opt(sql, &[&who.org, &id])
            .await?
            .ok_or(Error::NotFound)?;
        let e: Event = serde_json::from_value(r.get(0))?;
        if accept {
            let done = self
                .apply_in(&tx, who, &e, Trust::Owner, head + 1)
                .await
                .map_err(as_refusal)?;
            self.write_down(&tx, who, &e, head + 1, &done).await?;
        }
        tx.execute(
            "UPDATE srv.held SET decided_ms=$3,decision=$4 WHERE org_id=$1 AND id=$2",
            &[
                &who.org,
                &id,
                &self.now(),
                &if accept { "accepted" } else { "refused" },
            ],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    fn may_decide(&self, who: &Who) -> Result<()> {
        if who.removed || !who.access.has(Right::Staff) || !who.access.has(Right::Approve) {
            return Err(Error::NotAllowed);
        }
        Ok(())
    }
}

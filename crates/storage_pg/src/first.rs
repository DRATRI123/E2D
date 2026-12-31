//! The first copy of a business, that one device sends in parts.
use crate::error::{as_refusal, refuse};
use crate::rows::Rows;
use crate::{Error, Pg, Result, Who, enter};
use bos_sync::tables::table;
use bos_sync::wire::Part;
use bos_sync::{Event, Op, Row, SCHEMA, fixed_id, key_text};
use deadpool_postgres::Transaction;
use serde_json::json;

impl Pg {
    /// Rows of the first copy of a business. They are the start of the line, so other devices load
    /// them like any other change.
    pub async fn first_part(&self, who: &Who, part: &Part) -> Result<i64> {
        let t = table(&part.table).ok_or(Error::Invalid("table"))?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        let head = self.lock_line(&tx, &who.org).await?;
        if self.is_ready(&tx, &who.org).await? {
            return Err(Error::Invalid("first copy"));
        }
        let key = |row: &Row| -> Row {
            t.key
                .iter()
                .filter_map(|k| Some((k.to_string(), row.get(*k)?.clone())))
                .collect()
        };
        let Some(first) = part.rows.first() else {
            return Ok(head);
        };
        // The same part sent twice has the same id.
        let id = fixed_id(&["first", &who.org, t.name, &key_text(&key(first))]);
        if let Some(seq) = self.known(&tx, &who.org, &id).await? {
            return Ok(seq);
        }
        let db = Rows {
            pg: self,
            tx: &tx,
            org: &who.org,
        };
        let mut ops = Vec::with_capacity(part.rows.len());
        for row in &part.rows {
            let mut row = row.clone();
            row.retain(|c, _| !t.derived.contains(&c.as_str()));
            db.check(t, &row)?;
            if t.name == "organizations" && row.get("id") != Some(&json!(who.org)) {
                return refuse("other_business", t.name);
            }
            ops.push(Op {
                table: t.name.into(),
                key: key(&row),
                old: None,
                new: Some(row),
            });
        }
        let rows: Vec<Row> = ops.iter().filter_map(|o| o.new.clone()).collect();
        db.insert_all(t, &rows).await.map_err(as_refusal)?;
        let e = Event {
            id,
            schema: SCHEMA,
            device: who.device.clone(),
            user: who.user.clone(),
            base: 0,
            made_ms: self.now(),
            kind: "first_copy".into(),
            entity_id: t.name.into(),
            reason: String::new(),
            blind: false,
            ops: vec![],
        };
        self.write_down(&tx, who, &e, head + 1, &ops).await?;
        tx.commit().await?;
        Ok(head + 1)
    }

    pub(crate) async fn is_ready(&self, tx: &Transaction<'_>, org: &str) -> Result<bool> {
        let row = tx
            .query_opt("SELECT ready FROM srv.orgs WHERE org_id=$1", &[&org])
            .await?;
        Ok(row.ok_or(Error::NotFound)?.get(0))
    }

    /// The first copy is complete. Now the totals are worked out and other devices may join.
    pub async fn first_done(&self, who: &Who) -> Result<()> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        enter(&tx, &who.org).await?;
        self.lock_line(&tx, &who.org).await?;
        if self.is_ready(&tx, &who.org).await? {
            return Ok(());
        }
        let own = tx
            .query_one("SELECT count(*) FROM organizations", &[])
            .await?;
        if own.get::<_, i64>(0) != 1 {
            return Err(Error::Invalid("first copy"));
        }
        tx.batch_execute(
            "INSERT INTO stock_balances (org_id,warehouse_id,product_id,qty_e3,value_paise)
               SELECT org_id,warehouse_id,product_id,sum(qty_e3),sum(value_paise) FROM inventory_movements GROUP BY 1,2,3;
             INSERT INTO batch_balances (org_id,warehouse_id,batch_id,qty_e3)
               SELECT org_id,warehouse_id,batch_id,sum(qty_e3) FROM inventory_movements WHERE batch_id IS NOT NULL
               GROUP BY 1,2,3;
             UPDATE document_status d SET paid_paise=s.v FROM (
               SELECT id,sum(v)::bigint v FROM (
                 SELECT credit_document_id id,amount_paise v FROM settlements
                 UNION ALL SELECT debit_document_id,amount_paise FROM settlements) x GROUP BY id) s
               WHERE s.id=d.document_id AND s.v<>0;
             UPDATE payment_status p SET used_paise=s.v FROM (
               SELECT id,sum(v)::bigint v FROM (
                 SELECT credit_payment_id id,amount_paise v FROM settlements
                 UNION ALL SELECT debit_payment_id,amount_paise FROM settlements) x GROUP BY id) s
               WHERE s.id=p.payment_id AND s.v<>0;",
        )
        .await?;
        tx.execute(
            "UPDATE srv.orgs SET ready=true WHERE org_id=$1",
            &[&who.org],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

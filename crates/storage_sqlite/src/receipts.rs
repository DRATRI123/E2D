//! The printed receipt of a payment.
use crate::billing::seller_contact;
use crate::db::Store;
use crate::error::{Error, Result};
use bos_documents::PrintReceipt;
use rusqlite::OptionalExtension;

impl Store {
    /// The business as it stands on papers, and the pictures come from the settings.
    pub fn seller(&self) -> Result<bos_documents::Contact> {
        self.business()?
            .map(|b| seller_contact(&b))
            .ok_or(Error::NoBusiness)
    }

    pub fn receipt(&self, payment: &str) -> Result<PrintReceipt> {
        let p = self.payment(payment)?;
        let party_alt: Option<String> = self
            .conn
            .query_row(
                "SELECT c.name_alt FROM payments p JOIN parties c ON c.id=p.party_id WHERE p.id=?1",
                [payment],
                |r| r.get(0),
            )
            .optional()?;
        let mut st = self.conn.prepare_cached(
            "SELECT d.number,s.amount_paise FROM settlements s
             JOIN documents d ON d.id=coalesce(s.debit_document_id,s.credit_document_id)
             WHERE (s.credit_payment_id=?1 OR s.debit_payment_id=?1) AND s.amount_paise>0
               AND NOT EXISTS (SELECT 1 FROM settlements r WHERE r.reverses_id=s.id) ORDER BY s.id",
        )?;
        let used = st.query_map([payment], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(PrintReceipt {
            refund: !p.incoming,
            number: p.number,
            date: p.date,
            seller: self.seller()?,
            party: p.party_name,
            party_alt: party_alt.unwrap_or_default(),
            amount: p.amount_paise,
            method: p.method,
            reference: p.reference,
            used_for: used.collect::<rusqlite::Result<_>>()?,
            cancelled: p.cancelled,
        })
    }
}

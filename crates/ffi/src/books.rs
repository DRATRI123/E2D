//! Accounts, bank, year end, GST returns and files for the government portals.
use crate::files::{failed, write};
use crate::{Core, language, types::*};
use bos_compliance_in::papers::Problem;
use bos_domain::Date;
use std::sync::Arc;

/// Something to correct before a file can be made.
#[derive(uniffi::Record)]
pub struct GstProblem {
    /// Key of a text in the app.
    pub code: String,
    pub document: String,
    pub detail: String,
}

impl From<Problem> for GstProblem {
    fn from(p: Problem) -> Self {
        Self {
            code: p.code.into(),
            document: p.document,
            detail: p.detail,
        }
    }
}

/// GSTR-1 of a period, to look at before the file is made.
#[derive(uniffi::Record)]
pub struct Gstr1View {
    pub file_name: String,
    pub summary: ReportView,
    pub problems: Vec<GstProblem>,
}

#[derive(uniffi::Record)]
pub struct MethodAccount {
    pub method: String,
    /// Code of the account.
    pub account: String,
}

#[uniffi::export]
impl Core {
    pub fn accounts(&self, lang: String) -> Result<Vec<AccountRow>> {
        let lang = language(&lang);
        let mut rows = self.lock().accounts()?;
        for a in rows.iter_mut().filter(|a| a.built_in) {
            a.name = lang.text(&format!("account-{}", a.code));
        }
        Ok(rows)
    }
    pub fn save_account(
        &self,
        id: String,
        name: String,
        kind: String,
        money: bool,
        last4: String,
    ) -> Result<()> {
        Ok(self.lock().save_account(&id, &name, &kind, money, &last4)?)
    }
    pub fn hide_account(&self, id: String) -> Result<()> {
        Ok(self.lock().hide_account(&id)?)
    }
    pub fn save_voucher(&self, voucher: VoucherInput) -> Result<()> {
        Ok(self.lock().save_voucher(&voucher)?)
    }
    pub fn cancel_voucher(&self, id: String, reason: String) -> Result<()> {
        Ok(self.lock().cancel_voucher(&id, &reason)?)
    }
    pub fn vouchers(
        &self,
        after: Option<String>,
        limit: u32,
        lang: String,
    ) -> Result<Vec<VoucherRow>> {
        let lang = language(&lang);
        let mut rows = self.lock().vouchers(after.as_deref(), limit)?;
        for l in rows
            .iter_mut()
            .flat_map(|v| &mut v.lines)
            .filter(|l| l.built_in)
        {
            l.name = lang.text(&format!("account-{}", l.code));
        }
        Ok(rows)
    }

    /// Where the money of each way to pay arrives.
    pub fn method_accounts(&self) -> Result<Vec<MethodAccount>> {
        let all = self.lock().method_accounts()?;
        let row = |(method, account)| MethodAccount { method, account };
        Ok(all.into_iter().map(row).collect())
    }
    pub fn set_method_account(&self, method: String, account: String) -> Result<()> {
        Ok(self.lock().set_method_account(&method, &account)?)
    }
    /// Without `save` it only counts the lines.
    pub fn import_statement(
        &self,
        account: String,
        table: Arc<ImportTable>,
        save: bool,
    ) -> Result<StatementResult> {
        Ok(self.lock().import_statement(&account, &table.table, save)?)
    }
    pub fn statement_lines(
        &self,
        account: String,
        open: bool,
        limit: u32,
    ) -> Result<Vec<StatementLine>> {
        Ok(self.lock().statement_lines(&account, open, limit)?)
    }
    pub fn open_entries(&self, account: String, limit: u32) -> Result<Vec<BookEntry>> {
        Ok(self.lock().open_entries(&account, limit)?)
    }
    pub fn bank_state(&self, account: String) -> Result<BankState> {
        Ok(self.lock().bank_state(&account)?)
    }
    pub fn match_line(&self, line: String, entries: Vec<String>) -> Result<()> {
        Ok(self.lock().match_line(&line, &entries)?)
    }
    pub fn unmatch_line(&self, line: String) -> Result<()> {
        Ok(self.lock().unmatch_line(&line)?)
    }
    /// Puts a line that has no entry yet into the books: bank charges, interest.
    pub fn book_line(&self, line: String, other_account: String, notes: String) -> Result<()> {
        Ok(self.lock().book_line(&line, &other_account, &notes)?)
    }
    pub fn cheques(&self, waiting: bool, limit: u32) -> Result<Vec<ChequeRow>> {
        Ok(self.lock().cheques(waiting, limit)?)
    }
    pub fn clear_cheque(
        &self,
        payment: String,
        bank_account: Option<String>,
        date: Option<Date>,
    ) -> Result<()> {
        Ok(self
            .lock()
            .clear_cheque(&payment, bank_account.as_deref(), date)?)
    }

    pub fn locked_until(&self) -> Result<Option<Date>> {
        Ok(self.lock().locked_until()?)
    }
    pub fn set_lock(&self, until: Option<Date>, reason: String) -> Result<()> {
        Ok(self.lock().set_lock(until, &reason)?)
    }
    pub fn years(&self) -> Result<Vec<YearRow>> {
        Ok(self.lock().years()?)
    }
    pub fn close_year(&self, fy: String) -> Result<()> {
        Ok(self.lock().close_year(&fy)?)
    }
    pub fn reopen_year(&self, fy: String, reason: String) -> Result<()> {
        Ok(self.lock().reopen_year(&fy, &reason)?)
    }

    pub fn gst_settings(&self) -> Result<GstSettings> {
        Ok(self.lock().gst_settings()?)
    }
    pub fn set_gst_settings(&self, settings: GstSettings) -> Result<()> {
        Ok(self.lock().set_gst_settings(&settings)?)
    }
    pub fn gstr1(&self, from: Date, to: Date, lang: String) -> Result<Gstr1View> {
        let f = self.lock().gstr1(from, to)?;
        Ok(Gstr1View {
            file_name: f.name,
            summary: ReportView::new(f.summary, language(&lang)),
            problems: crate::list(f.problems),
        })
    }
    /// Writes the file for the portal. It is not made while something must be corrected.
    pub fn gstr1_file(&self, from: Date, to: Date, path: String) -> Result<()> {
        let mut store = self.lock();
        let f = store.gstr1(from, to)?;
        if let Some(p) = f.problems.first() {
            return Err(failed(
                p.code,
                format!("{} {}", p.document, p.detail).trim(),
            ));
        }
        write(&path, f.json.as_bytes())?;
        Ok(store.return_file_made("gstr1", from, to)?)
    }
    pub fn gstr3b(&self, from: Date, to: Date, lang: String) -> Result<ReportView> {
        Ok(ReportView::new(
            self.lock().gstr3b(from, to)?,
            language(&lang),
        ))
    }
    pub fn gst_returns(&self, limit: u32) -> Result<Vec<ReturnRow>> {
        Ok(self.lock().gst_returns(limit)?)
    }
    /// Only with the number that the portal gave.
    pub fn return_filed(
        &self,
        form: String,
        from: Date,
        to: Date,
        ack: String,
        on: Date,
    ) -> Result<()> {
        Ok(self.lock().return_filed(&form, from, to, &ack, on)?)
    }

    pub fn gst_papers(&self, id: String) -> Result<Papers> {
        Ok(self.lock().gst_papers(&id)?)
    }
    pub fn save_transport(&self, id: String, transport: TransportInput) -> Result<()> {
        Ok(self.lock().save_transport(&id, &transport)?)
    }
    pub fn save_government_number(&self, id: String, number: GovernmentNumber) -> Result<()> {
        Ok(self.lock().save_government_number(&id, &number)?)
    }
    /// Empty when the file was written, else what to correct.
    pub fn einvoice_file(&self, ids: Vec<String>, path: String) -> Result<Vec<GstProblem>> {
        portal_file(self.lock().einvoice_file(&ids)?, &path)
    }
    pub fn eway_file(&self, id: String, path: String) -> Result<Vec<GstProblem>> {
        portal_file(self.lock().eway_file(&id)?, &path)
    }
}

fn portal_file(
    made: std::result::Result<String, Vec<Problem>>,
    path: &str,
) -> Result<Vec<GstProblem>> {
    match made {
        Ok(json) => {
            write(path, json.as_bytes())?;
            Ok(vec![])
        }
        Err(problems) => Ok(crate::list(problems)),
    }
}

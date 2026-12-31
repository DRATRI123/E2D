//! PDF, Excel and CSV files, import and backup. Slow work runs without holding the database.
use crate::{Core, SystemEnv, language, types::*};
use bos_documents::Side;
use bos_render::{Language, Pictures};
use bos_reports::{Report, read, to_xlsx};
use bos_storage_sqlite::{self as s, Error};
use std::path::Path;
use std::sync::Arc;

pub(crate) fn failed(code: &str, detail: impl ToString) -> CoreError {
    CoreError::Failed {
        code: code.into(),
        detail: detail.to_string(),
    }
}

pub(crate) fn write(path: &str, content: &[u8]) -> Result<()> {
    Ok(std::fs::write(path, content).map_err(Error::Io)?)
}

impl Core {
    fn make_report(&self, q: &ReportQuery) -> Result<Report> {
        let store = self.lock();
        Ok(match &q.party_id {
            Some(party) => match q.key.as_str() {
                "account-statement" => store.account_statement(party, q.from, q.to)?,
                "supplier-statement" => store.statement(Side::Supplier, party, q.from, q.to)?,
                _ => store.statement(Side::Customer, party, q.from, q.to)?,
            },
            None => store.report(&q.key, q.from, q.to, q.compare)?,
        })
    }
}

#[uniffi::export]
impl Core {
    /// `language` is en, hi or both. `copies` is 1 to 3. The options change only the look.
    pub fn bill_pdf(
        &self,
        id: String,
        language: String,
        options: PrintOptions,
        copies: u8,
    ) -> Result<Vec<u8>> {
        let (print, pictures) = {
            let store = self.lock();
            let print = store.bill_to_print(&id)?;
            let picture = |key: &str| -> Result<Option<Vec<u8>>> {
                Ok(if key.is_empty() {
                    None
                } else {
                    store.picture(key)?
                })
            };
            let pictures = Pictures {
                logo: picture(&print.extras.logo)?,
                signature: picture(&print.extras.signature)?,
            };
            (print, pictures)
        };
        bos_render::bill_pdf(
            &print,
            Language::parse(&language),
            &options,
            &pictures,
            copies,
        )
        .map_err(|e| failed("pdf_failed", e))
    }

    /// Items and quantities without prices, for packing.
    pub fn packing_list(
        &self,
        id: String,
        language: String,
        options: PrintOptions,
    ) -> Result<Vec<u8>> {
        let print = self.lock().bill(&id)?.print;
        bos_render::packing_list_pdf(&print, Language::parse(&language), &options)
            .map_err(|e| failed("pdf_failed", e))
    }

    pub fn receipt_pdf(
        &self,
        payment_id: String,
        language: String,
        paper: Paper,
    ) -> Result<Vec<u8>> {
        let receipt = self.lock().receipt(&payment_id)?;
        bos_render::receipt_pdf(&receipt, Language::parse(&language), paper)
            .map_err(|e| failed("pdf_failed", e))
    }

    pub fn report(&self, query: ReportQuery, lang: String) -> Result<ReportView> {
        Ok(ReportView::new(self.make_report(&query)?, language(&lang)))
    }

    /// The reports that this person may open.
    pub fn my_reports(&self, lang: String) -> Result<Vec<ReportName>> {
        let all = self.lock().my_reports()?.into_iter();
        Ok(all.map(|r| report_name(r, &lang)).collect())
    }

    /// Writes the whole report to a file. `format` is pdf, xlsx or csv; `made` is the time as text.
    pub fn report_file(
        &self,
        query: ReportQuery,
        format: String,
        lang: String,
        made: String,
        path: String,
    ) -> Result<()> {
        let report = self.make_report(&query)?;
        let lang = language(&lang);
        let words = |k: &str| lang.text(k);
        let content = match format.as_str() {
            "pdf" => {
                let seller = self.lock().seller()?;
                bos_render::report_pdf(&report, &seller, &made, lang)
                    .map_err(|e| failed("pdf_failed", e))?
            }
            "xlsx" => to_xlsx(&[report], &words).map_err(|e| failed("export_failed", e))?,
            _ => report.to_csv(&words),
        };
        write(&path, &content)
    }

    /// All records of the business as one Excel file.
    pub fn export_everything(&self, lang: String, path: String) -> Result<()> {
        let tables = self.lock().export_tables()?;
        let words = |k: &str| language(&lang).text(k);
        let content = to_xlsx(&tables, &words).map_err(|e| failed("export_failed", e))?;
        write(&path, &content)
    }

    /// Writes an encrypted backup and checks it by opening it.
    pub fn backup(&self, path: String) -> Result<BackupInfo> {
        let job = self.lock().backup_job()?;
        Ok(job.run(Path::new(&path))?)
    }
    /// Call this when the file has safely reached its place.
    pub fn backup_saved(&self, made_ms: i64) -> Result<()> {
        Ok(self.lock().backup_saved(made_ms)?)
    }
    pub fn backup_state(&self) -> Result<BackupState> {
        Ok(self.lock().backup_state()?)
    }
    /// Returns the recovery key. It is shown once and not kept.
    pub fn set_backup_password(&self, password: String) -> Result<String> {
        Ok(self.lock().set_backup_password(&password)?)
    }
    /// Opens and checks a backup file. Nothing changes until `finish_restore`.
    pub fn prepare_restore(&self, path: String, secret: String) -> Result<BackupInfo> {
        Ok(s::prepare_restore(
            Path::new(&path),
            &secret,
            &self.path,
            &self.key,
            Box::new(SystemEnv),
        )?)
    }
    pub fn finish_restore(&self) -> Result<()> {
        Ok(self.lock().finish_restore(Box::new(SystemEnv))?)
    }
    pub fn undo_restore(&self) -> Result<()> {
        Ok(self.lock().undo_restore(Box::new(SystemEnv))?)
    }

    /// Without `file_name` nothing is saved: it shows what would happen.
    pub fn import_table(
        &self,
        kind: ImportKind,
        table: Arc<ImportTable>,
        settings: ImportSettings,
        file_name: Option<String>,
    ) -> Result<ImportOutcome> {
        let options = s::ImportOptions {
            columns: settings
                .columns
                .iter()
                .map(|c| c.map(|n| n as usize))
                .collect(),
            tax_category: settings.tax_category,
            price_includes_tax: settings.price_includes_tax,
        };
        let done = self
            .lock()
            .import(kind, &table.table, &options, file_name.as_deref())?;
        Ok(ImportOutcome {
            added: done.added as u32,
            errors: done.errors.into_iter().map(Into::into).collect(),
        })
    }
    pub fn imports(&self) -> Result<Vec<ImportRun>> {
        Ok(self.lock().imports()?)
    }
    /// Removes what an import added. Returns how many records stay because they are in use.
    pub fn undo_import(&self, id: String) -> Result<u32> {
        Ok(self.lock().undo_import(&id)? as u32)
    }
}

fn report_name(r: s::ReportInfo, lang: &str) -> ReportName {
    ReportName {
        key: r.key.into(),
        title: language(lang).text(r.key),
        group: language(lang).text(r.group),
        has_period: r.has_period,
    }
}

#[uniffi::export]
pub fn report_names(lang: String) -> Vec<ReportName> {
    let all = s::report_list().into_iter();
    all.map(|r| report_name(r, &lang)).collect()
}

#[uniffi::export]
pub fn import_fields(kind: ImportKind, lang: String) -> Vec<ImportField> {
    let field = |key: &str| ImportField {
        key: key.into(),
        title: language(&lang).text(match key {
            "tax" => "tax-rate",
            "balance" => "opening-balance",
            k => k,
        }),
    };
    s::import_fields(kind).into_iter().map(field).collect()
}

/// A file with products or customers, read but not saved.
#[derive(uniffi::Object)]
pub struct ImportTable {
    pub(crate) table: read::Table,
}

#[uniffi::export]
impl ImportTable {
    #[uniffi::constructor]
    pub fn read(content: Vec<u8>) -> Result<Arc<Self>> {
        let table = read::read(&content).map_err(|e| {
            let code = match e {
                read::ReadError::TooLarge => "file_too_large",
                read::ReadError::Unreadable => "file_unreadable",
                read::ReadError::Empty => "file_empty",
            };
            failed(code, "")
        })?;
        Ok(Arc::new(Self { table }))
    }
    pub fn headers(&self) -> Vec<String> {
        self.table.headers.clone()
    }
    pub fn row_count(&self) -> u32 {
        self.table.rows.len() as u32
    }
    /// The first rows, to check the columns.
    pub fn sample(&self, rows: u32) -> Vec<Vec<String>> {
        self.table
            .rows
            .iter()
            .take(rows as usize)
            .cloned()
            .collect()
    }
    pub fn guess(&self, kind: ImportKind) -> Vec<Option<u32>> {
        let columns = s::guess_columns(kind, &self.table.headers);
        columns.into_iter().map(|c| c.map(|n| n as u32)).collect()
    }
    /// The rows that were not imported as CSV, each with its problem, to correct and import again.
    /// `reasons` has one text for each error.
    pub fn error_file(
        &self,
        title: String,
        errors: Vec<ImportError>,
        reasons: Vec<String>,
    ) -> Vec<u8> {
        let rows = errors.iter().map(|e| e.row.saturating_sub(2) as usize);
        let rows: Vec<(usize, String)> = rows.zip(reasons).collect();
        read::error_rows(&self.table, &title, &rows)
    }
}

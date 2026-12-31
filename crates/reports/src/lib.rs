//! A report as a plain table, its export to CSV and Excel, and reading of such files.
pub mod read;

use bos_domain::{Date, Paise, Qty, format};
use rust_xlsxwriter::{Format, Workbook, XlsxError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// A word that is translated: a document type, a payment method, an account.
    Label,
    Date,
    Money,
    Qty,
    Count,
    /// Tax rate in basis points.
    Rate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Text(String),
    Label(String),
    Date(Date),
    Money(Paise),
    Qty(i64),
    Count(i64),
    Rate(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    /// Key of the title.
    pub key: &'static str,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Id of the record behind this row; `Report::link` says what it is.
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Key of the title.
    pub key: &'static str,
    /// Lines above the table, such as the customer.
    pub heading: Vec<String>,
    /// None for reports about this moment, such as stock.
    pub period: Option<(Date, Date)>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// One cell for each column, or empty.
    pub totals: Vec<Cell>,
    /// Totals of the period of the same length just before.
    pub previous: Vec<Cell>,
    /// bill, product, party, payment or expense. Empty when rows open nothing.
    pub link: &'static str,
}

impl Column {
    /// Numbers stand on the right.
    pub fn is_number(&self) -> bool {
        matches!(
            self.kind,
            Kind::Money | Kind::Qty | Kind::Count | Kind::Rate
        )
    }
}

impl Cell {
    /// Text as people read it: 1,00,000.00
    pub fn show(&self, words: &dyn Fn(&str) -> String) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Text(s) => s.clone(),
            Self::Label(k) if k.is_empty() => String::new(),
            Self::Label(k) => words(k),
            Self::Date(d) => d.indian(),
            Self::Money(v) => format::money(*v),
            Self::Qty(v) => format::quantity(Qty(*v)),
            Self::Count(v) => v.to_string(),
            Self::Rate(v) => format!("{}%", format::percent(*v)),
        }
    }

    /// Text for a CSV file: plain numbers, and no text that a spreadsheet would run as a formula.
    fn csv(&self, words: &dyn Fn(&str) -> String) -> String {
        match self {
            Self::Money(v) => format::money(*v).replace(',', ""),
            Self::Qty(v) => format::quantity(Qty(*v)).replace(',', ""),
            Self::Rate(v) => format::percent(*v),
            Self::Date(d) => d.to_string(),
            Self::Text(_) | Self::Label(_) => quoted(&harmless(&self.show(words))),
            _ => self.show(words),
        }
    }
}

/// Excel and LibreOffice run text that starts like this as a formula.
pub(crate) fn harmless(s: &str) -> String {
    let start = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if start.starts_with(['=', '+', '-', '@', '|', '%']) || s.starts_with(['\t', '\r', '\n']) {
        format!("'{s}")
    } else {
        s.into()
    }
}

pub(crate) fn quoted(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r', '\'']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.into()
    }
}

impl Report {
    fn lines(&self) -> impl Iterator<Item = &Vec<Cell>> {
        let totals = (!self.totals.is_empty()).then_some(&self.totals);
        self.rows.iter().map(|r| &r.cells).chain(totals)
    }

    /// UTF-8 with a mark at the start, so that Excel shows Hindi correctly.
    pub fn to_csv(&self, words: &dyn Fn(&str) -> String) -> Vec<u8> {
        let mut out = String::from("\u{feff}");
        let titles: Vec<String> = self.columns.iter().map(|c| quoted(&words(c.key))).collect();
        out += &titles.join(",");
        out += "\r\n";
        for cells in self.lines() {
            let row: Vec<String> = cells.iter().map(|c| c.csv(words)).collect();
            out += &row.join(",");
            out += "\r\n";
        }
        out.into_bytes()
    }
}

/// Rows that fit on one Excel sheet, with room for the title.
const SHEET_ROWS: usize = 1_000_000;

/// One sheet for each report. Text is always stored as text, so it cannot run as a formula.
pub fn to_xlsx(reports: &[Report], words: &dyn Fn(&str) -> String) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let bold = Format::new().set_bold();
    let number = |pattern: &str, strong: bool| {
        let f = Format::new().set_num_format(pattern);
        if strong { f.set_bold() } else { f }
    };
    let formats = [false, true].map(|b| {
        [
            number("#,##,##0.00", b),
            number("0.###", b),
            number("0", b),
            number("0.##\"%\"", b),
            number("dd-mm-yyyy", b),
        ]
    });
    let mut names: Vec<String> = vec![];
    for r in reports {
        let lines: Vec<&Vec<Cell>> = r.lines().collect();
        let parts: Vec<&[&Vec<Cell>]> = if lines.is_empty() {
            vec![&[]]
        } else {
            lines.chunks(SHEET_ROWS).collect()
        };
        for (i, part) in parts.iter().enumerate() {
            let sheet = book.add_worksheet();
            sheet.set_name(sheet_name(&words(r.key), i, &mut names))?;
            for (c, column) in r.columns.iter().enumerate() {
                let c = c as u16;
                sheet.write_string_with_format(0, c, words(column.key), &bold)?;
                let width = match column.kind {
                    Kind::Text => 26.0,
                    Kind::Label => 18.0,
                    _ => 13.0,
                };
                sheet.set_column_width(c, width)?;
            }
            sheet.set_freeze_panes(1, 0)?;
            for (n, cells) in part.iter().enumerate() {
                let row = n as u32 + 1;
                let last = i + 1 == parts.len() && n + 1 == part.len() && !r.totals.is_empty();
                let [money, qty, count, rate, date] = &formats[last as usize];
                for (c, cell) in cells.iter().enumerate() {
                    let c = c as u16;
                    // Excel knows only floating point numbers. This is the last step, nothing
                    // is calculated with them.
                    match cell {
                        Cell::Empty => {}
                        Cell::Money(v) => {
                            sheet.write_number_with_format(row, c, *v as f64 / 100.0, money)?;
                        }
                        Cell::Qty(v) => {
                            sheet.write_number_with_format(row, c, *v as f64 / 1000.0, qty)?;
                        }
                        Cell::Count(v) => {
                            sheet.write_number_with_format(row, c, *v as f64, count)?;
                        }
                        Cell::Rate(v) => {
                            sheet.write_number_with_format(row, c, *v as f64 / 100.0, rate)?;
                        }
                        Cell::Date(d) => {
                            let day =
                                rust_xlsxwriter::ExcelDateTime::parse_from_str(&d.to_string())?;
                            sheet.write_datetime_with_format(row, c, &day, date)?;
                        }
                        Cell::Text(_) | Cell::Label(_) => {
                            let text: String = cell.show(words).chars().take(32_000).collect();
                            if last {
                                sheet.write_string_with_format(row, c, text, &bold)?;
                            } else {
                                sheet.write_string(row, c, text)?;
                            }
                        }
                    }
                }
            }
        }
    }
    book.save_to_buffer()
}

/// At most 31 characters, without the characters that Excel forbids, and never twice.
fn sheet_name(title: &str, part: usize, used: &mut Vec<String>) -> String {
    let clean: String = title
        .chars()
        .map(|c| if "[]:*?/\\'".contains(c) { ' ' } else { c })
        .take(26)
        .collect();
    let mut name = if part == 0 {
        clean.trim().to_string()
    } else {
        format!("{} {}", clean.trim(), part + 1)
    };
    let mut n = 2;
    while used.iter().any(|u| u.to_lowercase() == name.to_lowercase()) {
        name = format!("{} {n}", clean.trim());
        n += 1;
    }
    used.push(name.clone());
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        let column = |key, kind| Column { key, kind };
        let row = |name: &str, paise| Row {
            cells: vec![
                Cell::Date("2026-12-30".parse().unwrap()),
                Cell::Text(name.into()),
                Cell::Qty(1_500),
                Cell::Money(paise),
            ],
            id: None,
        };
        Report {
            key: "sales [all]: December / 2026 long title",
            heading: vec![],
            period: None,
            columns: vec![
                column("date", Kind::Date),
                column("name", Kind::Text),
                column("quantity", Kind::Qty),
                column("amount", Kind::Money),
            ],
            rows: vec![
                row("नीम, साबुन", 12_345_678),
                row("=HYPERLINK(\"http://bad\")", -50),
                row(" +91 98", 0),
            ],
            totals: vec![
                Cell::Text("Total".into()),
                Cell::Empty,
                Cell::Empty,
                Cell::Money(12_345_628),
            ],
            previous: vec![],
            link: "",
        }
    }

    #[test]
    fn csv_has_plain_numbers_and_no_formulas() {
        let csv = String::from_utf8(report().to_csv(&|k| k.to_string())).unwrap();
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(
            lines,
            [
                "date,name,quantity,amount",
                "2026-12-30,\"नीम, साबुन\",1.5,123456.78",
                "2026-12-30,\"'=HYPERLINK(\"\"http://bad\"\")\",1.5,-0.50",
                "2026-12-30,\"' +91 98\",1.5,0.00",
                "Total,,,123456.28",
            ]
        );
    }

    #[test]
    fn xlsx_accepts_any_title_and_many_sheets() {
        let bytes = to_xlsx(&[report(), report()], &|k| k.to_string()).unwrap();
        assert!(bytes.starts_with(b"PK") && bytes.len() > 5_000);
    }
}

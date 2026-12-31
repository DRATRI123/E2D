//! Reads the first sheet of a CSV, Excel or LibreOffice file as text.
use crate::{harmless, quoted};
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use std::io::Cursor;

pub const MAX_BYTES: usize = 10_000_000;
pub const MAX_ROWS: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    TooLarge,
    /// Neither a table file nor UTF-8 text.
    Unreadable,
    Empty,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    pub headers: Vec<String>,
    /// Rows have as many cells as there are headers.
    pub rows: Vec<Vec<String>>,
}

pub fn read(bytes: &[u8]) -> Result<Table, ReadError> {
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::TooLarge);
    }
    let zip = bytes.starts_with(b"PK");
    let old_excel = bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]);
    let mut lines = if zip || old_excel {
        workbook(bytes)?
    } else {
        csv_lines(bytes)?
    }
    .into_iter()
    .filter(|l| l.iter().any(|c| !c.is_empty()));
    let headers = lines.next().ok_or(ReadError::Empty)?;
    let mut rows: Vec<Vec<String>> = lines.take(MAX_ROWS + 1).collect();
    if rows.len() > MAX_ROWS {
        return Err(ReadError::TooLarge);
    }
    if rows.is_empty() {
        return Err(ReadError::Empty);
    }
    rows.iter_mut()
        .for_each(|r| r.resize(headers.len(), String::new()));
    Ok(Table { headers, rows })
}

fn workbook(bytes: &[u8]) -> Result<Vec<Vec<String>>, ReadError> {
    let mut book =
        open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|_| ReadError::Unreadable)?;
    let sheet = book
        .worksheet_range_at(0)
        .ok_or(ReadError::Empty)?
        .map_err(|_| ReadError::Unreadable)?;
    Ok(sheet.rows().map(|r| r.iter().map(text).collect()).collect())
}

/// Excel keeps every number as floating point. 199.99 may be stored as 199.98999999999998, and a
/// calculated price can have many places, so numbers are cut to 4 places as text.
fn text(d: &Data) -> String {
    match d {
        Data::Float(f) => {
            let s = format!("{f:.4}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        Data::DateTime(d) if d.is_datetime() => {
            let (y, m, d, ..) = d.to_ymd_hms_milli();
            format!("{y:04}-{m:02}-{d:02}")
        }
        Data::Empty | Data::Error(_) => String::new(),
        other => other.to_string().trim().to_string(),
    }
}

fn csv_lines(bytes: &[u8]) -> Result<Vec<Vec<String>>, ReadError> {
    let s = std::str::from_utf8(bytes).map_err(|_| ReadError::Unreadable)?;
    if s.contains('\0') {
        return Err(ReadError::Unreadable);
    }
    let s = s.trim_start_matches('\u{feff}');
    let first = s.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
    let count = |c: char| first.matches(c).count();
    let delimiter = [',', ';', '\t']
        .into_iter()
        .max_by_key(|c| (count(*c), *c == ','))
        .unwrap();
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .delimiter(delimiter as u8)
        .from_reader(s.as_bytes())
        .records()
        .map(|r| {
            let r = r.map_err(|_| ReadError::Unreadable)?;
            Ok(r.iter().map(|c| own_export(c).to_string()).collect())
        })
        .collect()
}

/// Our own CSV puts ' before text that a spreadsheet would run.
fn own_export(s: &str) -> &str {
    match s.strip_prefix('\'') {
        Some(rest) if harmless(rest) != rest => rest,
        _ => s,
    }
}

/// The rows that were not imported, as in the file, with the reason in the last column.
pub fn error_rows(table: &Table, reason_title: &str, errors: &[(usize, String)]) -> Vec<u8> {
    let line = |cells: &[String], last: &str| -> String {
        let cells: Vec<String> = cells
            .iter()
            .map(String::as_str)
            .chain([last])
            .map(|c| quoted(&harmless(c)))
            .collect();
        cells.join(",") + "\r\n"
    };
    let mut out = String::from("\u{feff}") + &line(&table.headers, reason_title);
    for (row, reason) in errors {
        out += &line(&table.rows[*row], reason);
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, Column, Kind, Report, Row, to_xlsx};

    #[test]
    fn csv_with_any_separator() {
        let t =
            read("\u{feff}Name;Price;Notes\r\nनीम;1,50;\"a;b\"\n\n Tulsi ;5\n".as_bytes()).unwrap();
        assert_eq!(t.headers, ["Name", "Price", "Notes"]);
        assert_eq!(t.rows, [["नीम", "1,50", "a;b"], ["Tulsi", "5", ""]]);
        assert_eq!(read(b"Name,Price\n"), Err(ReadError::Empty));
        assert_eq!(read(b"\xff\xfeN\0a\0"), Err(ReadError::Unreadable));
        assert_eq!(read(b"PK but not a workbook"), Err(ReadError::Unreadable));
        assert_eq!(read(&vec![b'a'; MAX_BYTES + 1]), Err(ReadError::TooLarge));
        let e = String::from_utf8(error_rows(&t, "Reason", &[(1, "=bad".into())])).unwrap();
        assert_eq!(
            e,
            "\u{feff}Name,Price,Notes,Reason\r\nTulsi,5,,\"'=bad\"\r\n"
        );
    }

    #[test]
    fn excel_numbers_become_exact_text() {
        let column = |key, kind| Column { key, kind };
        let r = Report {
            key: "x",
            heading: vec![],
            period: None,
            columns: vec![
                column("Name", Kind::Text),
                column("Price", Kind::Money),
                column("Code", Kind::Count),
            ],
            rows: vec![Row {
                cells: vec![
                    Cell::Text("=नीम".into()),
                    Cell::Money(19_999),
                    Cell::Count(8_901_234_567_890),
                ],
                id: None,
            }],
            totals: vec![],
            previous: vec![],
            link: "",
        };
        let t = read(&to_xlsx(std::slice::from_ref(&r), &|k| k.into()).unwrap()).unwrap();
        assert_eq!(t.rows, [["=नीम", "199.99", "8901234567890"]]);
        // Our own CSV comes back the same as well.
        let t = read(&r.to_csv(&|k| k.into())).unwrap();
        assert_eq!(t.rows, [["=नीम", "199.99", "8901234567890"]]);
    }

    #[test]
    fn excel_dates_become_dates() {
        let r = Report {
            key: "x",
            heading: vec![],
            period: None,
            columns: vec![
                Column {
                    key: "Date",
                    kind: Kind::Date,
                },
                Column {
                    key: "Name",
                    kind: Kind::Text,
                },
            ],
            rows: vec![Row {
                cells: vec![
                    Cell::Date("2026-12-30".parse().unwrap()),
                    Cell::Text("a".into()),
                ],
                id: None,
            }],
            totals: vec![],
            previous: vec![],
            link: "",
        };
        let t = read(&to_xlsx(&[r], &|k| k.to_string()).unwrap()).unwrap();
        assert!(t.rows.iter().any(|r| r[0] == "2026-12-30"), "{t:?}");
    }
}

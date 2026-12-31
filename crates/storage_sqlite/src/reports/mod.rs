//! Reports. Each one is a query whose columns are described beside it.
mod books;
mod buying;
mod export;
mod gst;
mod medicine;
mod sales;
mod store_room;

use crate::{Error, Result, Store};
use bos_documents::Side;
use bos_domain::{Date, Paise};
use bos_reports::{Cell, Column, Kind, Report, Row};
use bos_sync::access::Right;
use rusqlite::types::ValueRef;

/// Documents that count as sales; credit notes are subtracted.
pub(crate) const SALES: &str = "('tax_invoice','bill_of_supply','sales_debit_note','credit_note')";
const SIGN: &str = "CASE d.doc_type WHEN 'credit_note' THEN -1 ELSE 1 END";

/// Which records a report covers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Time {
    Period,
    Now,
}

struct Def {
    key: &'static str,
    time: Time,
    link: &'static str,
    /// Title, kind and whether the column has a total.
    columns: &'static [(&'static str, Kind, bool)],
    /// ?1 business, ?2 place, ?3 warehouse, ?4 first day, ?5 last day, ?6 today.
    /// The last result column is the id of the record behind the row.
    sql: &'static str,
}

use Kind::{Count, Label, Money, Text};
use Time::Period;
const DATE: (&str, Kind, bool) = ("date", Kind::Date, false);

/// Purchase bills; returns to suppliers are subtracted.
const BOUGHT: &str = "('purchase_invoice','purchase_return')";
const BACK: &str = "CASE d.doc_type WHEN 'purchase_return' THEN -1 ELSE 1 END";
/// Name of an account: built-in ones are translated.
const ACCOUNT: &str = "CASE a.is_system WHEN 1 THEN 'account-'||a.code ELSE a.name END";
/// Day of a stock movement in the time zone of the business.
const MOVED: &str = "date((m.created_ms+(SELECT tz_offset_min FROM organizations WHERE id=?1)*60000)/1000,'unixepoch')";

/// `{SALES}`, `{DAYS}` and the other names are replaced by the texts here.
const DAYS: &str = "SELECT d.doc_date AS day, d.doc_type IN ('tax_invoice','bill_of_supply') AS n,
      CASE d.doc_type WHEN 'credit_note' THEN 0 ELSE d.payable_paise END AS sold,
      CASE d.doc_type WHEN 'credit_note' THEN d.payable_paise ELSE 0 END AS back,
      0 AS cash, 0 AS other, 0 AS paid_back, 0 AS suppliers, 0 AS spent, 0 AS cash_out
    FROM documents d JOIN document_status s ON s.document_id=d.id
    WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL
  UNION ALL
  SELECT p.pay_date,0,0,0,
      CASE WHEN p.direction='in' AND p.side='customer' AND p.method='cash' THEN p.amount_paise ELSE 0 END,
      CASE WHEN p.direction='in' AND p.side='customer' AND p.method<>'cash' THEN p.amount_paise ELSE 0 END,
      CASE WHEN p.direction='out' AND p.side='customer' THEN p.amount_paise ELSE 0 END,
      CASE WHEN p.side='customer' THEN 0 WHEN p.direction='out' THEN p.amount_paise ELSE -p.amount_paise END, 0,
      -- Cash that a supplier gave back is less cash paid out.
      CASE WHEN p.method<>'cash' THEN 0 WHEN p.direction='out' THEN p.amount_paise
        WHEN p.side='supplier' THEN -p.amount_paise ELSE 0 END
    FROM payments p JOIN payment_status s ON s.payment_id=p.id
    WHERE p.org_id=?1 AND p.pay_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
  UNION ALL
  SELECT e.expense_date,0,0,0,0,0,0,0,e.amount_paise,CASE e.method WHEN 'cash' THEN e.amount_paise ELSE 0 END
    FROM expenses e JOIN expense_status s ON s.expense_id=e.id
    WHERE e.org_id=?1 AND e.expense_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL";

const DAY_COLUMNS: [(&str, Kind, bool); 10] = [
    DATE,
    ("bills", Count, true),
    ("sales", Money, true),
    ("returns", Money, true),
    ("received-cash", Money, true),
    ("received-other", Money, true),
    ("refunds", Money, true),
    ("to-suppliers", Money, true),
    ("expenses", Money, true),
    ("cash-change", Money, true),
];

/// The list of reports, by subject.
const GROUPS: [(&str, &[Def]); 6] = [
    ("sales", sales::DEFS),
    ("purchases", buying::DEFS),
    ("stock", store_room::DEFS),
    ("accounts", books::DEFS),
    ("gst", gst::DEFS),
    ("medicine", medicine::DEFS),
];

fn all() -> impl Iterator<Item = &'static Def> {
    GROUPS.iter().flat_map(|g| g.1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportInfo {
    pub key: &'static str,
    /// Key of the subject.
    pub group: &'static str,
    /// Whether the user chooses a period.
    pub has_period: bool,
}

pub fn report_list() -> Vec<ReportInfo> {
    let of = |(group, defs): &(&'static str, &'static [Def])| {
        let group = *group;
        defs.iter().map(move |d| ReportInfo {
            key: d.key,
            group,
            has_period: d.time == Period,
        })
    };
    GROUPS.iter().flat_map(of).collect()
}

fn group_of(key: &str) -> &'static str {
    let holds = |g: &&(&str, &[Def])| g.1.iter().any(|d| d.key == key);
    GROUPS.iter().find(holds).map_or("", |g| g.0)
}

fn cell(kind: Kind, v: ValueRef) -> Result<Cell> {
    Ok(match (kind, v) {
        (_, ValueRef::Null) => Cell::Empty,
        (Kind::Text, ValueRef::Text(t)) => Cell::Text(String::from_utf8_lossy(t).into()),
        (Kind::Label, ValueRef::Text(t)) => Cell::Label(String::from_utf8_lossy(t).into()),
        (Kind::Date, ValueRef::Text(t)) => Cell::Date(String::from_utf8_lossy(t).parse()?),
        (Kind::Money, ValueRef::Integer(n)) => Cell::Money(n),
        (Kind::Qty, ValueRef::Integer(n)) => Cell::Qty(n),
        (Kind::Count, ValueRef::Integer(n)) => Cell::Count(n),
        (Kind::Rate, ValueRef::Integer(n)) => Cell::Rate(n),
        _ => return Err(Error::Invalid("column type")),
    })
}

fn total(d: &Def, rows: &[Row]) -> Vec<Cell> {
    let columns = d.columns;
    if !columns.iter().any(|c| c.2) {
        return vec![];
    }
    let mut out: Vec<Cell> = columns
        .iter()
        .enumerate()
        .map(|(i, (_, kind, summed))| {
            if !summed {
                return Cell::Empty;
            }
            let sum = rows
                .iter()
                .map(|r| match r.cells[i] {
                    Cell::Money(n) | Cell::Count(n) => n,
                    _ => 0,
                })
                .sum();
            if *kind == Count {
                Cell::Count(sum)
            } else {
                Cell::Money(sum)
            }
        })
        .collect();
    if out[0] == Cell::Empty {
        // Income less expenses has a name of its own.
        let name = match d.key {
            "profit-loss" => "net-profit",
            "cash-flow" => "closing-balance",
            _ => "total",
        };
        out[0] = Cell::Label(name.into());
    }
    out
}

impl Store {
    /// The reports that this person may open.
    pub fn my_reports(&self) -> Result<Vec<ReportInfo>> {
        let who = self.context()?.access;
        Ok(report_list()
            .into_iter()
            .filter(|r| {
                let d = all().find(|d| d.key == r.key);
                let titles: Vec<&str> =
                    d.map_or(vec![], |d| d.columns.iter().map(|c| c.0).collect());
                crate::see::missing_for(&who, r.group, r.key, &titles).is_none()
            })
            .collect())
    }

    fn rows(&self, d: &Def, from: Date, to: Date) -> Result<Vec<Row>> {
        let c = self.context()?;
        let sql = d
            .sql
            .replace("{DAYS}", DAYS)
            .replace("{SALES}", SALES)
            .replace("{SIGN}", SIGN)
            .replace("{BOUGHT}", BOUGHT)
            .replace("{BACK}", BACK)
            .replace("{ACCOUNT}", ACCOUNT)
            .replace("{MOVED}", MOVED);
        let mut st = self.conn.prepare(&sql)?;
        let given = [
            c.org,
            c.branch,
            c.warehouse,
            from.to_string(),
            to.to_string(),
            self.today().to_string(),
        ];
        for (i, v) in given.iter().take(st.parameter_count()).enumerate() {
            st.raw_bind_parameter(i + 1, v)?;
        }
        let mut rows = st.raw_query();
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let cells = d
                .columns
                .iter()
                .enumerate()
                .map(|(i, (_, kind, _))| cell(*kind, r.get_ref(i)?))
                .collect::<Result<_>>()?;
            out.push(Row {
                cells,
                id: r.get(d.columns.len())?,
            });
        }
        Ok(out)
    }

    fn table(&self, d: &Def, from: Date, to: Date) -> Result<Report> {
        let rows = self.rows(d, from, to)?;
        Ok(Report {
            key: d.key,
            heading: vec![],
            period: (d.time == Period).then_some((from, to)),
            columns: d
                .columns
                .iter()
                .map(|c| Column {
                    key: c.0,
                    kind: c.1,
                })
                .collect(),
            totals: if rows.is_empty() {
                vec![]
            } else {
                total(d, &rows)
            },
            rows,
            previous: vec![],
            link: d.link,
        })
    }

    /// `compare` adds the totals of the days just before, for the same number of days.
    pub fn report(&self, key: &str, from: Date, to: Date, compare: bool) -> Result<Report> {
        let d = all()
            .find(|d| d.key == key)
            .ok_or(Error::NotFound("report"))?;
        if from > to {
            return Err(Error::Invalid("period"));
        }
        let titles: Vec<&str> = d.columns.iter().map(|c| c.0).collect();
        self.may_open_report(group_of(key), key, &titles)?;
        if key == medicine::REGISTER {
            self.log_health("register", &format!("{from} {to}"))?;
        }
        let mut r = self.table(d, from, to)?;
        if compare && d.time == Period {
            let days = to.days() - from.days() + 1;
            let before = self.rows(d, from.add_days(-days), from.add_days(-1))?;
            r.previous = total(d, &before);
        }
        if !self.context()?.access.has(Right::SeeCost)
            && let Some(at) = titles.iter().position(|c| *c == "stock-value")
        {
            r.columns.remove(at);
            for cells in [&mut r.totals, &mut r.previous] {
                if at < cells.len() {
                    cells.remove(at);
                }
            }
            for row in &mut r.rows {
                row.cells.remove(at);
            }
        }
        Ok(r)
    }

    /// Everything that the owner may want to take along, one table for each kind of record.
    pub fn export_tables(&self) -> Result<Vec<Report>> {
        self.may_look(Right::Export)?;
        self.may_look(Right::SeeCost)?;
        self.may_look(Right::SeeBooks)?;
        let (from, to) = ("2000-01-01".parse()?, self.today());
        let expenses = all().filter(|d| {
            [
                "payments",
                "expenses",
                "dues",
                "supplier-dues",
                "stock",
                "stock-by-batch",
            ]
            .contains(&d.key)
        });
        export::DEFS
            .iter()
            .chain(expenses)
            .map(|d| self.table(d, from, to))
            .collect()
    }

    /// Amounts of the income and expense accounts, income positive.
    pub(crate) fn profit_lines(
        &self,
        from: Date,
        to: Date,
    ) -> Result<Vec<(String, String, Paise)>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT a.code,a.kind,sum(l.credit_paise-l.debit_paise)
             FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
             WHERE e.org_id=?1 AND e.entry_date BETWEEN ?2 AND ?3 AND a.kind IN ('income','expense') AND e.source_type<>'year_close' GROUP BY a.id",
        )?;
        let rows = st.query_map([&c.org, &from.to_string(), &to.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Statement of account: what a customer bought, paid and owes, straight from the ledger.
    /// For a supplier the balance is what this business owes.
    pub fn statement(&self, side: Side, party: &str, from: Date, to: Date) -> Result<Report> {
        let p = self.party(party)?.party;
        let codes = match side {
            Side::Customer => "('1100','2000')",
            Side::Supplier => "('2010','1300')",
        };
        let lines =
            self.ledger_lines(&format!("l.party_id=?1 AND a.code IN {codes}"), party, to)?;
        let heading = [p.name, p.phone, p.gstin, p.address];
        statement_table(
            "statement",
            heading.into(),
            lines,
            (from, to),
            side == Side::Supplier,
        )
    }

    /// One account of the books: cash book, bank book or any other ledger.
    pub fn account_statement(&self, account: &str, from: Date, to: Date) -> Result<Report> {
        self.may_look(Right::SeeBooks)?;
        let a = self
            .accounts()?
            .into_iter()
            .find(|a| a.id == account)
            .ok_or(Error::NotFound("account"))?;
        let lines = self.ledger_lines("l.account_id=?1", account, to)?;
        let credit_side = ["liability", "equity", "income"].contains(&a.kind.as_str());
        let name = if a.built_in {
            format!("account-{}", a.code)
        } else {
            a.name
        };
        statement_table(
            "account-statement",
            vec![name],
            lines,
            (from, to),
            credit_side,
        )
    }

    fn ledger_lines(&self, filter: &str, id: &str, to: Date) -> Result<Vec<LedgerLine>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT e.entry_date,e.source_type,coalesce(replace(d.doc_type,'_','-'),
                      CASE WHEN pay.direction='in' THEN 'receipt-voucher' WHEN pay.side='supplier' THEN 'payment-voucher'
                        WHEN pay.id IS NOT NULL THEN 'refund-voucher' ELSE 'entry-'||replace(e.source_type,'_','-') END),
                    coalesce(nullif(d.ref_number,''),d.number,pay.number,CASE v.series WHEN '' THEN '' ELSE v.series||'-' END||v.number,''),
                    sum(l.debit_paise-l.credit_paise),d.id,coalesce(d.buyer_name,q.name,x.paid_to,v.notes,'')
             FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id JOIN accounts a ON a.id=l.account_id
             LEFT JOIN documents d ON d.id=e.source_id LEFT JOIN payments pay ON pay.id=e.source_id
             LEFT JOIN parties q ON q.id=pay.party_id LEFT JOIN expenses x ON x.id=e.source_id
             LEFT JOIN journal_vouchers v ON v.id=e.source_id
             WHERE {filter} AND a.org_id=?2 AND e.entry_date<=?3
             GROUP BY e.id HAVING sum(l.debit_paise-l.credit_paise)<>0 ORDER BY e.entry_date,e.id"
        ))?;
        let rows = st.query_map([id, &c.org, &to.to_string()], |r| {
            Ok(LedgerLine {
                date: crate::documents::date_col(r, 0)?,
                cancelled: r.get::<_, String>(1)?.ends_with("_cancel"),
                kind: r.get(2)?,
                number: r.get(3)?,
                amount: r.get(4)?,
                document: r.get(5)?,
                party: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

struct LedgerLine {
    date: Date,
    cancelled: bool,
    kind: String,
    number: String,
    amount: Paise,
    document: Option<String>,
    party: String,
}

/// Opening balance, one row for each entry with the running balance, and the closing balance.
fn statement_table(
    key: &'static str,
    heading: Vec<String>,
    lines: Vec<LedgerLine>,
    (from, to): (Date, Date),
    credit_side: bool,
) -> Result<Report> {
    if from > to {
        return Err(Error::Invalid("period"));
    }
    let sign = if credit_side { -1 } else { 1 };
    let with_party = key == "account-statement";
    let some = |v: Paise| if v > 0 { Cell::Money(v) } else { Cell::Empty };
    let (mut balance, mut debit, mut credit, mut opening) = (0, 0, 0, 0);
    let mut rows = vec![];
    for l in lines {
        balance += l.amount * sign;
        if l.date < from {
            opening = balance;
            continue;
        }
        debit += l.amount.max(0);
        credit += (-l.amount).max(0);
        let mut cells = vec![
            Cell::Date(l.date),
            Cell::Text(l.number),
            Cell::Label(l.kind),
            Cell::Label(if l.cancelled { "cancelled" } else { "" }.into()),
            some(l.amount),
            some(-l.amount),
            Cell::Money(balance),
        ];
        if with_party {
            cells.insert(3, Cell::Text(l.party));
        }
        rows.push(Row {
            cells,
            id: l.document,
        });
    }
    let column = |key, kind| Column { key, kind };
    let mut columns = vec![
        column("date", Kind::Date),
        column("number", Text),
        column("document", Label),
        column("note", Label),
        column("debit", Money),
        column("credit", Money),
        column("balance", Money),
    ];
    if with_party {
        columns.insert(3, column("party", Text));
    }
    let n = columns.len();
    let line = |first: Cell, opening_row: bool, d: Cell, c: Cell, b: Paise| {
        let mut cells = vec![Cell::Empty; n];
        cells[0] = first;
        if opening_row {
            cells[2] = Cell::Label("opening-balance".into());
        }
        (cells[n - 3], cells[n - 2], cells[n - 1]) = (d, c, Cell::Money(b));
        cells
    };
    let first = Row {
        cells: line(Cell::Date(from), true, Cell::Empty, Cell::Empty, opening),
        id: None,
    };
    rows.insert(0, first);
    let closing = Cell::Label("closing-balance".into());
    Ok(Report {
        key,
        heading: heading.into_iter().filter(|s| !s.is_empty()).collect(),
        period: Some((from, to)),
        columns,
        rows,
        totals: line(
            closing,
            false,
            Cell::Money(debit),
            Cell::Money(credit),
            balance,
        ),
        previous: vec![],
        link: "bill",
    })
}

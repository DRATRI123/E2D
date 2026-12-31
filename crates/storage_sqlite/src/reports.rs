//! Reports. Each one is a query whose columns are described beside it.
use crate::{Error, Result, Store};
use bos_domain::{Date, Paise};
use bos_reports::{Cell, Column, Kind, Report, Row};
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

use Kind::{Count, Label, Money, Qty, Rate, Text};
use Time::{Now, Period};
const DATE: (&str, Kind, bool) = ("date", Kind::Date, false);

/// `{SALES}`, `{SIGN}` and `{DAYS}` are replaced by the texts here.
const DAYS: &str = "SELECT d.doc_date AS day, d.doc_type IN ('tax_invoice','bill_of_supply') AS n,
      CASE d.doc_type WHEN 'credit_note' THEN 0 ELSE d.payable_paise END AS sold,
      CASE d.doc_type WHEN 'credit_note' THEN d.payable_paise ELSE 0 END AS back,
      0 AS cash, 0 AS other, 0 AS paid_back, 0 AS spent, 0 AS cash_out
    FROM documents d JOIN document_status s ON s.document_id=d.id
    WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL
  UNION ALL
  SELECT p.pay_date,0,0,0,
      CASE WHEN p.direction='in' AND p.method='cash' THEN p.amount_paise ELSE 0 END,
      CASE WHEN p.direction='in' AND p.method<>'cash' THEN p.amount_paise ELSE 0 END,
      CASE p.direction WHEN 'out' THEN p.amount_paise ELSE 0 END, 0,
      CASE WHEN p.direction='out' AND p.method='cash' THEN p.amount_paise ELSE 0 END
    FROM payments p JOIN payment_status s ON s.payment_id=p.id
    WHERE p.org_id=?1 AND p.pay_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
  UNION ALL
  SELECT e.expense_date,0,0,0,0,0,0,e.amount_paise,CASE e.method WHEN 'cash' THEN e.amount_paise ELSE 0 END
    FROM expenses e JOIN expense_status s ON s.expense_id=e.id
    WHERE e.org_id=?1 AND e.expense_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL";

const DAY_COLUMNS: [(&str, Kind, bool); 9] = [
    DATE,
    ("bills", Count, true),
    ("sales", Money, true),
    ("returns", Money, true),
    ("received-cash", Money, true),
    ("received-other", Money, true),
    ("refunds", Money, true),
    ("expenses", Money, true),
    ("cash-change", Money, true),
];

/// Reports that the user can open, in the order of the list.
const REPORTS: [Def; 14] = [
    Def {
        key: "day-summary",
        time: Period,
        link: "",
        columns: &DAY_COLUMNS,
        sql: "SELECT day,sum(n),sum(sold),sum(back),sum(cash),sum(other),sum(paid_back),sum(spent),
                     sum(cash)-sum(cash_out),NULL FROM ({DAYS}) GROUP BY day ORDER BY day DESC",
    },
    Def {
        key: "month-summary",
        time: Period,
        link: "",
        columns: &[
            ("month", Text, false),
            DAY_COLUMNS[1],
            DAY_COLUMNS[2],
            DAY_COLUMNS[3],
            DAY_COLUMNS[4],
            DAY_COLUMNS[5],
            DAY_COLUMNS[6],
            DAY_COLUMNS[7],
            DAY_COLUMNS[8],
        ],
        sql: "SELECT substr(day,1,7),sum(n),sum(sold),sum(back),sum(cash),sum(other),sum(paid_back),sum(spent),
                     sum(cash)-sum(cash_out),NULL FROM ({DAYS}) GROUP BY 1 ORDER BY 1 DESC",
    },
    Def {
        key: "sales-register",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("document", Label, false),
            ("customer", Text, false),
            ("gstin", Text, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT d.doc_date,d.number,replace(d.doc_type,'_','-'),d.buyer_name,
                     coalesce(json_extract(d.buyer_json,'$.gstin'),''),
                     d.taxable_paise*{SIGN},d.cgst_paise*{SIGN},d.sgst_paise*{SIGN},d.igst_paise*{SIGN},d.payable_paise*{SIGN},d.id
              FROM documents d JOIN document_status s ON s.document_id=d.id
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                AND s.cancelled_ms IS NULL ORDER BY d.doc_date,d.id",
    },
    Def {
        key: "sales-by-product",
        time: Period,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("taxable", Money, true),
            ("cost", Money, true),
            ("profit", Money, true),
        ],
        sql: "SELECT p.name,sum(q),p.unit,sum(t),sum(c),sum(t)-sum(c),p.id FROM (
                SELECT i.product_id AS product,i.taxable_paise*{SIGN} AS t,
                  CASE WHEN d.doc_type='credit_note' THEN -i.cost_paise*i.restocked ELSE i.cost_paise END AS c,
                  -- A price change has pieces on its lines, but no goods moved.
                  CASE WHEN d.doc_type IN ('tax_invoice','bill_of_supply') THEN i.qty_e3+i.free_qty_e3
                    WHEN d.doc_type='credit_note' AND EXISTS (SELECT 1 FROM document_links l
                      WHERE l.to_item_id=i.id AND l.relation='returned') THEN -i.qty_e3-i.free_qty_e3 ELSE 0 END AS q
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL)
              JOIN products p ON p.id=product GROUP BY p.id ORDER BY sum(t) DESC",
    },
    Def {
        key: "sales-by-customer",
        time: Period,
        link: "party",
        columns: &[
            ("customer", Label, false),
            ("bills", Count, true),
            ("taxable", Money, true),
            ("total", Money, true),
        ],
        sql: "SELECT coalesce(p.name,'walk-in'),sum(d.doc_type IN ('tax_invoice','bill_of_supply')),
                     sum(d.taxable_paise*{SIGN}),sum(d.payable_paise*{SIGN}),p.id
              FROM documents d JOIN document_status s ON s.document_id=d.id LEFT JOIN parties p ON p.id=d.party_id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL
              GROUP BY d.party_id ORDER BY 4 DESC",
    },
    Def {
        key: "profit-by-bill",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("number", Text, false),
            ("customer", Text, false),
            ("taxable", Money, true),
            ("cost", Money, true),
            ("profit", Money, true),
        ],
        sql: "SELECT day,number,name,t,c,t-c,id FROM (
                SELECT d.doc_date AS day,d.number AS number,d.buyer_name AS name,d.taxable_paise*{SIGN} AS t,
                  (SELECT coalesce(sum(i.cost_paise*i.restocked),0) FROM document_items i WHERE i.document_id=d.id)*{SIGN} AS c,
                  d.id AS id
                FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL)
              ORDER BY day,id",
    },
    Def {
        key: "payments",
        time: Period,
        link: "payment",
        columns: &[
            DATE,
            ("number", Text, false),
            ("customer", Label, false),
            ("method", Label, false),
            ("reference", Text, false),
            ("amount", Money, true),
        ],
        sql: "SELECT p.pay_date,p.number,coalesce(c.name,'walk-in'),p.method,p.reference,
                     CASE p.direction WHEN 'in' THEN p.amount_paise ELSE -p.amount_paise END,p.id
              FROM payments p JOIN payment_status s ON s.payment_id=p.id LEFT JOIN parties c ON c.id=p.party_id
              WHERE p.org_id=?1 AND p.pay_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL ORDER BY p.pay_date,p.id",
    },
    Def {
        key: "dues",
        time: Now,
        link: "party",
        columns: &[
            ("customer", Label, false),
            ("phone", Text, false),
            ("days-0-30", Money, true),
            ("days-31-60", Money, true),
            ("days-61-90", Money, true),
            ("days-over-90", Money, true),
            ("due", Money, true),
            ("advance", Money, true),
        ],
        sql: "SELECT coalesce(p.name,'walk-in'),coalesce(p.phone,''),
                sum(CASE WHEN age<=30 THEN due ELSE 0 END),sum(CASE WHEN age BETWEEN 31 AND 60 THEN due ELSE 0 END),
                sum(CASE WHEN age BETWEEN 61 AND 90 THEN due ELSE 0 END),sum(CASE WHEN age>90 THEN due ELSE 0 END),
                sum(due),sum(adv),p.id
              FROM (
                SELECT d.party_id AS party,CAST(julianday(?6)-julianday(d.doc_date) AS INTEGER) AS age,
                       d.payable_paise-s.paid_paise AS due,0 AS adv
                FROM document_status s CROSS JOIN documents d ON d.id=s.document_id
                WHERE d.org_id=?1 AND s.cancelled_ms IS NULL AND d.payable_paise>s.paid_paise
                  AND d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note','opening_due')
                UNION ALL
                SELECT d.party_id,0,0,d.payable_paise-s.paid_paise FROM documents d JOIN document_status s ON s.document_id=d.id
                WHERE d.org_id=?1 AND d.doc_type IN ('credit_note','opening_advance') AND s.cancelled_ms IS NULL
                UNION ALL
                SELECT p.party_id,0,0,p.amount_paise-s.used_paise FROM payment_status s JOIN payments p ON p.id=s.payment_id
                WHERE p.org_id=?1 AND p.direction='in' AND s.cancelled_ms IS NULL AND p.amount_paise>s.used_paise)
              LEFT JOIN parties p ON p.id=party
              GROUP BY party HAVING sum(due)<>0 OR sum(adv)<>0 ORDER BY sum(due) DESC",
    },
    Def {
        key: "stock",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("unit", Text, false),
            ("reserved", Qty, false),
            ("stock-value", Money, true),
        ],
        sql: "SELECT p.name,coalesce(b.qty_e3,0),p.unit,
                (SELECT coalesce(sum(r.qty_e3),0) FROM reservations r WHERE r.product_id=p.id AND r.warehouse_id=?3),
                coalesce(b.value_paise,0),p.id
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.track_stock=1 AND (p.archived=0 OR b.qty_e3<>0 OR b.value_paise<>0)
              ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "low-stock",
        time: Now,
        link: "product",
        columns: &[
            ("item", Text, false),
            ("quantity", Qty, false),
            ("low-limit", Qty, false),
            ("unit", Text, false),
        ],
        sql: "SELECT p.name,coalesce(b.qty_e3,0),p.low_stock_e3,p.unit,p.id
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.track_stock=1 AND p.archived=0 AND coalesce(b.qty_e3,0)<=p.low_stock_e3
              ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "expenses",
        time: Period,
        link: "expense",
        columns: &[
            DATE,
            ("expense-head", Label, false),
            ("paid-to", Text, false),
            ("method", Label, false),
            ("notes", Text, false),
            ("amount", Money, true),
        ],
        sql: "SELECT e.expense_date,CASE a.is_system WHEN 1 THEN 'account-'||a.code ELSE a.name END,e.paid_to,e.method,
                     e.notes,e.amount_paise,e.id
              FROM expenses e JOIN expense_status s ON s.expense_id=e.id JOIN accounts a ON a.id=e.account_id
              WHERE e.org_id=?1 AND e.expense_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
              ORDER BY e.expense_date,e.id",
    },
    Def {
        key: "gst-rates",
        time: Period,
        link: "",
        columns: &[
            ("tax-rate", Rate, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
            ("tax", Money, true),
        ],
        sql: "SELECT r,sum(t),sum(c),sum(g),sum(i),sum(c+g+i),NULL FROM (
                SELECT x.rate_bp AS r,x.taxable_paise*{SIGN} AS t,x.cgst_paise*{SIGN} AS c,x.sgst_paise*{SIGN} AS g,
                       x.igst_paise*{SIGN} AS i
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items x ON x.document_id=d.id
                WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                  AND s.cancelled_ms IS NULL
                UNION ALL
                SELECT x.rate_bp,x.taxable_paise*{SIGN},x.cgst_paise*{SIGN},x.sgst_paise*{SIGN},x.igst_paise*{SIGN}
                FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_charges x ON x.document_id=d.id
                WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                  AND s.cancelled_ms IS NULL)
              GROUP BY r ORDER BY r",
    },
    Def {
        key: "hsn",
        time: Period,
        link: "",
        columns: &[
            ("hsn", Text, false),
            ("unit", Text, false),
            ("tax-rate", Rate, false),
            ("quantity", Qty, false),
            ("taxable", Money, true),
            ("cgst", Money, true),
            ("sgst", Money, true),
            ("igst", Money, true),
        ],
        sql: "SELECT i.hsn,i.unit,i.rate_bp,
                sum(CASE WHEN d.doc_type IN ('tax_invoice','bill_of_supply') THEN i.qty_e3
                    WHEN d.doc_type='credit_note' AND EXISTS (SELECT 1 FROM document_links l
                      WHERE l.to_item_id=i.id AND l.relation='returned') THEN -i.qty_e3 ELSE 0 END),
                sum(i.taxable_paise*{SIGN}),sum(i.cgst_paise*{SIGN}),sum(i.sgst_paise*{SIGN}),sum(i.igst_paise*{SIGN}),NULL
              FROM documents d JOIN document_status s ON s.document_id=d.id JOIN document_items i ON i.document_id=d.id
              WHERE d.org_id=?1 AND d.branch_id=?2 AND d.doc_date BETWEEN ?4 AND ?5 AND +d.doc_type IN {SALES}
                AND s.cancelled_ms IS NULL GROUP BY 1,2,3 ORDER BY 1,2,3",
    },
    Def {
        key: "profit-loss",
        time: Period,
        link: "",
        columns: &[
            ("section", Label, false),
            ("account", Label, false),
            ("amount", Money, true),
        ],
        // Income is positive and expense negative, so the total is the net profit of the ledger.
        sql: "SELECT a.kind,CASE a.is_system WHEN 1 THEN 'account-'||a.code ELSE a.name END,
                     sum(l.credit_paise-l.debit_paise),NULL
              FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
              WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 AND a.kind IN ('income','expense')
              GROUP BY a.id HAVING sum(l.credit_paise-l.debit_paise)<>0 ORDER BY a.kind DESC,a.code",
    },
];

/// Further tables that are only part of "Export my data".
const TABLES: [Def; 5] = [
    Def {
        key: "products",
        time: Now,
        link: "",
        columns: &[
            ("item", Text, false),
            ("name-alt", Text, false),
            ("barcode", Text, false),
            ("hsn", Text, false),
            ("unit", Text, false),
            ("price", Money, false),
            ("mrp", Money, false),
            ("purchase-price", Money, false),
            ("tax-category", Text, false),
            ("quantity", Qty, false),
        ],
        sql: "SELECT p.name,p.name_alt,p.barcode,p.hsn,p.unit,p.selling_price_e4/100,p.mrp_paise,p.purchase_price_e4/100,
                     p.tax_category_code,coalesce(b.qty_e3,0),NULL
              FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?3
              WHERE p.org_id=?1 AND p.archived=0 ORDER BY p.name COLLATE NOCASE",
    },
    Def {
        key: "customers",
        time: Now,
        link: "",
        columns: &[
            ("customer", Text, false),
            ("name-alt", Text, false),
            ("phone", Text, false),
            ("gstin", Text, false),
            ("state", Text, false),
            ("address", Text, false),
        ],
        sql: "SELECT name,name_alt,phone,gstin,coalesce(state_code,''),address,NULL FROM parties
              WHERE org_id=?1 AND archived=0 ORDER BY name COLLATE NOCASE",
    },
    Def {
        key: "documents",
        time: Period,
        link: "",
        columns: &[
            DATE,
            ("number", Text, false),
            ("document", Label, false),
            ("customer", Text, false),
            ("taxable", Money, false),
            ("cgst", Money, false),
            ("sgst", Money, false),
            ("igst", Money, false),
            ("total", Money, false),
            ("paid", Money, false),
            ("cancelled", Label, false),
        ],
        sql: "SELECT d.doc_date,d.number,replace(d.doc_type,'_','-'),d.buyer_name,d.taxable_paise,d.cgst_paise,d.sgst_paise,
                     d.igst_paise,d.payable_paise,s.paid_paise,CASE WHEN s.cancelled_ms IS NULL THEN '' ELSE 'cancelled' END,NULL
              FROM documents d JOIN document_status s ON s.document_id=d.id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 ORDER BY d.doc_date,d.id",
    },
    Def {
        key: "document-items",
        time: Period,
        link: "",
        columns: &[
            ("number", Text, false),
            ("item", Text, false),
            ("hsn", Text, false),
            ("quantity", Qty, false),
            ("free", Qty, false),
            ("unit", Text, false),
            ("rate", Money, false),
            ("tax-rate", Rate, false),
            ("taxable", Money, false),
            ("cost", Money, false),
        ],
        sql: "SELECT d.number,i.name,i.hsn,i.qty_e3,i.free_qty_e3,i.unit,i.unit_price_e4/100,i.rate_bp,i.taxable_paise,
                     i.cost_paise,NULL
              FROM documents d JOIN document_items i ON i.document_id=d.id
              WHERE d.org_id=?1 AND d.doc_date BETWEEN ?4 AND ?5 ORDER BY d.doc_date,d.id,i.line_no",
    },
    Def {
        key: "ledger",
        time: Period,
        link: "",
        columns: &[
            DATE,
            ("account", Label, false),
            ("customer", Text, false),
            ("debit", Money, true),
            ("credit", Money, true),
        ],
        sql: "SELECT e.entry_date,CASE a.is_system WHEN 1 THEN 'account-'||a.code ELSE a.name END,coalesce(p.name,''),
                     l.debit_paise,l.credit_paise,NULL
              FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
              LEFT JOIN parties p ON p.id=l.party_id
              WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 ORDER BY e.entry_date,e.id,l.line_no",
    },
];

/// Title and whether the user chooses a period.
pub fn report_list() -> Vec<(&'static str, bool)> {
    REPORTS.iter().map(|d| (d.key, d.time == Period)).collect()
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
        let name = if d.key == "profit-loss" {
            "net-profit"
        } else {
            "total"
        };
        out[0] = Cell::Label(name.into());
    }
    out
}

impl Store {
    fn rows(&self, d: &Def, from: Date, to: Date) -> Result<Vec<Row>> {
        let c = self.context()?;
        let sql = d
            .sql
            .replace("{DAYS}", DAYS)
            .replace("{SALES}", SALES)
            .replace("{SIGN}", SIGN);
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
        let d = REPORTS
            .iter()
            .find(|d| d.key == key)
            .ok_or(Error::NotFound("report"))?;
        if from > to {
            return Err(Error::Invalid("period"));
        }
        let mut r = self.table(d, from, to)?;
        if compare && d.time == Period {
            let days = to.days() - from.days() + 1;
            let before = self.rows(d, from.add_days(-days), from.add_days(-1))?;
            r.previous = total(d, &before);
        }
        Ok(r)
    }

    /// Everything that the owner may want to take along, one table for each kind of record.
    pub fn export_tables(&self) -> Result<Vec<Report>> {
        let (from, to) = ("2000-01-01".parse()?, self.today());
        let expenses = REPORTS
            .iter()
            .filter(|d| ["payments", "expenses", "dues", "stock"].contains(&d.key));
        TABLES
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
             WHERE e.org_id=?1 AND e.entry_date BETWEEN ?2 AND ?3 AND a.kind IN ('income','expense') GROUP BY a.id",
        )?;
        let rows = st.query_map([&c.org, &from.to_string(), &to.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Statement of account: what a customer bought, paid and owes, straight from the ledger.
    pub fn statement(&self, party: &str, from: Date, to: Date) -> Result<Report> {
        let c = self.context()?;
        let p = self.party(party)?.party;
        if from > to {
            return Err(Error::Invalid("period"));
        }
        let mut st = self.conn.prepare_cached(
            "SELECT e.entry_date,e.source_type,coalesce(replace(d.doc_type,'_','-'),
                      CASE pay.direction WHEN 'in' THEN 'receipt-voucher' WHEN 'out' THEN 'refund-voucher' END,''),
                    coalesce(d.number,pay.number,''),sum(l.debit_paise-l.credit_paise),d.id
             FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id JOIN accounts a ON a.id=l.account_id
             LEFT JOIN documents d ON d.id=e.source_id LEFT JOIN payments pay ON pay.id=e.source_id
             WHERE l.party_id=?1 AND a.org_id=?2 AND a.code IN ('1100','2000') AND e.entry_date<=?3
             GROUP BY e.id HAVING sum(l.debit_paise-l.credit_paise)<>0 ORDER BY e.entry_date,e.id",
        )?;
        let mut rows = st.query([party, &c.org, &to.to_string()])?;
        let (mut balance, mut debit, mut credit) = (0i64, 0i64, 0i64);
        let mut out: Vec<Row> = vec![];
        let mut opening = 0;
        while let Some(r) = rows.next()? {
            let date: Date = r.get::<_, String>(0)?.parse()?;
            let amount: i64 = r.get(4)?;
            balance += amount;
            if date < from {
                opening = balance;
                continue;
            }
            debit += amount.max(0);
            credit += (-amount).max(0);
            let cancelled = r.get::<_, String>(1)?.ends_with("_cancel");
            out.push(Row {
                cells: vec![
                    Cell::Date(date),
                    Cell::Text(r.get(3)?),
                    Cell::Label(r.get(2)?),
                    Cell::Label(if cancelled { "cancelled" } else { "" }.into()),
                    if amount > 0 {
                        Cell::Money(amount)
                    } else {
                        Cell::Empty
                    },
                    if amount < 0 {
                        Cell::Money(-amount)
                    } else {
                        Cell::Empty
                    },
                    Cell::Money(balance),
                ],
                id: r.get(5)?,
            });
        }
        let first = Row {
            cells: vec![
                Cell::Date(from),
                Cell::Empty,
                Cell::Label("opening-balance".into()),
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
                Cell::Money(opening),
            ],
            id: None,
        };
        out.insert(0, first);
        let column = |key, kind| Column { key, kind };
        Ok(Report {
            key: "statement",
            heading: [p.name, p.phone, p.gstin, p.address]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect(),
            period: Some((from, to)),
            columns: vec![
                column("date", Kind::Date),
                column("number", Text),
                column("document", Label),
                column("note", Label),
                column("debit", Money),
                column("credit", Money),
                column("balance", Money),
            ],
            rows: out,
            totals: vec![
                Cell::Label("closing-balance".into()),
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
                Cell::Money(debit),
                Cell::Money(credit),
                Cell::Money(balance),
            ],
            previous: vec![],
            link: "bill",
        })
    }
}

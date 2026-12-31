//! Accounts.
use super::{DATE, Def, Kind::*, Time::*};

pub(super) const DEFS: &[Def] = &[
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
        sql: "SELECT a.kind,{ACCOUNT},
                     sum(l.credit_paise-l.debit_paise),NULL
              FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
              WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 AND a.kind IN ('income','expense') AND e.source_type<>'year_close'
              GROUP BY a.id HAVING sum(l.credit_paise-l.debit_paise)<>0 ORDER BY a.kind DESC,a.code",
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
        sql: "SELECT e.expense_date,{ACCOUNT},e.paid_to,e.method,
                     e.notes,e.amount_paise,e.id
              FROM expenses e JOIN expense_status s ON s.expense_id=e.id JOIN accounts a ON a.id=e.account_id
              WHERE e.org_id=?1 AND e.expense_date BETWEEN ?4 AND ?5 AND s.cancelled_ms IS NULL
              ORDER BY e.expense_date,e.id",
    },
    Def {
        key: "trial-balance",
        time: Period,
        link: "account",
        columns: &[
            ("account", Label, false),
            ("opening", Money, true),
            ("debit", Money, true),
            ("credit", Money, true),
            ("closing-debit", Money, true),
            ("closing-credit", Money, true),
        ],
        sql: "SELECT {ACCOUNT},o,d,c,max(o+d-c,0),max(c-o-d,0),a.id FROM (
                SELECT l.account_id AS account,
                  sum(CASE WHEN e.entry_date<?4 THEN l.debit_paise-l.credit_paise ELSE 0 END) AS o,
                  sum(CASE WHEN e.entry_date>=?4 THEN l.debit_paise ELSE 0 END) AS d,
                  sum(CASE WHEN e.entry_date>=?4 THEN l.credit_paise ELSE 0 END) AS c
                FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id
                WHERE e.org_id=?1 AND e.entry_date<=?5 GROUP BY l.account_id) JOIN accounts a ON a.id=account
              WHERE o<>0 OR d<>0 OR c<>0 ORDER BY a.code",
    },
    Def {
        key: "balance-sheet",
        time: Period,
        link: "account",
        columns: &[
            ("section", Label, false),
            ("account", Label, false),
            ("assets", Money, true),
            ("liabilities", Money, true),
        ],
        sql: "SELECT section,name,own,owed,id FROM (
                SELECT a.kind AS section,{ACCOUNT} AS name,CASE a.kind WHEN 'asset' THEN sum(l.debit_paise-l.credit_paise) END AS own,
                  CASE WHEN a.kind<>'asset' THEN sum(l.credit_paise-l.debit_paise) END AS owed,a.id AS id,a.code AS code
                FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                WHERE e.org_id=?1 AND e.entry_date<=?5 AND a.kind IN ('asset','liability','equity')
                GROUP BY a.id HAVING sum(l.debit_paise-l.credit_paise)<>0
                UNION ALL
                -- Years that are closed have nothing left in income and expense.
                SELECT 'equity','profit-not-closed',NULL,sum(l.credit_paise-l.debit_paise),NULL,'9'
                FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                WHERE e.org_id=?1 AND e.entry_date<=?5 AND a.kind IN ('income','expense')
                HAVING sum(l.credit_paise-l.debit_paise)<>0)
              ORDER BY section='equity',section='liability',code",
    },
    Def {
        key: "cash-flow",
        time: Period,
        link: "",
        columns: &[
            ("source", Label, false),
            ("money-in", Money, true),
            ("money-out", Money, true),
            ("balance", Money, true),
        ],
        sql: "SELECT what,sum(CASE WHEN n>0 THEN n END),sum(CASE WHEN n<0 THEN -n END),sum(v),NULL FROM (
                SELECT CASE WHEN p.side='customer' THEN 'from-customers' WHEN p.side='supplier' THEN 'to-suppliers'
                    WHEN e.source_type IN ('expense','expense_cancel') THEN 'expenses' ELSE 'by-hand' END AS what,
                  sum(l.debit_paise-l.credit_paise) AS n,sum(l.debit_paise-l.credit_paise) AS v,2 AS place
                FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                LEFT JOIN payments p ON p.id=e.source_id
                WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 AND a.role='money'
                GROUP BY e.id HAVING sum(l.debit_paise-l.credit_paise)<>0
                UNION ALL
                SELECT 'opening-balance',NULL,coalesce(sum(l.debit_paise-l.credit_paise),0),1
                FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id JOIN accounts a ON a.id=l.account_id
                WHERE e.org_id=?1 AND e.entry_date<?4 AND a.role='money')
              GROUP BY what ORDER BY min(place),what",
    },
    Def {
        key: "day-book",
        time: Period,
        link: "bill",
        columns: &[
            DATE,
            ("entry", Label, false),
            ("number", Text, false),
            ("party", Text, false),
            ("amount", Money, true),
        ],
        sql: "SELECT e.entry_date,CASE WHEN d.id IS NOT NULL THEN replace(d.doc_type,'_','-')
                  WHEN p.direction='in' THEN 'receipt-voucher' WHEN p.side='supplier' THEN 'payment-voucher'
                  WHEN p.id IS NOT NULL THEN 'refund-voucher' ELSE 'entry-'||replace(e.source_type,'_','-') END,
                coalesce(d.number,p.number,CAST(v.number AS TEXT),''),coalesce(d.buyer_name,c.name,x.paid_to,v.notes,''),
                sum(l.debit_paise),d.id
              FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id LEFT JOIN documents d ON d.id=e.source_id
              LEFT JOIN payments p ON p.id=e.source_id LEFT JOIN parties c ON c.id=p.party_id
              LEFT JOIN expenses x ON x.id=e.source_id LEFT JOIN journal_vouchers v ON v.id=e.source_id
              WHERE e.org_id=?1 AND e.entry_date BETWEEN ?4 AND ?5 GROUP BY e.id ORDER BY e.entry_date,e.id",
    },
];

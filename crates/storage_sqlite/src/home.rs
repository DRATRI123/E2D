//! Numbers of the first screen. Every number has a report or list behind it.
use crate::reports::SALES;
use crate::{Result, Store};
use bos_domain::{Date, Paise};
use bos_sync::access::Right;
use rusqlite::params;

/// The whole business, with all its places.
#[derive(Debug, Clone, Default)]
pub struct Home {
    /// Bills minus credit notes.
    pub sales_today: Paise,
    pub bills_today: i64,
    pub received_today: Paise,
    pub expenses_today: Paise,
    pub receivable: Paise,
    /// Money of customers that is still with us.
    pub advances: Paise,
    /// Unpaid bills of suppliers.
    pub payable: Paise,
    /// Batches in stock that are expired or expire within 30 days.
    pub expiring: i64,
    pub low_stock: i64,
    pub products: i64,
    pub parties: i64,
    pub drafts: i64,
    /// Sales of the last 7 days, oldest first.
    pub week: Vec<(Date, Paise)>,
}

/// This month until today, and numbers that take longer to find. Loaded after `Home`.
#[derive(Debug, Clone, Default)]
pub struct Month {
    pub sales: Paise,
    /// Bills of suppliers minus returns.
    /// None in this and the other amounts: this person may not see it.
    pub purchases: Option<Paise>,
    pub received: Paise,
    pub expenses: Option<Paise>,
    pub new_parties: i64,
    pub stock_value: Option<Paise>,
    /// Unpaid bills whose due date has passed, at any time.
    pub overdue: Paise,
    /// Sales without tax minus the cost of the goods sold.
    pub gross_profit: Option<Paise>,
    pub net_profit: Option<Paise>,
}

impl Store {
    pub fn home(&self) -> Result<Home> {
        let c = self.context()?;
        let today = self.today();
        let first = today.add_days(-6);
        let mut h = Home {
            week: (0..7).map(|i| (first.add_days(i), 0)).collect(),
            ..Default::default()
        };
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT d.doc_date,sum(CASE d.doc_type WHEN 'credit_note' THEN -d.payable_paise ELSE d.payable_paise END),
                    sum(d.doc_type IN ('tax_invoice','bill_of_supply'))
             FROM documents d JOIN document_status s ON s.document_id=d.id
             WHERE d.org_id=?1 AND d.doc_date BETWEEN ?2 AND ?3 AND +d.doc_type IN {SALES}
               AND s.cancelled_ms IS NULL GROUP BY d.doc_date"
        ))?;
        let mut rows = st.query(params![c.org, first.to_string(), today.to_string()])?;
        while let Some(r) = rows.next()? {
            let day: String = r.get(0)?;
            if let Some(w) = h.week.iter_mut().find(|w| w.0.to_string() == day) {
                w.1 = r.get(1)?;
                if w.0 == today {
                    h.bills_today = r.get(2)?;
                }
            }
        }
        h.sales_today = h.week[6].1;
        (h.received_today, h.expenses_today) = self.money_between(today, today)?;
        h.receivable = -self.balance("1100")?;
        h.advances = self.balance("2000")?;
        h.payable = self.balance("2010")?;
        h.expiring = self.conn.query_row(
            "SELECT count(*) FROM batches b JOIN batch_balances k ON k.batch_id=b.id
             WHERE b.org_id=?1 AND b.expires_on<=?2 AND k.warehouse_id=?3 AND k.qty_e3>0",
            [&c.org, &today.add_days(30).to_string(), &c.warehouse],
            |r| r.get(0),
        )?;
        // "+" makes SQLite read the products in file order. By index it was 15 times slower.
        (h.products, h.low_stock) = self.conn.query_row(
            "SELECT count(*), coalesce(sum(p.track_stock=1 AND coalesce(b.qty_e3,0)<=p.low_stock_e3),0)
             FROM products p LEFT JOIN stock_balances b ON b.product_id=p.id AND b.warehouse_id=?2
             WHERE +p.org_id=?1 AND p.archived=0",
            [&c.org, &c.warehouse],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        (h.parties, h.drafts) = self.conn.query_row(
            "SELECT (SELECT count(*) FROM parties WHERE org_id=?1 AND archived=0),(SELECT count(*) FROM drafts)",
            [&c.org],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(h)
    }

    pub fn month(&self) -> Result<Month> {
        let c = self.context()?;
        let today = self.today();
        let first: Date = format!("{}-01", &today.to_string()[..7]).parse()?;
        let (from, to) = (first.to_string(), today.to_string());
        let mut m = Month::default();
        let see = |r: Right| c.access.has(r);
        let (received, expenses) = self.money_between(first, today)?;
        m.received = received;
        m.expenses = (see(Right::Expenses) || see(Right::SeeBooks)).then_some(expenses);
        m.sales = self.conn.query_row(
            &format!(
                "SELECT coalesce(sum(CASE d.doc_type WHEN 'credit_note' THEN -d.payable_paise ELSE d.payable_paise END),0)
                 FROM documents d JOIN document_status s ON s.document_id=d.id
                 WHERE d.org_id=?1 AND d.doc_date BETWEEN ?2 AND ?3 AND +d.doc_type IN {SALES} AND s.cancelled_ms IS NULL"
            ),
            [&c.org, &from, &to],
            |r| r.get(0),
        )?;
        let purchases = self.conn.query_row(
            "SELECT coalesce(sum(CASE d.doc_type WHEN 'purchase_return' THEN -d.payable_paise ELSE d.payable_paise END),0)
             FROM documents d JOIN document_status s ON s.document_id=d.id WHERE d.org_id=?1 AND d.doc_date BETWEEN ?2 AND ?3
               AND +d.doc_type IN ('purchase_invoice','purchase_return') AND s.cancelled_ms IS NULL",
            [&c.org, &from, &to],
            |r| r.get(0),
        )?;
        m.purchases = see(Right::SeeCost).then_some(purchases);
        m.overdue = self.conn.query_row(
            "SELECT coalesce(sum(d.payable_paise-s.paid_paise),0) FROM documents d
             JOIN document_status s ON s.document_id=d.id
             WHERE d.org_id=?1 AND d.due_date<?2 AND s.cancelled_ms IS NULL
               AND +d.doc_type IN ('tax_invoice','bill_of_supply','sales_debit_note')",
            [&c.org, &to],
            |r| r.get(0),
        )?;
        if see(Right::SeeCost) && see(Right::SeeBooks) {
            m.stock_value = Some(-self.balance("1200")?);
        }
        let start_ms = first.days() * 86_400_000 - i64::from(c.tz_offset_min) * 60_000;
        m.new_parties = self.conn.query_row(
            "SELECT count(*) FROM parties WHERE org_id=?1 AND archived=0 AND created_ms>=?2",
            params![c.org, start_ms],
            |r| r.get(0),
        )?;
        if self.sees_everything()? {
            let (mut gross, mut net) = (0, 0);
            for (code, kind, amount) in self.profit_lines(first, today)? {
                net += amount;
                if kind == "income" || code == "5000" {
                    gross += amount;
                }
            }
            (m.gross_profit, m.net_profit) = (Some(gross), Some(net));
        }
        Ok(m)
    }

    /// Money that came in from customers, and expenses.
    fn money_between(&self, from: Date, to: Date) -> Result<(Paise, Paise)> {
        let c = self.context()?;
        Ok(self
            .conn
            .prepare_cached(
                "SELECT (SELECT coalesce(sum(p.amount_paise),0) FROM payments p JOIN payment_status s ON s.payment_id=p.id
                         WHERE p.org_id=?1 AND p.pay_date BETWEEN ?2 AND ?3 AND p.direction='in' AND p.side='customer' AND s.cancelled_ms IS NULL),
                        (SELECT coalesce(sum(e.amount_paise),0) FROM expenses e JOIN expense_status s ON s.expense_id=e.id
                         WHERE e.org_id=?1 AND e.expense_date BETWEEN ?2 AND ?3 AND s.cancelled_ms IS NULL)",
            )?
            .query_row([&c.org, &from.to_string(), &to.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    /// Credit minus debit of one account.
    fn balance(&self, code: &str) -> Result<Paise> {
        let c = self.context()?;
        Ok(self.conn.query_row(
            "SELECT -coalesce(sum(b.balance_paise),0) FROM account_balances b JOIN accounts a ON a.id=b.account_id
             WHERE a.org_id=?1 AND a.code=?2",
            [&c.org, code],
            |r| r.get(0),
        )?)
    }
}

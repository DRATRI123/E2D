//! Daily work of the team: attendance, tasks, sales targets, and what everybody did.
use crate::setup::clean;
use crate::{Error, Result, Store};
use bos_domain::{Date, Paise};
use bos_sync::access::Right;
use bos_sync::fixed_id;
use rusqlite::params;

#[derive(Debug, Clone)]
pub struct AttendanceRow {
    pub user_id: String,
    pub name: String,
    /// present, half, leave, absent, or empty when nobody marked it
    pub state: String,
    pub note: String,
    pub marked_by: String,
}

/// Days of one person in a month.
#[derive(Debug, Clone)]
pub struct AttendanceTotal {
    pub user_id: String,
    pub name: String,
    pub present: i64,
    pub half: i64,
    pub leave: i64,
    pub absent: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub details: String,
    /// Everybody when empty.
    pub for_user: Option<String>,
    pub due_on: Option<Date>,
}

#[derive(Debug, Clone)]
pub struct TaskRow {
    pub task: Task,
    pub for_name: String,
    pub made_by: String,
    pub done_ms: Option<i64>,
    pub done_by: String,
    pub late: bool,
}

/// What a person, or the whole shop, wants to sell in a month, and what was billed until now.
#[derive(Debug, Clone)]
pub struct TargetRow {
    /// The whole shop when empty.
    pub user_id: Option<String>,
    pub name: String,
    pub target_paise: Paise,
    /// Bills less credit notes, with tax.
    pub billed_paise: Paise,
}

#[derive(Debug, Clone)]
pub struct ActivityRow {
    pub id: String,
    pub at_ms: i64,
    pub person: String,
    pub device: String,
    /// Such as `document.finalized`.
    pub event: String,
    /// Bill number or name of the record, when there is one.
    pub title: String,
    pub reason: String,
}

const STATES: [&str; 4] = ["present", "half", "leave", "absent"];

fn month_ok(month: &str) -> Result<()> {
    match format!("{month}-01").parse::<Date>() {
        Ok(_) => Ok(()),
        Err(_) => Err(Error::Invalid("month")),
    }
}

impl Store {
    pub fn attendance(&self, day: Date) -> Result<Vec<AttendanceRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT u.id,u.name,coalesce(a.state,''),coalesce(a.note,''),coalesce(m.name,'')
             FROM users u LEFT JOIN attendance a ON a.user_id=u.id AND a.day=?2 LEFT JOIN users m ON m.id=a.marked_by
             WHERE u.org_id=?1 AND (u.ended_ms IS NULL OR a.id IS NOT NULL) ORDER BY u.name COLLATE NOCASE,u.id",
        )?;
        let rows = st.query_map(params![c.org, day.to_string()], |r| {
            Ok(AttendanceRow {
                user_id: r.get(0)?,
                name: r.get(1)?,
                state: r.get(2)?,
                note: r.get(3)?,
                marked_by: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `month` as yyyy-mm.
    pub fn attendance_month(&self, month: &str) -> Result<Vec<AttendanceTotal>> {
        month_ok(month)?;
        let mut st = self.conn.prepare_cached(
            "SELECT u.id,u.name,sum(a.state='present'),sum(a.state='half'),sum(a.state='leave'),sum(a.state='absent')
             FROM attendance a JOIN users u ON u.id=a.user_id WHERE a.org_id=?1 AND a.day BETWEEN ?2||'-01' AND ?2||'-31'
             GROUP BY u.id ORDER BY u.name COLLATE NOCASE,u.id",
        )?;
        let rows = st.query_map(params![self.context()?.org, month], |r| {
            Ok(AttendanceTotal {
                user_id: r.get(0)?,
                name: r.get(1)?,
                present: r.get(2)?,
                half: r.get(3)?,
                leave: r.get(4)?,
                absent: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_attendance(
        &mut self,
        user: &str,
        day: Date,
        state: &str,
        note: &str,
    ) -> Result<()> {
        if !STATES.contains(&state) {
            return Err(Error::Invalid("state"));
        }
        if day > self.today() {
            return Err(Error::Invalid("date"));
        }
        let day = day.to_string();
        // The same person and day give the same record on every device.
        let id = fixed_id(&["attendance", &self.context()?.org, user, &day]);
        self.action(|a| {
            a.changed("attendance", "attendance.marked", &id, || {
                a.tx.execute(
                    "INSERT INTO attendance VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT (id) DO UPDATE SET
                       state=excluded.state,note=excluded.note,marked_by=excluded.marked_by,updated_ms=excluded.updated_ms",
                    params![id, a.ctx.org, user, day, state, clean(note), a.ctx.user, a.now],
                )?;
                Ok(())
            })
        })
    }

    /// Open tasks first. `mine`: for this person or for everybody.
    pub fn tasks(&self, mine: bool, done: bool) -> Result<Vec<TaskRow>> {
        let (c, today) = (self.context()?, self.today().to_string());
        let mut st = self.conn.prepare_cached(
            "SELECT t.id,t.title,t.details,t.for_user,t.due_on,coalesce(f.name,''),m.name,t.done_ms,coalesce(d.name,'')
             FROM tasks t JOIN users m ON m.id=t.made_by LEFT JOIN users f ON f.id=t.for_user LEFT JOIN users d ON d.id=t.done_by
             WHERE t.org_id=?1 AND t.archived=0 AND (t.done_ms IS NOT NULL)=?2
               AND (NOT ?3 OR t.for_user IS NULL OR t.for_user=?4)
             ORDER BY CASE WHEN ?2 THEN -t.done_ms END,t.due_on IS NULL,t.due_on,t.id LIMIT 300",
        )?;
        let rows = st.query_map(params![c.org, done, mine, c.user], |r| {
            let due: Option<String> = r.get(4)?;
            Ok(TaskRow {
                late: !done && due.as_ref().is_some_and(|d| *d < today),
                task: Task {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    details: r.get(2)?,
                    for_user: r.get(3)?,
                    due_on: due.and_then(|d| d.parse().ok()),
                },
                for_name: r.get(5)?,
                made_by: r.get(6)?,
                done_ms: r.get(7)?,
                done_by: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_task(&mut self, t: &Task) -> Result<()> {
        let title = clean(&t.title);
        if title.is_empty() {
            return Err(Error::Required("title"));
        }
        let due = t.due_on.map(|d| d.to_string());
        self.action(|a| {
            a.changed("tasks", "task.saved", &t.id, || {
                a.tx.execute(
                    "INSERT INTO tasks (id,org_id,title,details,for_user,due_on,made_by,updated_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
                     ON CONFLICT (id) DO UPDATE SET title=excluded.title,details=excluded.details,for_user=excluded.for_user,
                       due_on=excluded.due_on,updated_ms=excluded.updated_ms",
                    params![t.id, a.ctx.org, title, t.details.trim(), t.for_user, due, a.ctx.user, a.now],
                )?;
                Ok(())
            })
        })
    }

    pub fn finish_task(&mut self, id: &str, done: bool) -> Result<()> {
        self.action(|a| {
            a.changed(
                "tasks",
                if done { "task.done" } else { "task.opened" },
                id,
                || {
                    a.tx.execute(
                        "UPDATE tasks SET done_ms=?2,done_by=?3,updated_ms=?4 WHERE id=?1",
                        params![
                            id,
                            done.then_some(a.now),
                            done.then_some(&a.ctx.user),
                            a.now
                        ],
                    )?;
                    Ok(())
                },
            )
        })
    }

    pub fn archive_task(&mut self, id: &str) -> Result<()> {
        self.action(|a| {
            a.changed("tasks", "task.archived", id, || {
                a.tx.execute(
                    "UPDATE tasks SET archived=1,updated_ms=?2 WHERE id=?1",
                    params![id, a.now],
                )?;
                Ok(())
            })
        })
    }

    /// The whole shop first, then every person. `month` as yyyy-mm.
    pub fn targets(&self, month: &str) -> Result<Vec<TargetRow>> {
        month_ok(month)?;
        let mut st = self.conn.prepare_cached(
            "WITH sold AS (
               SELECT d.user_id,sum(CASE d.doc_type WHEN 'credit_note' THEN -d.payable_paise ELSE d.payable_paise END) paise
               FROM documents d JOIN document_status s ON s.document_id=d.id
               WHERE d.org_id=?1 AND d.doc_date BETWEEN ?2||'-01' AND ?2||'-31' AND s.cancelled_ms IS NULL
                 AND d.doc_type IN ('tax_invoice','bill_of_supply','credit_note') GROUP BY d.user_id)
             SELECT NULL,'',coalesce((SELECT amount_paise FROM targets WHERE org_id=?1 AND month=?2 AND user_id IS NULL),0),
                    coalesce((SELECT sum(paise) FROM sold),0),0
             UNION ALL
             SELECT u.id,u.name,coalesce(t.amount_paise,0),coalesce(s.paise,0),1 FROM users u
               LEFT JOIN targets t ON t.user_id=u.id AND t.month=?2 LEFT JOIN sold s ON s.user_id=u.id
               WHERE u.org_id=?1 AND (u.ended_ms IS NULL OR s.paise IS NOT NULL OR t.id IS NOT NULL)
             ORDER BY 5,2",
        )?;
        let rows = st.query_map(params![self.context()?.org, month], |r| {
            Ok(TargetRow {
                user_id: r.get(0)?,
                name: r.get(1)?,
                target_paise: r.get(2)?,
                billed_paise: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_target(&mut self, user: Option<&str>, month: &str, amount: Paise) -> Result<()> {
        month_ok(month)?;
        if amount < 0 {
            return Err(Error::Invalid("amount"));
        }
        let id = fixed_id(&[
            "target",
            &self.context()?.org,
            user.unwrap_or_default(),
            month,
        ]);
        self.action(|a| {
            a.changed("targets", "target.saved", &id, || {
                a.tx.execute(
                    "INSERT INTO targets VALUES (?1,?2,?3,?4,?5,?6)
                     ON CONFLICT (id) DO UPDATE SET amount_paise=excluded.amount_paise,updated_ms=excluded.updated_ms",
                    params![id, a.ctx.org, user, month, amount, a.now],
                )?;
                Ok(())
            })
        })
    }

    /// Who did what, newest first. `before` is the last id of the page before.
    pub fn activity(
        &self,
        user: Option<&str>,
        before: Option<&str>,
        limit: u32,
    ) -> Result<Vec<ActivityRow>> {
        let c = self.context()?;
        if !c.access.has(Right::SeeActivity) {
            return Err(Error::NotAllowed {
                entity: String::new(),
                needs: vec![],
            });
        }
        let mut st = self.conn.prepare_cached(
            "SELECT l.id,l.created_ms,coalesce(u.name,''),coalesce(d.name,''),l.action,l.reason,
               coalesce((SELECT number FROM documents WHERE id=l.entity_id),(SELECT number FROM payments WHERE id=l.entity_id),
                 (SELECT name FROM parties WHERE id=l.entity_id),(SELECT name FROM products WHERE id=l.entity_id),
                 (SELECT name FROM users WHERE id=l.entity_id),(SELECT title FROM tasks WHERE id=l.entity_id),'')
             FROM audit_logs l LEFT JOIN users u ON u.id=l.user_id LEFT JOIN devices d ON d.id=l.device_id
             WHERE l.org_id=?1 AND (?2 IS NULL OR l.user_id=?2) AND (?3 IS NULL OR l.id<?3) ORDER BY l.id DESC LIMIT ?4",
        )?;
        let rows = st.query_map(params![c.org, user, before, limit], |r| {
            Ok(ActivityRow {
                id: r.get(0)?,
                at_ms: r.get(1)?,
                person: r.get(2)?,
                device: r.get(3)?,
                event: r.get(4)?,
                reason: r.get(5)?,
                title: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

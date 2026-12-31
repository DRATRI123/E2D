//! The people of the business: roles, rights and limits, their devices, and questions that need
//! somebody with more rights.
use crate::db::Change;
use crate::setup::{clean, clean_phone};
use crate::{Error, Result, Store};
use bos_sync::Row;
use bos_sync::access::{Access, Limits, Need, Right, Role};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub phone: String,
    /// Code of a role, or `custom` with `role_id`.
    pub role: String,
    pub role_id: Option<String>,
    /// all, branch or own
    pub scope: String,
    pub branch_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PersonRow {
    pub person: Person,
    /// Name of an own role, empty for one that comes with the app.
    pub role_name: String,
    pub left: bool,
    /// The person who uses this device.
    pub me: bool,
}

/// A role that the owner made.
#[derive(Debug, Clone, Default)]
pub struct CustomRole {
    pub id: String,
    pub name: String,
    /// Codes of rights.
    pub rights: Vec<String>,
    pub limits: Limits,
}

#[derive(Debug, Clone)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub series: String,
    pub person: String,
    pub branch: String,
    pub removed: bool,
    pub this: bool,
}

#[derive(Debug, Clone)]
pub struct ApprovalRow {
    pub id: String,
    pub title: String,
    pub reason: String,
    /// What is asked for: right, kind and amount.
    pub needs: Vec<AskedNeed>,
    pub asked_by: String,
    pub created_ms: i64,
    /// approved, refused or empty
    pub answer: String,
    pub answered_by: String,
    pub note: String,
    pub used: bool,
    /// This person asked for it.
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AskedNeed {
    pub right: String,
    pub what: String,
    pub amount: i64,
}

/// Something that only a person can sort out after devices met again.
#[derive(Debug, Clone)]
pub struct QuestionRow {
    pub id: String,
    /// two_values, server_kept, removed, stock_below_zero, paid_twice ...
    pub kind: String,
    pub entity: String,
    pub entity_id: String,
    /// Bill number or name of the record.
    pub title: String,
    pub field: String,
    pub kept: String,
    pub other: String,
    pub person: String,
    pub created_ms: i64,
}

impl From<Need> for AskedNeed {
    fn from(n: Need) -> Self {
        Self {
            right: n.right.code(),
            what: n.what.into(),
            amount: n.amount,
        }
    }
}

fn plain(v: &str) -> String {
    match serde_json::from_str::<Value>(v) {
        Ok(Value::String(s)) => s,
        Ok(Value::Null) | Err(_) => String::new(),
        Ok(other) => other.to_string(),
    }
}

impl Store {
    // ---------------------------------------------------------------- people

    pub fn people(&self) -> Result<Vec<PersonRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT u.id,u.name,u.phone,u.role,u.custom_role_id,u.scope,u.branch_id,coalesce(r.name,''),u.ended_ms IS NOT NULL
             FROM users u LEFT JOIN custom_roles r ON r.id=u.custom_role_id AND u.role='custom'
             WHERE u.org_id=?1 ORDER BY u.ended_ms IS NOT NULL,u.role<>'owner',u.name COLLATE NOCASE",
        )?;
        let rows = st.query_map([&c.org], |r| {
            let id: String = r.get(0)?;
            Ok(PersonRow {
                me: id == c.user,
                person: Person {
                    id,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    role: r.get(3)?,
                    role_id: r.get(4)?,
                    scope: r.get(5)?,
                    branch_id: r.get(6)?,
                },
                role_name: r.get(7)?,
                left: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn access_of(&self, p: &Person) -> Result<Access> {
        let user =
            json!({ "id": p.id, "role": p.role, "scope": p.scope, "branch_id": p.branch_id });
        let custom = match (&p.role_id, p.role.as_str()) {
            (Some(id), "custom") => {
                let sql =
                    "SELECT rights_json,limits_json FROM custom_roles WHERE id=?1 AND archived=0";
                let row = self
                    .conn
                    .query_row(sql, [id], |r| Ok(json!({ "rights_json": r.get::<_, String>(0)?, "limits_json": r.get::<_, String>(1)? })))
                    .optional()?;
                Some(row.ok_or(Error::NotFound("role"))?)
            }
            (_, "custom") => return Err(Error::Required("role")),
            _ => None,
        };
        let row = |v: &Value| -> Row { v.as_object().cloned().unwrap_or_default() };
        Ok(Access::from_rows(
            &row(&user),
            custom.as_ref().map(row).as_ref(),
        ))
    }

    /// Nobody gives more rights than they have, and only an owner touches an owner.
    fn may_manage(&self, p: &Person) -> Result<()> {
        let (me, own) = (self.context()?.user, self.access()?);
        let mine: String =
            self.conn
                .query_row("SELECT role FROM users WHERE id=?1", [&me], |r| r.get(0))?;
        let theirs = self.access_of(p)?;
        if mine != "owner" && (p.role == "owner" || !theirs.rights.is_subset(&own.rights)) {
            return Err(Error::NotAllowed {
                entity: p.id.clone(),
                needs: vec![Need {
                    right: Right::Staff,
                    what: "staff",
                    entity: p.id.clone(),
                    amount: 0,
                }],
            });
        }
        Ok(())
    }

    fn find_person(&self, id: &str) -> Result<Option<Person>> {
        Ok(self
            .people()?
            .into_iter()
            .map(|p| p.person)
            .find(|p| p.id == id))
    }

    pub fn save_person(&mut self, p: &Person) -> Result<()> {
        let name = clean(&p.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        if p.role != "custom" && Role::parse(&p.role).is_none() {
            return Err(Error::Invalid("role"));
        }
        let branch = match p.scope.as_str() {
            "all" | "own" => None,
            "branch" => Some(p.branch_id.clone().ok_or(Error::Required("branch"))?),
            _ => return Err(Error::Invalid("scope")),
        };
        let phone = clean_phone(&p.phone)?;
        self.may_manage(p)?;
        if let Some(old) = self.find_person(&p.id)? {
            self.may_manage(&old)?;
            if old.role == "owner" && p.role != "owner" {
                self.other_owner(&p.id)?;
            }
        }
        let role_id = p.role_id.clone().filter(|_| p.role == "custom");
        self.action(|a| {
            a.changed("users", "user.saved", &p.id, || {
                a.tx.execute(
                    "INSERT INTO users (id,org_id,name,role,custom_role_id,phone,scope,branch_id,updated_ms)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT (id) DO UPDATE SET name=excluded.name,role=excluded.role,
                       custom_role_id=excluded.custom_role_id,phone=excluded.phone,scope=excluded.scope,
                       branch_id=excluded.branch_id,updated_ms=excluded.updated_ms",
                    params![p.id, a.ctx.org, name, p.role, role_id, phone, p.scope, branch, a.now],
                )?;
                Ok(())
            })
        })?;
        self.ctx = crate::setup::load_context(&self.conn)?;
        Ok(())
    }

    /// The business always keeps one owner who is there.
    fn other_owner(&self, id: &str) -> Result<()> {
        let sql = "SELECT EXISTS (SELECT 1 FROM users WHERE role='owner' AND ended_ms IS NULL AND id<>?1)";
        if self.conn.query_row(sql, [id], |r| r.get(0))? {
            Ok(())
        } else {
            Err(Error::Required("owner"))
        }
    }

    /// Somebody leaves, or comes back. The name stays on old bills; the devices are signed out.
    pub fn set_person_left(&mut self, id: &str, left: bool) -> Result<()> {
        let p = self.find_person(id)?.ok_or(Error::NotFound("person"))?;
        self.may_manage(&p)?;
        if left && p.role == "owner" {
            self.other_owner(id)?;
        }
        self.action(|a| {
            let event = if left { "user.left" } else { "user.returned" };
            a.changed("users", event, id, || {
                let sql = "UPDATE users SET ended_ms=?2,updated_ms=?3 WHERE id=?1";
                a.tx.execute(sql, params![id, left.then_some(a.now), a.now])?;
                Ok(())
            })
        })
    }

    pub fn custom_roles(&self) -> Result<Vec<CustomRole>> {
        let sql = "SELECT id,name,rights_json,limits_json FROM custom_roles WHERE archived=0 ORDER BY name COLLATE NOCASE";
        let mut st = self.conn.prepare_cached(sql)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(id, name, rights, limits)| {
                Ok(CustomRole {
                    id,
                    name,
                    rights: serde_json::from_str(&rights)?,
                    limits: serde_json::from_str(&limits)?,
                })
            })
            .collect()
    }

    pub fn save_custom_role(&mut self, role: &CustomRole) -> Result<()> {
        let name = clean(&role.name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        let rights: Vec<Right> = role
            .rights
            .iter()
            .map(|c| Right::parse(c).ok_or(Error::Invalid("right")))
            .collect::<Result<_>>()?;
        let l = &role.limits;
        let good = l.discount_bp.is_none_or(|d| (0..=10_000).contains(&d))
            && [l.refund_paise, l.payment_paise]
                .iter()
                .flatten()
                .all(|a| *a >= 0);
        if !good {
            return Err(Error::Invalid("limit"));
        }
        let own = self.access()?;
        if let Some(r) = rights.iter().find(|r| !own.has(**r)) {
            let need = Need {
                right: *r,
                what: "staff",
                entity: role.id.clone(),
                amount: 0,
            };
            return Err(Error::NotAllowed {
                entity: role.id.clone(),
                needs: vec![need],
            });
        }
        let (rights, limits) = (serde_json::to_string(&rights)?, serde_json::to_string(l)?);
        self.action(|a| {
            a.changed("custom_roles", "role.saved", &role.id, || {
                a.tx.execute(
                    "INSERT INTO custom_roles (id,org_id,name,rights_json,limits_json,updated_ms) VALUES (?1,?2,?3,?4,?5,?6)
                     ON CONFLICT (id) DO UPDATE SET name=excluded.name,rights_json=excluded.rights_json,
                       limits_json=excluded.limits_json,updated_ms=excluded.updated_ms",
                    params![role.id, a.ctx.org, name, rights, limits, a.now],
                )?;
                Ok(())
            })
        })
    }

    pub fn role_codes() -> Vec<String> {
        Role::ALL.iter().map(|r| r.code()).collect()
    }

    /// Rights and limits that a role of the app comes with, to show them and to start an own role.
    pub fn role_access(role: &str) -> Result<(Vec<String>, Limits)> {
        let role = Role::parse(role).ok_or(Error::Invalid("role"))?;
        let a = Access::of(role, bos_sync::access::Scope::All);
        Ok((a.rights.iter().map(|r| r.code()).collect(), a.limits))
    }

    // ---------------------------------------------------------------- devices

    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT d.id,d.name,d.series,coalesce(u.name,''),b.name,d.removed_ms IS NOT NULL FROM devices d
             JOIN branches b ON b.id=d.branch_id LEFT JOIN users u ON u.id=d.user_id
             WHERE d.org_id=?1 ORDER BY d.removed_ms IS NOT NULL,d.id",
        )?;
        let rows = st.query_map([&c.org], |r| {
            let id: String = r.get(0)?;
            Ok(DeviceRow {
                this: id == c.device,
                id,
                name: r.get(1)?,
                series: r.get(2)?,
                person: r.get(3)?,
                branch: r.get(4)?,
                removed: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Signs a lost or old device out. What it did not send yet waits on the server for the owner.
    pub fn remove_device(&mut self, id: &str) -> Result<()> {
        if id == self.context()?.device {
            return Err(Error::Invalid("this_device"));
        }
        self.action(|a| {
            a.changed("devices", "device.removed", id, || {
                a.tx.execute(
                    "UPDATE devices SET removed_ms=?2 WHERE id=?1",
                    params![id, a.now],
                )?;
                Ok(())
            })
        })
    }

    pub fn rename_device(&mut self, id: &str, name: &str) -> Result<()> {
        let name = clean(name);
        if name.is_empty() {
            return Err(Error::Required("name"));
        }
        self.action(|a| {
            a.changed("devices", "device.renamed", id, || {
                a.tx.execute("UPDATE devices SET name=?2 WHERE id=?1", params![id, name])?;
                Ok(())
            })
        })
    }

    // ---------------------------------------------------------------- approvals

    /// Asks somebody with more rights to allow one action. `needs` comes with [`Error::NotAllowed`].
    pub fn ask_approval(
        &mut self,
        entity: &str,
        needs: &[AskedNeed],
        title: &str,
        reason: &str,
    ) -> Result<String> {
        let (title, reason) = (clean(title), clean(reason));
        if needs.is_empty() || title.is_empty() {
            return Err(Error::Required("reason"));
        }
        if needs.iter().any(|n| Right::parse(&n.right).is_none()) {
            return Err(Error::Invalid("right"));
        }
        let needs = serde_json::to_string(needs)?;
        self.action(|a| {
            let id = a.id();
            a.tx.execute(
                "INSERT INTO approvals (id,org_id,needs_json,entity_id,title,reason,asked_by,device_id,created_ms)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![id, a.ctx.org, needs, entity, title, reason, a.ctx.user, a.ctx.device, a.now],
            )?;
            a.record("approval.asked", &id, Change { reason: &reason, ..Default::default() })?;
            Ok(id)
        })
    }

    pub fn approvals(&self, open_only: bool) -> Result<Vec<ApprovalRow>> {
        let c = self.context()?;
        let mut st = self.conn.prepare_cached(
            "SELECT p.id,p.title,p.reason,p.needs_json,u.name,p.created_ms,coalesce(p.answer,''),coalesce(w.name,''),
                    p.note,p.used_ms IS NOT NULL,p.asked_by=?2
             FROM approvals p JOIN users u ON u.id=p.asked_by LEFT JOIN users w ON w.id=p.answered_by
             WHERE p.org_id=?1 AND (p.answer IS NULL OR NOT ?3) ORDER BY p.answer IS NOT NULL,p.created_ms DESC LIMIT 200",
        )?;
        let rows = st
            .query_map(params![c.org, c.user, open_only], |r| {
                Ok((
                    ApprovalRow {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        reason: r.get(2)?,
                        needs: vec![],
                        asked_by: r.get(4)?,
                        created_ms: r.get(5)?,
                        answer: r.get(6)?,
                        answered_by: r.get(7)?,
                        note: r.get(8)?,
                        used: r.get(9)?,
                        mine: r.get(10)?,
                    },
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(row, needs)| {
                Ok(ApprovalRow {
                    needs: serde_json::from_str(&needs)?,
                    ..row
                })
            })
            .collect()
    }

    pub fn answer_approval(&mut self, id: &str, approve: bool, note: &str) -> Result<()> {
        let sql = "SELECT needs_json,asked_by,answer IS NOT NULL FROM approvals WHERE id=?1";
        let (needs, asked_by, answered): (String, String, bool) = self
            .conn
            .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .ok_or(Error::NotFound("approval"))?;
        let c = self.context()?;
        if answered {
            return Err(Error::NotOpen(String::new()));
        }
        let missing = missing_for(&c.access, &needs)?;
        if approve && (asked_by == c.user || !missing.is_empty()) {
            return Err(Error::NotAllowed {
                entity: id.into(),
                needs: missing,
            });
        }
        self.action(|a| {
            a.tx.execute(
                "UPDATE approvals SET answer=?2,answered_by=?3,answered_ms=?4,note=?5 WHERE id=?1",
                params![
                    id,
                    if approve { "approved" } else { "refused" },
                    a.ctx.user,
                    a.now,
                    clean(note)
                ],
            )?;
            a.record(
                "approval.answered",
                id,
                Change {
                    reason: note,
                    ..Default::default()
                },
            )
        })
    }

    // ---------------------------------------------------------------- questions

    pub fn questions(&self) -> Result<Vec<QuestionRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT q.id,q.kind,q.entity,q.entity_id,q.field,q.kept_json,q.other_json,coalesce(u.name,''),q.created_ms,
               coalesce((SELECT number FROM documents WHERE id=q.entity_id),(SELECT number FROM payments WHERE id=q.entity_id),
                 (SELECT name FROM parties WHERE id=q.entity_id),(SELECT name FROM products WHERE id=q.entity_id),
                 (SELECT p.name||' · '||s.serial_no FROM serials s JOIN products p ON p.id=s.product_id WHERE s.id=q.entity_id),
                 (SELECT p.name||' · '||b.batch_no FROM batches b JOIN products p ON p.id=b.product_id WHERE b.id=q.entity_id),
                 (SELECT name FROM users WHERE id=q.entity_id),(SELECT title FROM tasks WHERE id=q.entity_id),
                 (SELECT name FROM price_lists WHERE id=q.entity_id),(SELECT name FROM branches WHERE id=q.entity_id),
                 (SELECT name FROM warehouses WHERE id=q.entity_id),(SELECT name FROM custom_roles WHERE id=q.entity_id),
                 (SELECT code FROM coupons WHERE id=q.entity_id),(SELECT name FROM accounts WHERE id=q.entity_id),'')
             FROM attention q LEFT JOIN users u ON u.id=q.user_id WHERE q.resolved_ms IS NULL ORDER BY q.created_ms,q.id LIMIT 500",
        )?;
        let rows = st.query_map([], |r| {
            let field: String = r.get(4)?;
            let value = |at| self.named(&field, plain(&r.get::<_, String>(at)?));
            Ok(QuestionRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                entity: r.get(2)?,
                entity_id: r.get(3)?,
                kept: value(5)?,
                other: value(6)?,
                field,
                person: r.get(7)?,
                created_ms: r.get(8)?,
                title: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The name behind an id, so that a person can choose. Other values stay as they are.
    fn named(&self, field: &str, value: String) -> rusqlite::Result<String> {
        let table = match field {
            "price_list_id" => "price_lists",
            "branch_id" => "branches",
            "custom_role_id" => "custom_roles",
            "for_user" => "users",
            _ => return Ok(value),
        };
        let sql = format!("SELECT name FROM {table} WHERE id=?1");
        let name = self
            .conn
            .query_row(&sql, [&value], |r| r.get(0))
            .optional()?;
        Ok(name.unwrap_or(value))
    }

    /// Closes a question. With `take_other` the value that was not kept is written into the record.
    pub fn answer_question(&mut self, id: &str, take_other: bool) -> Result<()> {
        let sql = "SELECT kind,entity,entity_id,field,other_json FROM attention WHERE id=?1 AND resolved_ms IS NULL";
        let (kind, entity, record, field, other): (String, String, String, String, String) = self
            .conn
            .query_row(sql, [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?
            .ok_or(Error::NotFound("question"))?;
        let two = matches!(kind.as_str(), "two_values" | "server_kept");
        if take_other && !two {
            return Err(Error::Invalid("question"));
        }
        self.action(|a| {
            if take_other {
                a.put_other(&entity, &record, &field, &serde_json::from_str(&other)?)?;
            }
            a.tx.execute(
                "UPDATE attention SET resolved_ms=?2,resolved_by=?3,chosen=?4 WHERE id=?1",
                params![
                    id,
                    a.now,
                    a.ctx.user,
                    if take_other { "other" } else { "kept" }
                ],
            )?;
            a.record(
                "question.answered",
                id,
                Change {
                    reason: &field,
                    ..Default::default()
                },
            )
        })
    }
}

/// Parts of an approval that this person may not do alone, and so cannot allow either.
fn missing_for(access: &Access, needs: &str) -> Result<Vec<Need>> {
    let list: Vec<AskedNeed> = serde_json::from_str(needs)?;
    list.into_iter()
        .map(|n| {
            let right = Right::parse(&n.right).ok_or(Error::Invalid("right"))?;
            let what = if n.what == "discount" {
                "discount"
            } else {
                "approval"
            };
            Ok(Need {
                right,
                what,
                entity: String::new(),
                amount: n.amount,
            })
        })
        .filter(|n| n.as_ref().map_or(true, |n| !access.covers(n)))
        .collect()
}

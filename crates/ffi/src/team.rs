//! Server, sync, staff, approvals and the daily work of the team. Everything that speaks to the
//! server waits for the answer, so the app calls it away from the screen.
use crate::{Core, SystemEnv, types::*};
use bos_client::{Client, Code, Signed};
use bos_domain::{Date, Paise};
use bos_storage_sqlite as s;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub type LinkState = s::LinkState;
#[uniffi::remote(Enum)]
pub enum LinkState {
    Off,
    Sending,
    Loading,
    Ready,
}

pub type SyncInfo = s::SyncInfo;
#[uniffi::remote(Record)]
pub struct SyncInfo {
    pub state: LinkState,
    pub server: String,
    pub waiting: i64,
    pub refused: i64,
    pub questions: i64,
    pub last_ok_ms: Option<i64>,
    pub problem: String,
    pub clock_off_ms: Option<i64>,
    pub percent: i64,
}

pub type RefusedRow = s::RefusedRow;
#[uniffi::remote(Record)]
pub struct RefusedRow {
    pub event_id: String,
    pub kind: String,
    pub entity_id: String,
    pub made_ms: i64,
    pub reason: String,
    pub detail: String,
    pub title: String,
    pub depending: i64,
}

pub type ServerBackup = s::ServerBackup;
#[uniffi::remote(Record)]
pub struct ServerBackup {
    pub on: bool,
    pub last_ms: Option<i64>,
    pub due: bool,
}

pub type Person = s::Person;
#[uniffi::remote(Record)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub role: String,
    pub role_id: Option<String>,
    pub scope: String,
    pub branch_id: Option<String>,
}

pub type PersonRow = s::PersonRow;
#[uniffi::remote(Record)]
pub struct PersonRow {
    pub person: Person,
    pub role_name: String,
    pub left: bool,
    pub me: bool,
}

pub type Limits = s::Limits;
#[uniffi::remote(Record)]
pub struct Limits {
    pub discount_bp: Option<i64>,
    pub refund_paise: Option<i64>,
    pub payment_paise: Option<i64>,
}

pub type CustomRole = s::CustomRole;
#[uniffi::remote(Record)]
pub struct CustomRole {
    pub id: String,
    pub name: String,
    pub rights: Vec<String>,
    pub limits: Limits,
}

pub type DeviceRow = s::DeviceRow;
#[uniffi::remote(Record)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub series: String,
    pub person: String,
    pub branch: String,
    pub removed: bool,
    pub this: bool,
}

pub type AskedNeed = s::AskedNeed;
#[uniffi::remote(Record)]
pub struct AskedNeed {
    pub right: String,
    pub what: String,
    pub amount: i64,
}

pub type ApprovalRow = s::ApprovalRow;
#[uniffi::remote(Record)]
pub struct ApprovalRow {
    pub id: String,
    pub title: String,
    pub reason: String,
    pub needs: Vec<AskedNeed>,
    pub asked_by: String,
    pub created_ms: i64,
    pub answer: String,
    pub answered_by: String,
    pub note: String,
    pub used: bool,
    pub mine: bool,
}

pub type QuestionRow = s::QuestionRow;
#[uniffi::remote(Record)]
pub struct QuestionRow {
    pub id: String,
    pub kind: String,
    pub entity: String,
    pub entity_id: String,
    pub title: String,
    pub field: String,
    pub kept: String,
    pub other: String,
    pub person: String,
    pub created_ms: i64,
}

pub type AttendanceRow = s::AttendanceRow;
#[uniffi::remote(Record)]
pub struct AttendanceRow {
    pub user_id: String,
    pub name: String,
    pub state: String,
    pub note: String,
    pub marked_by: String,
}

pub type AttendanceTotal = s::AttendanceTotal;
#[uniffi::remote(Record)]
pub struct AttendanceTotal {
    pub user_id: String,
    pub name: String,
    pub present: i64,
    pub half: i64,
    pub leave: i64,
    pub absent: i64,
}

pub type Task = s::Task;
#[uniffi::remote(Record)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub details: String,
    pub for_user: Option<String>,
    pub due_on: Option<Date>,
}

pub type TaskRow = s::TaskRow;
#[uniffi::remote(Record)]
pub struct TaskRow {
    pub task: Task,
    pub for_name: String,
    pub made_by: String,
    pub done_ms: Option<i64>,
    pub done_by: String,
    pub late: bool,
}

pub type TargetRow = s::TargetRow;
#[uniffi::remote(Record)]
pub struct TargetRow {
    pub user_id: Option<String>,
    pub name: String,
    pub target_paise: Paise,
    pub billed_paise: Paise,
}

pub type ActivityRow = s::ActivityRow;
#[uniffi::remote(Record)]
pub struct ActivityRow {
    pub id: String,
    pub at_ms: i64,
    pub person: String,
    pub device: String,
    pub event: String,
    pub title: String,
    pub reason: String,
}

/// The person who uses this device.
#[derive(uniffi::Record)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub role: String,
    /// Codes of rights. Without a server: all of them.
    pub rights: Vec<String>,
    /// All records are on this device, so it can check the books.
    pub sees_everything: bool,
}

/// What a scanned or typed join code says.
#[derive(uniffi::Record)]
pub struct JoinCode {
    pub address: String,
    pub fingerprint: String,
    pub code: String,
}

#[derive(uniffi::Record)]
pub struct Invitation {
    /// The whole join code, to show as QR.
    pub text: String,
    pub expires_ms: i64,
}

#[derive(uniffi::Record)]
pub struct HeldChange {
    pub id: String,
    pub device: String,
    pub person: String,
    /// removed or not_allowed
    pub reason: String,
    pub kind: String,
    pub title: String,
    pub made_ms: i64,
}

#[derive(uniffi::Record)]
pub struct StoredBackup {
    pub id: String,
    pub device: String,
    pub made_ms: i64,
    pub size: i64,
}

#[derive(uniffi::Record)]
pub struct ServerSpace {
    pub pictures: i64,
    pub backups: i64,
}

#[derive(uniffi::Record)]
pub struct RoleRights {
    pub rights: Vec<String>,
    pub limits: Limits,
}

impl Core {
    /// The line to the server stays open between calls, so not every one shakes hands again.
    fn client(&self, address: &str, fingerprint: &str) -> Result<Arc<Client>> {
        let mut line = self.line.lock().unwrap_or_else(|e| e.into_inner());
        let name = format!("{address}|{fingerprint}");
        if let Some((known, client)) = &*line
            && *known == name
        {
            return Ok(client.clone());
        }
        let client = Arc::new(Client::new(address, fingerprint)?);
        *line = Some((name, client.clone()));
        Ok(client)
    }

    fn signed<T>(&self, run: impl FnOnce(&Signed) -> bos_client::Result<T>) -> Result<T> {
        let c = self.lock().connection()?;
        if c.server.is_empty() || c.refresh_token.is_empty() {
            return Err(crate::files::failed("not_linked", ""));
        }
        let client = self.client(&c.server, &c.pin)?;
        Ok(run(&Signed::new(&self.store, &client))?)
    }
}

fn code(c: &JoinCode) -> Result<Code> {
    Ok(Code {
        address: bos_client::clean_address(&c.address)?,
        fingerprint: c.fingerprint.clone(),
        code: c.code.trim().into(),
    })
}

fn login(name: String, password: String) -> bos_client::Person {
    bos_client::Person {
        login: name,
        password,
    }
}

#[uniffi::export]
pub fn read_join_code(text: String) -> JoinCode {
    let c = Code::read(&text);
    JoinCode {
        address: c.address,
        fingerprint: c.fingerprint,
        code: c.code,
    }
}

/// Codes of the roles that come with the app.
#[uniffi::export]
pub fn role_codes() -> Vec<String> {
    s::Store::role_codes()
}

#[uniffi::export]
pub fn right_codes() -> Vec<String> {
    s::Right::ALL.iter().map(|r| r.code()).collect()
}

#[uniffi::export]
pub fn role_rights(role: String) -> Result<RoleRights> {
    let (rights, limits) = s::Store::role_access(&role)?;
    Ok(RoleRights { rights, limits })
}

#[uniffi::export]
impl Core {
    // ---------------------------------------------------------------- server and sync

    pub fn sync_info(&self) -> Result<SyncInfo> {
        Ok(self.lock().sync_info()?)
    }

    pub fn me(&self) -> Result<Option<Me>> {
        let store = self.lock();
        if store.business()?.is_none() {
            return Ok(None);
        }
        let rights = store.access()?.rights.iter().map(|r| r.code()).collect();
        let sees_everything = store.sees_everything()?;
        let me = store.people()?.into_iter().find(|p| p.me);
        Ok(me.map(|p| Me {
            id: p.person.id,
            name: p.person.name,
            role: p.person.role,
            rights,
            sees_everything,
        }))
    }

    /// Puts this business on a server.
    pub fn register(&self, join: JoinCode, name: String, password: String) -> Result<()> {
        let c = code(&join)?;
        let client = self.client(&c.address, &c.fingerprint)?;
        Ok(bos_client::register(
            &self.store,
            &client,
            &c,
            &login(name, password),
        )?)
    }

    /// Joins a business that is on a server. The phone has no business yet.
    pub fn join(
        &self,
        join: JoinCode,
        name: String,
        password: String,
        device_name: String,
    ) -> Result<()> {
        let c = code(&join)?;
        let client = self.client(&c.address, &c.fingerprint)?;
        Ok(bos_client::join(
            &self.store,
            &client,
            &c,
            &login(name, password),
            &device_name,
        )?)
    }

    /// The sign-in of this phone ran out. Nothing on the phone is lost by that.
    pub fn sign_in_again(&self, name: String, password: String) -> Result<()> {
        let c = self.lock().connection()?;
        let client = self.client(&c.server, &c.pin)?;
        let who = login(name, password);
        Ok(bos_client::sign_in_again(&self.store, &client, &who)?)
    }

    /// Sends and gets everything. True: something on this phone changed. Only one call at a time
    /// does the work; the others come back at once.
    pub fn sync(&self) -> Result<bool> {
        let Ok(_one) = self.syncing.try_lock() else {
            return Ok(false);
        };
        let c = self.lock().connection()?;
        if c.server.is_empty() || c.refresh_token.is_empty() {
            return Ok(false);
        }
        let look = || -> Result<_> {
            let store = self.lock();
            let i = store.sync_info()?;
            let cursor = store.connection()?.cursor;
            Ok((cursor, i.state, i.waiting, i.refused, i.questions))
        };
        let before = look()?;
        let done = self
            .client(&c.server, &c.pin)
            .and_then(|client| Ok(bos_client::sync(&self.store, &client)?));
        if let Err(CoreError::Failed { code, .. }) = &done {
            self.lock().sync_problem(code)?;
        }
        done?;
        Ok(before != look()?)
    }

    /// Address and certificate of the server as QR text, for a new phone of the same person.
    pub fn server_code(&self) -> Result<String> {
        let c = self.lock().connection()?;
        Ok(Code {
            address: c.server,
            fingerprint: c.pin,
            code: String::new(),
        }
        .write())
    }

    pub fn change_password(&self, old: String, new: String) -> Result<()> {
        self.signed(|s| s.change_password(&old, &new))
    }

    pub fn refused_changes(&self) -> Result<Vec<RefusedRow>> {
        Ok(self.lock().refused()?)
    }
    /// Undoes a change that the server refused, with everything that was built on it.
    pub fn take_back(&self, event_id: String) -> Result<()> {
        Ok(self.lock().take_back(&event_id)?)
    }
    pub fn send_again(&self, event_id: String) -> Result<()> {
        Ok(self.lock().send_again(&event_id)?)
    }

    pub fn questions(&self) -> Result<Vec<QuestionRow>> {
        Ok(self.lock().questions()?)
    }
    pub fn answer_question(&self, id: String, take_other: bool) -> Result<()> {
        Ok(self.lock().answer_question(&id, take_other)?)
    }

    /// Changes that wait on the server for the owner.
    pub fn held_changes(&self) -> Result<Vec<HeldChange>> {
        let rows = self.signed(|s| s.held())?;
        let store = self.lock();
        let people = store.people()?.into_iter();
        let people: HashMap<_, _> = people.map(|p| (p.person.id, p.person.name)).collect();
        let devices = store.devices()?.into_iter();
        let devices: HashMap<_, _> = devices.map(|d| (d.id, d.name)).collect();
        let name = |m: &HashMap<String, String>, id: &str| m.get(id).cloned().unwrap_or_default();
        Ok(rows
            .into_iter()
            .map(|r| HeldChange {
                device: name(&devices, &r.device),
                person: name(&people, &r.user),
                id: r.id,
                reason: r.reason,
                kind: r.kind,
                title: r.title,
                made_ms: r.made_ms,
            })
            .collect())
    }
    pub fn decide_held(&self, id: String, accept: bool) -> Result<()> {
        self.signed(|s| s.decide(&id, accept))
    }

    // ---------------------------------------------------------------- backups on the server

    pub fn server_backup(&self) -> Result<ServerBackup> {
        Ok(self.lock().server_backup()?)
    }
    pub fn set_server_backup(&self, on: bool) -> Result<()> {
        Ok(self.lock().set_server_backup(on)?)
    }
    /// `work` is a place for the locked file while it is sent.
    pub fn send_server_backup(&self, work: String) -> Result<()> {
        self.signed(|s| s.send_backup(Path::new(&work)))
    }
    pub fn stored_backups(&self) -> Result<Vec<StoredBackup>> {
        let rows = self.signed(|s| s.backups())?;
        let devices = self.lock().devices()?;
        let name = |id: &str| devices.iter().find(|d| d.id == id).map(|d| d.name.clone());
        Ok(rows
            .into_iter()
            .map(|r| StoredBackup {
                device: name(&r.device).unwrap_or_default(),
                id: r.id,
                made_ms: r.made_ms,
                size: r.size,
            })
            .collect())
    }
    /// Loads a backup from the server into a file, for `prepare_restore`.
    pub fn get_stored_backup(&self, id: String, path: String) -> Result<()> {
        self.signed(|s| s.get_backup(&id, Path::new(&path)))
    }
    pub fn server_space(&self) -> Result<ServerSpace> {
        let s = self.signed(|s| s.space())?;
        Ok(ServerSpace {
            pictures: s.pictures,
            backups: s.backups,
        })
    }
    /// Puts the data of this phone aside, to join a business on a server. `undo_restore` goes back.
    pub fn start_empty(&self) -> Result<()> {
        Ok(self.lock().start_empty(Box::new(SystemEnv))?)
    }

    // ---------------------------------------------------------------- people and devices

    pub fn people(&self) -> Result<Vec<PersonRow>> {
        Ok(self.lock().people()?)
    }
    pub fn save_person(&self, person: Person) -> Result<()> {
        Ok(self.lock().save_person(&person)?)
    }
    pub fn set_person_left(&self, id: String, left: bool) -> Result<()> {
        Ok(self.lock().set_person_left(&id, left)?)
    }
    /// A join code for one person. The person must be known to the server already.
    pub fn invite(&self, person_id: String) -> Result<Invitation> {
        let invite = self.signed(|s| s.invite(&person_id))?;
        let c = self.lock().connection()?;
        Ok(Invitation {
            text: Code {
                address: c.server,
                fingerprint: c.pin,
                code: invite.code,
            }
            .write(),
            expires_ms: invite.expires_ms,
        })
    }
    pub fn custom_roles(&self) -> Result<Vec<CustomRole>> {
        Ok(self.lock().custom_roles()?)
    }
    pub fn save_custom_role(&self, role: CustomRole) -> Result<()> {
        Ok(self.lock().save_custom_role(&role)?)
    }
    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        Ok(self.lock().devices()?)
    }
    pub fn remove_device(&self, id: String) -> Result<()> {
        Ok(self.lock().remove_device(&id)?)
    }
    pub fn rename_device(&self, id: String, name: String) -> Result<()> {
        Ok(self.lock().rename_device(&id, &name)?)
    }

    // ---------------------------------------------------------------- approvals

    /// `entity` and `needs` come with the error `NotAllowed`.
    pub fn ask_approval(
        &self,
        entity: String,
        needs: Vec<AskedNeed>,
        title: String,
        reason: String,
    ) -> Result<()> {
        self.lock()
            .ask_approval(&entity, &needs, &title, &reason)
            .map(|_| ())
            .map_err(Into::into)
    }
    pub fn approvals(&self, open_only: bool) -> Result<Vec<ApprovalRow>> {
        Ok(self.lock().approvals(open_only)?)
    }
    pub fn answer_approval(&self, id: String, approve: bool, note: String) -> Result<()> {
        Ok(self.lock().answer_approval(&id, approve, &note)?)
    }

    // ---------------------------------------------------------------- daily work

    pub fn attendance(&self, day: Date) -> Result<Vec<AttendanceRow>> {
        Ok(self.lock().attendance(day)?)
    }
    pub fn attendance_month(&self, month: String) -> Result<Vec<AttendanceTotal>> {
        Ok(self.lock().attendance_month(&month)?)
    }
    pub fn mark_attendance(
        &self,
        person_id: String,
        day: Date,
        state: String,
        note: String,
    ) -> Result<()> {
        Ok(self
            .lock()
            .mark_attendance(&person_id, day, &state, &note)?)
    }
    pub fn tasks(&self, mine: bool, done: bool) -> Result<Vec<TaskRow>> {
        Ok(self.lock().tasks(mine, done)?)
    }
    pub fn save_task(&self, task: Task) -> Result<()> {
        Ok(self.lock().save_task(&task)?)
    }
    pub fn finish_task(&self, id: String, done: bool) -> Result<()> {
        Ok(self.lock().finish_task(&id, done)?)
    }
    pub fn archive_task(&self, id: String) -> Result<()> {
        Ok(self.lock().archive_task(&id)?)
    }
    pub fn targets(&self, month: String) -> Result<Vec<TargetRow>> {
        Ok(self.lock().targets(&month)?)
    }
    pub fn set_target(
        &self,
        person_id: Option<String>,
        month: String,
        amount: Paise,
    ) -> Result<()> {
        Ok(self
            .lock()
            .set_target(person_id.as_deref(), &month, amount)?)
    }
    pub fn activity(
        &self,
        person_id: Option<String>,
        before: Option<String>,
        limit: u32,
    ) -> Result<Vec<ActivityRow>> {
        Ok(self
            .lock()
            .activity(person_id.as_deref(), before.as_deref(), limit)?)
    }
}

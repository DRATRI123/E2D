//! The messages between device and server, as JSON.
use crate::{Event, Row};
use serde::{Deserialize, Serialize};

/// Bytes of events that one message may hold.
pub const MAX_PUSH: usize = 2 << 20;
/// Bytes of one message at most. One big import may be longer than [`MAX_PUSH`].
pub const MAX_BODY: usize = 24 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    /// The server had this event before.
    Already,
    Refused,
    /// Kept on the server until the owner decides, for example after the device was removed.
    Held,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ack {
    pub id: String,
    pub outcome: Outcome,
    #[serde(default)]
    pub seq: i64,
    /// Stable code, such as `already_done`, `not_allowed` or `depends_on`.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Push {
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pushed {
    pub acks: Vec<Ack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Remote {
    pub seq: i64,
    pub event: Event,
}

/// Changes after a server number, as far as the person may see them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pulled {
    pub events: Vec<Remote>,
    /// Ask again from here.
    pub next: i64,
    /// The newest number of the server.
    pub head: i64,
}

/// What every answer about the state of the device says.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hello {
    /// Changes when the server was restored from a backup.
    pub epoch: String,
    pub head: i64,
    /// Changes when the person may see more or less than before.
    pub view: String,
    pub now_ms: i64,
    /// Newest app version the server knows, to ask for an update.
    #[serde(default)]
    pub schema: i64,
}

/// Rows of one table, for the first copy of a business.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub table: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Session {
    pub org: String,
    pub user: String,
    pub device: String,
    pub access_token: String,
    pub refresh_token: String,
    /// The business still has to be sent by this device.
    #[serde(default)]
    pub empty: bool,
}

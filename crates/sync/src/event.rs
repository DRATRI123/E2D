use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Row = Map<String, Value>;

/// Version of the event content. A server takes this and every older version.
pub const SCHEMA: i64 = 1;

/// One changed row. New rows have only `new`, deleted rows only `old`; a changed row has the
/// changed columns in both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Op {
    #[serde(rename = "t")]
    pub table: String,
    #[serde(rename = "k")]
    pub key: Row,
    #[serde(rename = "o", default, skip_serializing_if = "Option::is_none")]
    pub old: Option<Row>,
    #[serde(rename = "n", default, skip_serializing_if = "Option::is_none")]
    pub new: Option<Row>,
}

impl Op {
    pub fn is_insert(&self) -> bool {
        self.old.is_none()
    }

    pub fn is_delete(&self) -> bool {
        self.new.is_none()
    }

    pub fn is_update(&self) -> bool {
        self.old.is_some() && self.new.is_some()
    }

    /// A column after the change, else its key value.
    pub fn text(&self, column: &str) -> Option<&str> {
        self.new
            .as_ref()
            .and_then(|n| n.get(column))
            .or_else(|| self.key.get(column))
            .and_then(Value::as_str)
    }

    pub fn number(&self, column: &str) -> Option<i64> {
        self.new.as_ref()?.get(column)?.as_i64()
    }

    /// Whether this change sets the column. A column that stays the same is not in a change.
    pub fn sets(&self, column: &str) -> bool {
        self.new.as_ref().is_some_and(|n| n.contains_key(column))
    }

    pub fn id(&self) -> String {
        key_text(&self.key)
    }
}

/// The key of a row as one text, the same on phone and server.
pub fn key_text(key: &Row) -> String {
    let mut out = String::new();
    for (i, v) in key.values().enumerate() {
        if i > 0 {
            out.push('|');
        }
        match v {
            Value::String(s) => out.push_str(s),
            other => out.push_str(&other.to_string()),
        }
    }
    out
}

/// Everything that one business action changed. It is applied completely or not at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Made once on the device. The server applies an id only once.
    pub id: String,
    pub schema: i64,
    pub device: String,
    pub user: String,
    /// The last server number this device had seen when the change was made.
    pub base: i64,
    pub made_ms: i64,
    /// Name of the action, as in the change log.
    pub kind: String,
    pub entity_id: String,
    #[serde(default)]
    pub reason: String,
    /// The device did not know what the goods cost. The server works it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blind: bool,
    pub ops: Vec<Op>,
}

/// The best short name for a change: a bill number, a receipt number or a name.
pub fn title_of(ops: &[Op]) -> String {
    let first = |table: &str, column: &str| {
        ops.iter()
            .filter(|o| o.table == table)
            .find_map(|o| o.text(column))
            .map(String::from)
    };
    first("documents", "number")
        .or_else(|| first("payments", "number"))
        .or_else(|| first("parties", "name"))
        .or_else(|| first("products", "name"))
        .or_else(|| first("audit_logs", "entity_id").filter(|t| t.len() < 30))
        .unwrap_or_default()
}

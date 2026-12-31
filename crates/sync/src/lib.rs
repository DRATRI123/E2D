//! What travels between devices and server, how changes are merged, and who may do what.
//! No database and no network here: phone and server use the same rules.
pub mod access;
mod event;
mod merge;
pub mod tables;
pub mod wire;

pub use event::{Event, Op, Row, SCHEMA, key_text};
pub use merge::{Conflict, Merged, merge};

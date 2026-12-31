//! What travels between devices and server, how changes are merged, and who may do what.
//! No database and no network here: phone and server use the same rules.
pub mod access;
mod event;
mod merge;
pub mod tables;
pub mod wire;

use sha2::{Digest, Sha256};

pub use event::{Event, Op, Row, SCHEMA, key_text, title_of};
pub use merge::{Conflict, Merged, merge};

/// An id that is the same on every device for the same thing, such as a batch number of a product.
/// Two devices without internet that enter it both then mean one record.
pub fn fixed_id(parts: &[&str]) -> String {
    let mut b = [0u8; 16];
    b.copy_from_slice(&Sha256::digest(parts.join("\u{1f}"))[..16]);
    b[6] = (b[6] & 0x0F) | 0x80; // version 8: made from own data
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    let part = [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]];
    part.join("-")
}

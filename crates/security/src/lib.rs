//! App-lock PIN and passwords: Argon2id hash and waiting time after wrong tries. Keys of backup files.
pub mod backup;

use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use argon2::{Algorithm, Argon2, Params, Version};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PinError {
    #[error("PIN must be 4 to 8 digits")]
    BadPin,
    #[error("PIN could not be stored")]
    Hash,
}

fn argon() -> Argon2<'static> {
    // OWASP minimum for Argon2id: 19 MiB, 2 passes. Light enough for a 3 GB phone.
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(19_456, 2, 1, None).unwrap(),
    )
}

pub fn hash_pin(pin: &str, salt: &[u8; 16]) -> Result<String, PinError> {
    if !(4..=8).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(PinError::BadPin);
    }
    let hash = argon()
        .hash_password_with_salt(pin.as_bytes(), salt)
        .map_err(|_| PinError::Hash)?;
    Ok(hash.to_string())
}

pub fn verify_pin(pin: &str, stored: &str) -> bool {
    PasswordHash::new(stored).is_ok_and(|h| argon().verify_password(pin.as_bytes(), &h).is_ok())
}

/// Password of a person on the server.
pub fn hash_password(password: &str, salt: [u8; 16]) -> Result<String, PinError> {
    let hash = argon().hash_password_with_salt(password.as_bytes(), &salt);
    Ok(hash.map_err(|_| PinError::Hash)?.to_string())
}

pub fn password_fits(password: &str, stored: &str) -> bool {
    verify_pin(password, stored)
}

/// Seconds to wait after this many wrong tries in a row: 5 free tries, then 30 s doubling to 1 h.
pub fn wait_seconds(failed: i64) -> i64 {
    match failed {
        ..5 => 0,
        5..12 => 30 << (failed - 5),
        _ => 3600,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin() {
        let h = hash_pin("4821", &[7; 16]).unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(verify_pin("4821", &h));
        assert!(!verify_pin("4822", &h));
        assert!(!verify_pin("4821", "broken"));
        let p = hash_password("a long password", [1; 16]).unwrap();
        assert!(password_fits("a long password", &p) && !password_fits("a long passwore", &p));
        assert_eq!(hash_pin("12", &[7; 16]), Err(PinError::BadPin));
        assert_eq!(hash_pin("12a4", &[7; 16]), Err(PinError::BadPin));
        assert_eq!(
            [0, 4, 5, 6, 11, 50].map(wait_seconds),
            [0, 0, 30, 60, 1920, 3600]
        );
    }
}

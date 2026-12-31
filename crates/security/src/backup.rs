//! Header of a backup file. The data key is random; the header holds it twice, locked once with
//! the owner's password and once with the recovery key, so daily backups need no password.
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

/// The first bytes of every backup file.
pub const MAGIC: &[u8; 11] = b"BOSBACKUP1\n";
/// Argon2id with 64 MiB and 3 passes: a copied file can be attacked for years, so this is
/// stronger than for the PIN.
const MEMORY_KIB: u32 = 65_536;
const PASSES: u32 = 3;
const MIN_PASSWORD: usize = 8;
/// Letters and digits without I, O, 0 and 1, which look alike on paper.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

const SALT: usize = MAGIC.len() + 8;
const BY_PASSWORD: usize = SALT + 16;
const BY_RECOVERY: usize = BY_PASSWORD + WRAPPED;
const WRAPPED: usize = 24 + 32 + 16;
/// Part that stays the same until the password changes.
pub const LOCKS_LEN: usize = BY_RECOVERY + WRAPPED;
/// Locks, time, length and SHA-256 of the body.
pub const HEADER_LEN: usize = LOCKS_LEN + 8 + 8 + 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BackupError {
    #[error("the password needs at least 8 characters")]
    WeakPassword,
    #[error("wrong password or recovery key")]
    WrongSecret,
    #[error("not a backup file")]
    NotABackup,
}

pub struct NewKey {
    pub data_key: [u8; 32],
    pub locks: Vec<u8>,
    /// Shown once and never stored.
    pub recovery_key: String,
}

pub struct Header {
    pub locks: Vec<u8>,
    pub made_ms: i64,
    pub body_len: u64,
    pub body_sha256: [u8; 32],
}

fn password_key(
    password: &str,
    salt: &[u8],
    memory: u32,
    passes: u32,
) -> Result<[u8; 32], BackupError> {
    // The numbers come from a file, so a damaged one must not use up the phone's memory.
    if !(8_192..=262_144).contains(&memory) || !(1..=10).contains(&passes) {
        return Err(BackupError::NotABackup);
    }
    let params = Params::new(memory, passes, 1, Some(32)).map_err(|_| BackupError::NotABackup)?;
    let mut key = [0; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|_| BackupError::NotABackup)?;
    Ok(key)
}

/// The recovery key has 160 random bits, so a plain hash is enough.
fn recovery_key(letters: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"BusinessOS recovery key 1");
    h.update(letters.as_bytes());
    h.finalize().into()
}

/// Letters of a typed recovery key, or None when it cannot be one.
fn letters(typed: &str) -> Option<String> {
    let s: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (s.len() == 32 && s.bytes().all(|b| ALPHABET.contains(&b))).then_some(s)
}

fn cipher(key: &[u8; 32]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(key.into())
}

/// `random` gives fresh random bytes on every call.
pub fn new_key(
    password: &str,
    mut random: impl FnMut() -> [u8; 16],
) -> Result<NewKey, BackupError> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(BackupError::WeakPassword);
    }
    let mut bytes = |n: usize| -> Vec<u8> {
        let mut out = vec![];
        while out.len() < n {
            out.extend(random());
        }
        out.truncate(n);
        out
    };
    let data_key: [u8; 32] = bytes(32).try_into().unwrap();
    // 256 is a multiple of 32, so every letter is equally likely.
    let code: String = bytes(32)
        .iter()
        .map(|b| ALPHABET[*b as usize % 32] as char)
        .collect();
    let mut locks = MAGIC.to_vec();
    locks.extend(MEMORY_KIB.to_le_bytes());
    locks.extend(PASSES.to_le_bytes());
    locks.extend(bytes(16));
    let fixed = locks.clone();
    for key in [
        password_key(password, &fixed[SALT..], MEMORY_KIB, PASSES)?,
        recovery_key(&code),
    ] {
        let nonce: [u8; 24] = bytes(24).try_into().unwrap();
        let locked = cipher(&key)
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &data_key,
                    aad: &fixed,
                },
            )
            .expect("32 bytes can always be encrypted");
        locks.extend(nonce);
        locks.extend(locked);
    }
    let groups: Vec<&str> = (0..8).map(|i| &code[i * 4..i * 4 + 4]).collect();
    Ok(NewKey {
        data_key,
        locks,
        recovery_key: groups.join("-"),
    })
}

/// `secret` is the password or the recovery key.
pub fn unlock(locks: &[u8], secret: &str) -> Result<[u8; 32], BackupError> {
    if locks.len() != LOCKS_LEN || !locks.starts_with(MAGIC) {
        return Err(BackupError::NotABackup);
    }
    let fixed = &locks[..BY_PASSWORD];
    let open = |key: [u8; 32], at: usize| -> Option<[u8; 32]> {
        let nonce: [u8; 24] = locks[at..at + 24].try_into().unwrap();
        let msg = &locks[at + 24..at + WRAPPED];
        cipher(&key)
            .decrypt(&XNonce::from(nonce), Payload { msg, aad: fixed })
            .ok()?
            .try_into()
            .ok()
    };
    if let Some(key) = letters(secret).and_then(|l| open(recovery_key(&l), BY_RECOVERY)) {
        return Ok(key);
    }
    let number = |at: usize| u32::from_le_bytes(locks[at..at + 4].try_into().unwrap());
    let (memory, passes) = (number(MAGIC.len()), number(MAGIC.len() + 4));
    open(
        password_key(secret, &fixed[SALT..], memory, passes)?,
        BY_PASSWORD,
    )
    .ok_or(BackupError::WrongSecret)
}

impl Header {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.locks.clone();
        out.extend(self.made_ms.to_le_bytes());
        out.extend(self.body_len.to_le_bytes());
        out.extend(self.body_sha256);
        out
    }

    pub fn parse(b: &[u8]) -> Result<Self, BackupError> {
        if b.len() != HEADER_LEN || !b.starts_with(MAGIC) {
            return Err(BackupError::NotABackup);
        }
        let at = LOCKS_LEN;
        Ok(Self {
            locks: b[..at].to_vec(),
            made_ms: i64::from_le_bytes(b[at..at + 8].try_into().unwrap()),
            body_len: u64::from_le_bytes(b[at + 8..at + 16].try_into().unwrap()),
            body_sha256: b[at + 16..].try_into().unwrap(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_and_recovery_key_open_the_same_key() {
        let mut n = 0u8;
        let mut random = || {
            n += 1;
            Sha256::digest([n])[..16].try_into().unwrap()
        };
        assert_eq!(
            new_key("short", &mut random).err(),
            Some(BackupError::WeakPassword)
        );
        let k = new_key("आयुर्वेद 2026", &mut random).unwrap();
        assert_eq!(k.recovery_key.len(), 39);
        assert_eq!(unlock(&k.locks, "आयुर्वेद 2026"), Ok(k.data_key));
        assert_eq!(unlock(&k.locks, &k.recovery_key), Ok(k.data_key));
        let typed = k.recovery_key.to_lowercase().replace('-', " ");
        assert_eq!(unlock(&k.locks, &typed), Ok(k.data_key));
        assert_eq!(
            unlock(&k.locks, "wrong password"),
            Err(BackupError::WrongSecret)
        );

        let mut other = k.locks.clone();
        other[SALT] ^= 1;
        assert_eq!(
            unlock(&other, &k.recovery_key),
            Err(BackupError::WrongSecret)
        );
        // Absurd memory in a damaged file is refused before it is used.
        other[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            unlock(&other, "wrong password"),
            Err(BackupError::NotABackup)
        );
        assert_eq!(unlock(b"PK", "x"), Err(BackupError::NotABackup));

        let h = Header {
            locks: k.locks,
            made_ms: 5,
            body_len: 9,
            body_sha256: [3; 32],
        };
        let back = Header::parse(&h.to_bytes()).unwrap();
        assert_eq!(
            (back.made_ms, back.body_len, back.body_sha256),
            (5, 9, [3; 32])
        );
        assert_eq!(h.to_bytes().len(), HEADER_LEN);
    }
}

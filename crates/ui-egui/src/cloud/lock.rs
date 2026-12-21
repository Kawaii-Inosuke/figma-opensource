//! The team code locked with the team password, so it can ride in a public download.
//!
//! `LUMEN2-` + base64url(salt 16 | nonce 12 | AES-256-GCM(team code)), the key from
//! PBKDF2-HMAC-SHA256 over the password with [`ROUNDS`] rounds. Without the password the line is
//! useless; with a long password (the lock refuses short ones) guessing is out of reach.

use std::num::NonZeroU32;

use base64::Engine as _;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::{digest, pbkdf2};

pub const LOCK_PREFIX: &str = "LUMEN2-";
/// The shortest team password the lock accepts.
pub const MIN_PASSWORD: usize = 16;
const ROUNDS: u32 = 600_000;
const SALT_LEN: usize = 16;

fn key(password: &str, salt: &[u8]) -> Result<LessSafeKey, String> {
    let mut k = [0u8; 32];
    let rounds = NonZeroU32::new(ROUNDS).ok_or("bad rounds")?;
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, salt, password.as_bytes(), &mut k);
    let unbound = UnboundKey::new(&AES_256_GCM, &k).map_err(|_| "the lock couldn't be made".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

/// Whether `text` is a locked team code.
pub fn is_locked(text: &str) -> bool {
    text.trim().trim_start_matches('\u{feff}').starts_with(LOCK_PREFIX)
}

/// Lock a team code (`LUMEN1-…`) with a password.
pub fn lock(code: &str, password: &str) -> Result<String, String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("the password needs at least {MIN_PASSWORD} characters"));
    }
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill(&mut salt).map_err(|_| "no randomness")?;
    rng.fill(&mut nonce).map_err(|_| "no randomness")?;
    let mut data = code.trim().as_bytes().to_vec();
    key(password, &salt)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(LOCK_PREFIX.as_bytes()), &mut data)
        .map_err(|_| "the lock couldn't be made".to_string())?;
    let mut out = salt.to_vec();
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&data);
    Ok(format!("{LOCK_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(out)))
}

/// Why unlocking failed.
#[derive(Debug, PartialEq)]
pub enum Unlock {
    /// The password isn't the one the code was locked with.
    WrongPassword,
    /// The locked line itself is damaged.
    Damaged,
}

/// The team code inside a locked line.
pub fn unlock(locked: &str, password: &str) -> Result<String, Unlock> {
    let text: String = locked.chars().filter(|c| !c.is_whitespace() && *c != '\u{feff}').collect();
    let body = text.strip_prefix(LOCK_PREFIX).ok_or(Unlock::Damaged)?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body).map_err(|_| Unlock::Damaged)?;
    if raw.len() < SALT_LEN + NONCE_LEN + 16 {
        return Err(Unlock::Damaged);
    }
    let (salt, rest) = raw.split_at(SALT_LEN);
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Unlock::Damaged)?;
    let mut data = sealed.to_vec();
    let k = key(password, salt).map_err(|_| Unlock::Damaged)?;
    let plain = k.open_in_place(nonce, Aad::from(LOCK_PREFIX.as_bytes()), &mut data).map_err(|_| Unlock::WrongPassword)?;
    String::from_utf8(plain.to_vec()).map_err(|_| Unlock::Damaged)
}

/// A short fingerprint of a locked line: a new line (new token, new password) asks again.
pub fn fingerprint(locked: &str) -> String {
    let text: String = locked.chars().filter(|c| !c.is_whitespace() && *c != '\u{feff}').collect();
    let d = digest::digest(&digest::SHA256, text.as_bytes());
    d.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_and_unlocks() {
        let code = "LUMEN1-abc";
        let pw = "mango-river-window-58";
        let l = lock(code, pw).unwrap();
        assert!(is_locked(&l));
        assert_eq!(unlock(&l, pw).unwrap(), code);
        assert_eq!(unlock(&l, "mango-river-window-59"), Err(Unlock::WrongPassword));
        assert_eq!(unlock("LUMEN2-xx", pw), Err(Unlock::Damaged));
        assert!(lock(code, "short").is_err());
        assert_eq!(fingerprint(&l), fingerprint(&format!(" {l}\n")));
    }
}

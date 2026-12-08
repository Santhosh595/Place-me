//! Encrypted-at-rest storage for provider API keys.
//!
//! Provider keys are the only credentials stored in SQLite. The database
//! file is mode 0600, but a copied backup still exposed plaintext keys.
//! This module seals each key with ChaCha20-Poly1305 under a random
//! 32-byte master key kept beside the database in `secret.key`
//! (mode 0600 on Unix). Stored values carry an `enc:v1:` prefix so
//! legacy plaintext rows are recognisable and migrated in place.
//!
//! Backups must now ship `secret.key` alongside the `.db` file — a
//! database restored without its key file cannot read its provider
//! keys (they decrypt to an error, never to a guess).

use std::path::Path;

use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::rand::{SecureRandom, SystemRandom};

use crate::error::{DbError, Result};

pub const ENC_PREFIX: &str = "enc:v1:";
const KEY_FILE_NAME: &str = "secret.key";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

/// Loads the master key for a data directory, creating it (32 random
/// bytes, mode 0600 on Unix) when missing. A present-but-wrong-length
/// file is an error: silently replacing it would orphan every sealed
/// key already in the database.
pub fn load_or_create_key(dir: &Path) -> Result<Vec<u8>> {
    let path = dir.join(KEY_FILE_NAME);
    if path.exists() {
        let bytes = std::fs::read(&path)
            .map_err(|e| DbError::Io(format!("could not read {}: {e}", path.display())))?;
        let bytes = bytes
            .iter()
            .copied()
            .filter(|b| !b.is_ascii_whitespace())
            .collect::<Vec<_>>();
        // Stored form is hex (see create branch); tolerate a trailing newline.
        let decoded = decode_hex(&bytes).ok_or_else(|| {
            DbError::Config(format!(
                "secret key file {} is unreadable; refusing to replace it",
                path.display()
            ))
        })?;
        if decoded.len() != KEY_LEN {
            return Err(DbError::Config(format!(
                "secret key file {} has the wrong length ({} bytes, expected {KEY_LEN}); \
                 refusing to replace it and orphan sealed provider keys",
                path.display(),
                decoded.len()
            )));
        }
        restrict_key_file(&path);
        return Ok(decoded);
    }

    std::fs::create_dir_all(dir)
        .map_err(|e| DbError::Io(format!("could not create {}: {e}", dir.display())))?;
    let mut key = vec![0u8; KEY_LEN];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| DbError::Config("system random source unavailable".into()))?;
    write_key_file(&path, &key)?;
    restrict_key_file(&path);
    Ok(key)
}

/// An ephemeral key for in-memory databases (tests): random per repo
/// instance, never written to disk. Sealed values die with the process,
/// which is exactly right for a `sqlite::memory:` database.
pub fn ephemeral_key() -> Result<Vec<u8>> {
    // One key per process: every `SqliteAgentRepo::new` in this process
    // must seal/open with the same key, or a provider created through one
    // repo instance becomes unreadable through the next. In-memory
    // databases die with the process, so a process-wide key is exact.
    static KEY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    Ok(KEY
        .get_or_init(|| {
            let mut key = vec![0u8; KEY_LEN];
            let _ = SystemRandom::new().fill(&mut key);
            key
        })
        .clone())
}

fn write_key_file(path: &Path, key: &[u8]) -> Result<()> {
    let tmp = path.with_extension("key.tmp");
    std::fs::write(&tmp, encode_hex(key))
        .map_err(|e| DbError::Io(format!("could not write {}: {e}", tmp.display())))?;
    restrict_key_file(&tmp);
    std::fs::rename(&tmp, path)
        .map_err(|e| DbError::Io(format!("could not store {}: {e}", path.display())))?;
    Ok(())
}

#[cfg(unix)]
fn restrict_key_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_key_file(_path: &Path) {}

/// Seals one provider key for storage. Output is `enc:v1:<base64>` over
/// `nonce || ciphertext||tag`, so the stored string is plain ASCII.
pub fn seal(key_bytes: &[u8], plaintext: &str) -> Result<String> {
    if key_bytes.len() != KEY_LEN {
        return Err(DbError::Config(format!(
            "secret key has the wrong length ({} bytes, expected {KEY_LEN})",
            key_bytes.len()
        )));
    }
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key_bytes).map_err(|_| {
        DbError::Config(format!(
            "secret key has the wrong length ({} bytes, expected {KEY_LEN})",
            key_bytes.len()
        ))
    })?);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| DbError::Config("system random source unavailable".into()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut ciphertext = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut ciphertext)
        .map_err(|_| DbError::Config("provider key encryption failed".into()))?;
    let mut sealed = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    sealed.extend_from_slice(&nonce_bytes);
    sealed.extend_from_slice(&ciphertext);
    Ok(format!(
        "{ENC_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(&sealed)
    ))
}

/// Opens one stored value. Legacy plaintext (no prefix) passes through
/// unchanged so pre-existing rows keep working until migrated; an
/// `enc:v1:` value that fails to decode or authenticate is a hard
/// error — never a silent empty key.
pub fn open(key_bytes: &[u8], stored: &str) -> Result<String> {
    let Some(payload) = stored.strip_prefix(ENC_PREFIX) else {
        return Ok(stored.to_string());
    };
    if key_bytes.len() != KEY_LEN {
        return Err(DbError::Config(format!(
            "secret key has the wrong length ({} bytes, expected {KEY_LEN})",
            key_bytes.len()
        )));
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| DbError::Config("stored provider key is corrupt (bad encoding)".into()))?;
    if raw.len() < NONCE_LEN {
        return Err(DbError::Config(
            "stored provider key is corrupt (short)".into(),
        ));
    }
    let (nonce_bytes, ciphertext) = raw.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce_bytes)
        .map_err(|_| DbError::Config("stored provider key is corrupt (nonce)".into()))?;
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key_bytes).map_err(|_| {
        DbError::Config(format!(
            "secret key has the wrong length ({} bytes, expected {KEY_LEN})",
            key_bytes.len()
        ))
    })?);
    let mut buf = ciphertext.to_vec();
    let plaintext = key
        .open_in_place(nonce, Aad::empty(), &mut buf)
        .map_err(|_| {
            DbError::Config("stored provider key could not be decrypted (wrong secret.key?)".into())
        })?;
    String::from_utf8(plaintext.to_vec())
        .map_err(|_| DbError::Config("stored provider key is not valid UTF-8".into()))
}

pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(ENC_PREFIX)
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_hex(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = char::from(bytes[i]).to_digit(16)? as u8;
        let lo = char::from(bytes[i + 1]).to_digit(16)? as u8;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "place-me-secretbox-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn seal_open_round_trips_and_hides_plaintext() {
        let dir = temp_dir("roundtrip");
        let key = load_or_create_key(&dir).expect("key");
        let sealed = seal(&key, "sk-secret-123").expect("seal");
        assert!(sealed.starts_with(ENC_PREFIX), "{sealed}");
        assert!(!sealed.contains("sk-secret-123"), "{sealed}");
        assert_eq!(open(&key, &sealed).expect("open"), "sk-secret-123");
        // Re-loading returns the same key (file persisted).
        assert_eq!(load_or_create_key(&dir).expect("reload"), key);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_plaintext_passes_through() {
        let key = ephemeral_key().expect("key");
        assert_eq!(open(&key, "sk-legacy").expect("open"), "sk-legacy");
        assert!(!is_sealed("sk-legacy"));
    }

    #[test]
    fn wrong_key_and_tampering_fail_loudly() {
        // Raw random keys, not the process-wide ephemeral one: the point
        // is that a *different* key cannot open the seal.
        let mut key = vec![0u8; KEY_LEN];
        let mut other = vec![0u8; KEY_LEN];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut key).expect("key");
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut other).expect("key");
        let sealed = seal(&key, "sk-secret").expect("seal");
        assert!(open(&other, &sealed).is_err(), "wrong key must fail");
        let mut tampered = sealed.clone();
        tampered.push('A');
        assert!(open(&key, &tampered).is_err(), "tampered value must fail");
    }

    #[test]
    fn wrong_length_key_file_is_refused_not_replaced() {
        let dir = temp_dir("badkey");
        std::fs::write(dir.join(KEY_FILE_NAME), "abcd").expect("write short key");
        let err = load_or_create_key(&dir).expect_err("short key must be refused");
        assert!(err.to_string().contains("wrong length"), "{err}");
        // The file is untouched: refusing to replace it is the point.
        assert_eq!(
            std::fs::read_to_string(dir.join(KEY_FILE_NAME)).expect("read"),
            "abcd"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

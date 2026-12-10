//! Cloud backup settings and the encrypted backup bundle envelope.
//!
//! A backup is one blob the app can carry to any machine: the SQLite
//! database and `secret.key`, packed into a small archive and encrypted
//! under a passphrase the user chooses and remembers. The Google Drive
//! upload stores only that blob, so a synced copy is worthless to anyone
//! who finds it without the passphrase — and useless to this app too,
//! which is the point of never treating Drive as trusted storage.
//!
//! Everything here is pure: no filesystem, no network, no database. The
//! encryption is ChaCha20-Poly1305 through `ring` — the same crate
//! `secret_box` seals provider keys with — with the key derived from the
//! passphrase by PBKDF2-HMAC-SHA256. The iteration count is stored in
//! every bundle, so raising the floor later never orphans old backups.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// How often automatic cloud backups run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum BackupCadence {
    /// No automatic backups. Manual "Back up now" still works.
    Manual,
    /// One backup per week, at most. The default: fresh enough that a
    /// dead laptop loses at most a week, rare enough that inspecting
    /// the Drive folder stays sane.
    #[default]
    Weekly,
    /// One backup per month, at most.
    Monthly,
}

impl BackupCadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "manual" => Some(Self::Manual),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            _ => None,
        }
    }

    /// Minimum age of the newest successful backup before the scheduler
    /// takes another one. `None` means never automatic.
    pub fn min_interval_secs(self) -> Option<i64> {
        match self {
            Self::Manual => None,
            Self::Weekly => Some(7 * 24 * 60 * 60),
            Self::Monthly => Some(30 * 24 * 60 * 60),
        }
    }

    /// Whether a backup this old counts as "due" under this cadence.
    /// `last_success` is `None` when no backup has ever succeeded, which
    /// is always due: connecting Drive and enabling Weekly should take
    /// a backup on the next scheduler tick, not a week later.
    pub fn is_due(self, now_secs: i64, last_success_secs: Option<i64>) -> bool {
        let Some(interval) = self.min_interval_secs() else {
            return false;
        };
        match last_success_secs {
            None => true,
            Some(last) => now_secs.saturating_sub(last) >= interval,
        }
    }
}

/// The stored cloud-backup settings, as one sealed JSON blob in
/// `user_preferences.backup_settings` — the same at-rest treatment as
/// notification channels, because the Google refresh token in here is a
/// credential with standing access to the user's Drive.
///
/// The client never reads this object back. `GET /settings/backup`
/// answers only derived state (connected? last backup when?).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSettings {
    /// Google OAuth client id/secret, pasted by the user after creating
    /// a "Desktop app" credential in Google Cloud Console. Empty means
    /// the sign-in button cannot be offered yet.
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    /// The OAuth refresh token. Present = connected to Google Drive.
    /// The access token is deliberately never stored: it lives about an
    /// hour, so it is kept in process memory only (see the API layer).
    pub google_refresh_token: Option<String>,
    /// Email address Google reports for the connected account, for
    /// display ("Backing up to you@example.com"). Not a secret.
    pub google_account_email: Option<String>,
    /// Drive folder id for `Place Me Backups`, created on first upload.
    pub drive_folder_id: Option<String>,
    /// Cadence for automatic backups.
    pub cadence: BackupCadence,
    /// When the last backup started (epoch seconds, UTC). The scheduler
    /// stamps this before uploading so two ticks cannot race a backup.
    pub last_backup_started_at: Option<i64>,
    /// When the last backup fully succeeded (epoch seconds, UTC).
    pub last_backup_at: Option<i64>,
    /// Name of the newest Drive backup file ("place-me-backup-….pmbak").
    pub last_backup_file: Option<String>,
    /// Why the last attempt failed, for display. Cleared on the next
    /// success. Contains no credential material by construction: every
    /// writer here passes a message built from status codes and plain
    /// explanations, never from a request URL or token.
    pub last_error: Option<String>,
}

impl BackupSettings {
    /// Whether the credential fields are present. Split from
    /// `is_connected` because the UI needs to say "paste your client
    /// id" differently from "not signed in yet".
    pub fn has_client_credentials(&self) -> bool {
        non_empty(&self.google_client_id) && non_empty(&self.google_client_secret)
    }

    /// Whether a Google account is connected (a refresh token exists,
    /// so an access token can always be minted without the user).
    pub fn is_connected(&self) -> bool {
        self.has_client_credentials() && non_empty(&self.google_refresh_token)
    }
}

fn non_empty(value: &Option<String>) -> bool {
    !value.as_deref().map(str::trim).unwrap_or("").is_empty()
}

/// The manifest packed at the front of every backup bundle. It makes a
/// bundle self-describing after download: which app version wrote it,
/// when, and what is inside — so a restore on another machine can say
/// "this backup is from 2026-12-01, app 0.1.3" before touching anything.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    /// Bundle format version. Bumped only on a breaking layout change.
    pub format: u32,
    /// App version that wrote the bundle (`CARGO_PKG_VERSION`).
    pub app_version: String,
    /// When the backup was made (RFC 3339, UTC).
    pub created_at: String,
    /// Entries inside the archive, relative to the data directory:
    /// `place-me.db` and `secret.key`.
    pub files: Vec<String>,
}

/// Format version of the bundle envelope below. 1 is the first shipped shape.
pub const BUNDLE_FORMAT: u32 = 1;

const BUNDLE_MAGIC: &[u8; 8] = b"PMBAK1\0\0";
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
/// PBKDF2 iterations for new bundles. Stored per bundle, so this can
/// rise over time without invalidating backups already in Drive.
/// 600k SHA-256 iterations is the current OWASP floor for PBKDF2 and
/// costs roughly half a second on a laptop — paid once per backup and
/// once per restore, never per request.
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 600_000;
/// Refuse absurd iteration counts in a bundle header: a hostile file
/// that sets 4 billion iterations would hang the restore (and the
/// request) for hours. 10 million is far above anything this app writes.
const MAX_PBKDF2_ITERATIONS: u32 = 10_000_000;
/// Refuse bundles larger than this before allocating for them. A real
/// backup is the database (tens of MB at most for this app) plus a
/// 64-byte key file; 512 MB leaves generous headroom while keeping a
/// junk download from exhausting memory.
pub const MAX_BUNDLE_BYTES: usize = 512 * 1024 * 1024;
const HEADER_LEN: usize = 8 + 4 + SALT_LEN + NONCE_LEN;

/// Derive the bundle key from a passphrase. PBKDF2-HMAC-SHA256 via ring;
/// the output is a raw 32-byte ChaCha20-Poly1305 key, never printed.
fn derive_key(passphrase: &str, salt: &[u8], iterations: u32) -> Vec<u8> {
    let mut key = vec![0u8; KEY_LEN];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(iterations).expect("iterations checked by caller"),
        salt,
        passphrase.as_bytes(),
        &mut key,
    );
    key
}

/// Encrypts `plaintext` (the packed archive) under `passphrase` and
/// returns the bundle bytes:
///
/// ```text
/// magic (8) | iterations (4, BE) | salt (16) | nonce (12) | ciphertext+tag
/// ```
pub fn encrypt_bundle(passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    encrypt_bundle_with_iterations(passphrase, plaintext, DEFAULT_PBKDF2_ITERATIONS)
}

pub fn encrypt_bundle_with_iterations(
    passphrase: &str,
    plaintext: &[u8],
    iterations: u32,
) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("a backup passphrase must not be empty".into());
    }
    if iterations == 0 || iterations > MAX_PBKDF2_ITERATIONS {
        return Err(format!("invalid iteration count {iterations}"));
    }
    let mut salt = vec![0u8; SALT_LEN];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut salt)
        .map_err(|_| "system random source unavailable".to_string())?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce_bytes)
        .map_err(|_| "system random source unavailable".to_string())?;

    let key_bytes = derive_key(passphrase, &salt, iterations);
    let key = ring::aead::LessSafeKey::new(
        ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, &key_bytes)
            .map_err(|_| "key setup failed".to_string())?,
    );
    let nonce = ring::aead::Nonce::assume_unique_for_key(nonce_bytes);
    let mut ciphertext = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, ring::aead::Aad::empty(), &mut ciphertext)
        .map_err(|_| "backup encryption failed".to_string())?;

    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(BUNDLE_MAGIC);
    out.extend_from_slice(&iterations.to_be_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts a bundle produced by [`encrypt_bundle`]. A wrong passphrase
/// and a corrupted file are indistinguishable (Poly1305 says so), and
/// both are reported the same way: the caller must not guess which.
pub fn decrypt_bundle(passphrase: &str, bundle: &[u8]) -> Result<Vec<u8>, String> {
    if bundle.len() > MAX_BUNDLE_BYTES {
        return Err(format!(
            "backup file is too large ({} bytes; the limit is {MAX_BUNDLE_BYTES})",
            bundle.len()
        ));
    }
    if bundle.len() < HEADER_LEN {
        return Err("this file is not a Place Me backup (too short)".into());
    }
    if &bundle[..8] != BUNDLE_MAGIC {
        return Err("this file is not a Place Me backup".into());
    }
    let iterations = u32::from_be_bytes([bundle[8], bundle[9], bundle[10], bundle[11]]);
    if iterations == 0 || iterations > MAX_PBKDF2_ITERATIONS {
        return Err(format!(
            "this backup's header is corrupt (iteration count {iterations})"
        ));
    }
    let salt = &bundle[12..12 + SALT_LEN];
    let nonce_bytes: [u8; NONCE_LEN] = bundle[12 + SALT_LEN..HEADER_LEN]
        .try_into()
        .expect("slice length is NONCE_LEN by construction");
    let key_bytes = derive_key(passphrase, salt, iterations);
    let key = ring::aead::LessSafeKey::new(
        ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, &key_bytes)
            .map_err(|_| "key setup failed".to_string())?,
    );
    let nonce = ring::aead::Nonce::try_assume_unique_for_key(&nonce_bytes)
        .map_err(|_| "this backup's header is corrupt".to_string())?;
    let mut plaintext = bundle[HEADER_LEN..].to_vec();
    let opened = key
        .open_in_place(nonce, ring::aead::Aad::empty(), &mut plaintext)
        .map_err(|_| {
            "could not decrypt this backup: wrong passphrase, or the file is damaged".to_string()
        })?;
    Ok(opened.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadence_parses_and_defaults_to_weekly() {
        assert_eq!(BackupCadence::default(), BackupCadence::Weekly);
        for (text, want) in [
            ("manual", BackupCadence::Manual),
            ("weekly", BackupCadence::Weekly),
            ("monthly", BackupCadence::Monthly),
        ] {
            assert_eq!(BackupCadence::parse(text), Some(want), "{text}");
            assert_eq!(want.as_str(), text);
        }
        assert_eq!(BackupCadence::parse("daily"), None);
    }

    #[test]
    fn a_never_backed_up_install_is_due_immediately() {
        let now = 1_800_000_000;
        assert!(BackupCadence::Weekly.is_due(now, None));
        assert!(BackupCadence::Monthly.is_due(now, None));
        assert!(!BackupCadence::Manual.is_due(now, None));
    }

    #[test]
    fn weekly_due_boundary_is_exact() {
        let now = 1_800_000_000;
        let week = BackupCadence::Weekly.min_interval_secs().expect("weekly");
        assert!(!BackupCadence::Weekly.is_due(now, Some(now - week + 1)));
        assert!(BackupCadence::Weekly.is_due(now, Some(now - week)));
        let month = BackupCadence::Monthly.min_interval_secs().expect("monthly");
        assert!(!BackupCadence::Monthly.is_due(now, Some(now - week)));
        assert!(BackupCadence::Monthly.is_due(now, Some(now - month)));
    }

    #[test]
    fn connection_state_needs_credentials_and_a_token() {
        let mut settings = BackupSettings::default();
        assert!(!settings.has_client_credentials());
        assert!(!settings.is_connected());

        settings.google_client_id = Some("id".into());
        settings.google_client_secret = Some("secret".into());
        assert!(settings.has_client_credentials());
        assert!(
            !settings.is_connected(),
            "credentials alone are not connected"
        );

        settings.google_refresh_token = Some("  ".into());
        assert!(!settings.is_connected(), "a blank token is not a token");

        settings.google_refresh_token = Some("1//token".into());
        assert!(settings.is_connected());
    }

    #[test]
    fn settings_serialize_with_camel_case_and_round_trip() {
        let settings = BackupSettings {
            google_client_id: Some("cid".into()),
            google_client_secret: Some("csecret".into()),
            google_refresh_token: Some("rt".into()),
            google_account_email: Some("you@example.com".into()),
            drive_folder_id: Some("folder1".into()),
            cadence: BackupCadence::Monthly,
            last_backup_started_at: Some(10),
            last_backup_at: Some(9),
            last_backup_file: Some("place-me-backup-x.pmbak".into()),
            last_error: None,
        };
        let json = serde_json::to_string(&settings).expect("serialize");
        assert!(json.contains("\"googleClientId\""), "{json}");
        assert!(json.contains("\"driveFolderId\""), "{json}");
        assert!(json.contains("\"cadence\":\"monthly\""), "{json}");
        let back: BackupSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, settings);
    }

    #[test]
    fn bundle_round_trips_with_the_right_passphrase() {
        let plain = b"archive-bytes";
        let bundle =
            encrypt_bundle_with_iterations("correct horse", plain, 1_000).expect("encrypt");
        assert!(bundle.starts_with(BUNDLE_MAGIC));
        let opened = decrypt_bundle("correct horse", &bundle).expect("decrypt");
        assert_eq!(opened, plain);
    }

    #[test]
    fn a_wrong_passphrase_and_tampering_both_fail() {
        let bundle = encrypt_bundle_with_iterations("right", b"secret", 1_000).expect("encrypt");
        assert!(decrypt_bundle("wrong", &bundle).is_err());

        let mut tampered = bundle.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(
            decrypt_bundle("right", &tampered).is_err(),
            "tampered ciphertext"
        );
    }

    #[test]
    fn foreign_and_truncated_files_are_refused() {
        assert!(decrypt_bundle("pw", b"not a backup at all").is_err());
        let bundle = encrypt_bundle_with_iterations("pw", b"x", 1_000).expect("encrypt");
        assert!(
            decrypt_bundle("pw", &bundle[..10]).is_err(),
            "truncated header"
        );
        let mut header_only = bundle[..HEADER_LEN].to_vec();
        assert!(decrypt_bundle("pw", &header_only).is_err(), "no ciphertext");
        header_only.clear();
    }

    #[test]
    fn absurd_iteration_counts_in_a_header_are_refused_before_deriving() {
        let mut bundle = encrypt_bundle_with_iterations("pw", b"x", 1_000).expect("encrypt");
        bundle[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        let err = decrypt_bundle("pw", &bundle).expect_err("must refuse");
        assert!(err.contains("corrupt"), "{err}");
    }

    #[test]
    fn an_empty_passphrase_cannot_encrypt() {
        assert!(encrypt_bundle_with_iterations("", b"x", 1_000).is_err());
    }

    #[test]
    fn the_same_plaintext_encrypts_differently_each_time() {
        // Random salt + nonce: two backups in a row must not share bytes,
        // or equality of Drive files would leak "nothing changed".
        let a = encrypt_bundle_with_iterations("pw", b"same", 1_000).expect("a");
        let b = encrypt_bundle_with_iterations("pw", b"same", 1_000).expect("b");
        assert_ne!(a, b);
        assert_eq!(decrypt_bundle("pw", &a).expect("a"), b"same");
        assert_eq!(decrypt_bundle("pw", &b).expect("b"), b"same");
    }
}

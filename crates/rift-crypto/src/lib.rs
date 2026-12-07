use std::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

pub use rift_core::{Result, RiftError};

pub const KEY_LEN: usize = 32;
pub const SALT_LEN: usize = 32;
pub const NONCE_LEN: usize = 24;
pub const TAG_LEN: usize = 16;

/// Key Encryption Key derived from the master password or loaded from the OS keychain (`bio_kek`).
pub struct Kek(Zeroizing<[u8; KEY_LEN]>);

/// Data Encryption Key used to encrypt vault secret columns and BYO-Sync payloads.
pub struct Dek(Zeroizing<[u8; KEY_LEN]>);

/// Zeroized UTF-8 secret (master password, host password, passphrase, API token).
pub struct SecretString(Zeroizing<String>);

/// Zeroized arbitrary secret bytes (private keys, decrypted vault payloads).
pub struct SecretBytes(Zeroizing<Vec<u8>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl KdfParams {
    /// Default Argon2id parameters: 64 MiB memory, 3 iterations, 4 lanes.
    pub const DEFAULT: Self = Self {
        m_cost_kib: 65_536,
        t_cost: 3,
        p_cost: 4,
    };
}

impl Default for KdfParams {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Debug for Kek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Debug for Dek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Kek {
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl Dek {
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl SecretBytes {
    pub fn new(value: Vec<u8>) -> Self {
        Self(Zeroizing::new(value))
    }

    pub fn as_slice(&self) -> &[u8] {
        self.0.as_slice()
    }
}

fn fill_random(dest: &mut [u8]) -> Result<()> {
    getrandom::fill(dest).map_err(|err| RiftError::Crypto(format!("os csprng failure: {err}")))
}

pub fn generate_salt() -> Result<[u8; SALT_LEN]> {
    let mut salt = [0_u8; SALT_LEN];
    fill_random(&mut salt)?;
    Ok(salt)
}

pub fn generate_dek() -> Result<Dek> {
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);
    fill_random(key.as_mut())?;
    Ok(Dek(key))
}

pub fn generate_bio_kek() -> Result<Kek> {
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);
    fill_random(key.as_mut())?;
    Ok(Kek(key))
}

/// Derives a 32-byte KEK via Argon2id on a blocking worker thread, zeroizing the
/// password and the full Argon2id working memory buffer immediately before returning.
pub async fn derive_kek(
    password: SecretString,
    salt: [u8; SALT_LEN],
    params: KdfParams,
) -> Result<Kek> {
    let argon2_params = Params::new(
        params.m_cost_kib,
        params.t_cost,
        params.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|err| RiftError::Crypto(format!("invalid argon2id params: {err}")))?;

    tokio::task::spawn_blocking(move || {
        let block_count = argon2_params.block_count();
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params);
        let mut blocks = Zeroizing::new(vec![Block::new(); block_count]);
        let mut out = Zeroizing::new([0_u8; KEY_LEN]);

        argon2
            .hash_password_into_with_memory(password.as_bytes(), &salt, out.as_mut(), &mut *blocks)
            .map_err(|err| RiftError::Crypto(format!("argon2id derivation failed: {err}")))?;

        drop(blocks);
        drop(password);
        Ok(Kek(out))
    })
    .await
    .map_err(|err| RiftError::Runtime(format!("argon2id task panicked or cancelled: {err}")))?
}

/// Builds column-bound AAD: `table:record_id:column:schema_version`.
pub fn column_aad(table: &str, record_id: &str, column: &str, schema_version: u32) -> Vec<u8> {
    format!("{table}:{record_id}:{column}:{schema_version}").into_bytes()
}

/// Builds BYO-Sync blob AAD: `sync:<entity_type>:<entity_id>:<schema_version>`.
pub fn sync_aad(entity_type: &str, entity_id: &str, schema_version: u32) -> Vec<u8> {
    format!("sync:{entity_type}:{entity_id}:{schema_version}").into_bytes()
}

fn encrypt_raw(key: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let mut nonce_bytes = [0_u8; NONCE_LEN];
    fill_random(&mut nonce_bytes)?;
    let nonce = XNonce::from(nonce_bytes);

    let cipher = XChaCha20Poly1305::new(key.into());
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| RiftError::Crypto("aead encryption failed".into()))?;

    let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ciphertext);
    Ok(blob)
}

fn decrypt_raw(key: &[u8; KEY_LEN], blob: &[u8], aad: &[u8]) -> Result<SecretBytes> {
    if blob.len() < NONCE_LEN + TAG_LEN {
        return Err(RiftError::Crypto("ciphertext blob too short".into()));
    }
    let (nonce_slice, ciphertext) = blob.split_at(NONCE_LEN);
    let nonce_bytes: [u8; NONCE_LEN] = nonce_slice
        .try_into()
        .map_err(|_| RiftError::Crypto("invalid nonce length".into()))?;
    let nonce = XNonce::from(nonce_bytes);

    let cipher = XChaCha20Poly1305::new(key.into());
    let plaintext = cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| RiftError::Crypto("aead authentication failed".into()))?;

    Ok(SecretBytes::new(plaintext))
}

/// Encrypts `plaintext` with `dek` and `aad`, returning `nonce(24) || ciphertext`.
pub fn encrypt(dek: &Dek, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    encrypt_raw(dek.as_bytes(), plaintext, aad)
}

/// Decrypts a `nonce(24) || ciphertext` blob with `dek` and `aad`.
pub fn decrypt(dek: &Dek, blob: &[u8], aad: &[u8]) -> Result<SecretBytes> {
    decrypt_raw(dek.as_bytes(), blob, aad)
}

/// Wraps `dek` with `kek` and `aad`, returning `nonce(24) || ciphertext`.
pub fn wrap_dek(kek: &Kek, dek: &Dek, aad: &[u8]) -> Result<Vec<u8>> {
    encrypt_raw(kek.as_bytes(), dek.as_bytes(), aad)
}

/// Unwraps a `nonce(24) || ciphertext` wrapped DEK using `kek` and `aad`.
pub fn unwrap_dek(kek: &Kek, blob: &[u8], aad: &[u8]) -> Result<Dek> {
    let plaintext = decrypt_raw(kek.as_bytes(), blob, aad)?;
    let raw: [u8; KEY_LEN] = plaintext
        .as_slice()
        .try_into()
        .map_err(|_| RiftError::Crypto("unwrapped dek has invalid length".into()))?;
    Ok(Dek::from_bytes(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_encrypt_decrypt() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("hosts", "host-1", "password_enc", 1);
        let plaintext = b"super-secret-ssh-password";

        let blob = encrypt(&dek, plaintext, &aad).unwrap();
        assert_eq!(blob.len(), NONCE_LEN + plaintext.len() + TAG_LEN);

        let decrypted = decrypt(&dek, &blob, &aad).unwrap();
        assert_eq!(decrypted.as_slice(), plaintext);
    }

    #[test]
    fn round_trip_empty_plaintext() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("hosts", "host-1", "notes_enc", 1);

        let blob = encrypt(&dek, b"", &aad).unwrap();
        assert_eq!(blob.len(), NONCE_LEN + TAG_LEN);

        let decrypted = decrypt(&dek, &blob, &aad).unwrap();
        assert!(decrypted.as_slice().is_empty());
    }

    #[test]
    fn two_encryptions_of_same_plaintext_produce_different_nonces() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("ssh_keys", "key-1", "private_key_enc", 1);
        let plaintext = b"-----BEGIN OPENSSH PRIVATE KEY-----";

        let blob_a = encrypt(&dek, plaintext, &aad).unwrap();
        let blob_b = encrypt(&dek, plaintext, &aad).unwrap();

        assert_ne!(&blob_a[..NONCE_LEN], &blob_b[..NONCE_LEN]);
        assert_ne!(blob_a, blob_b);
        assert_eq!(decrypt(&dek, &blob_a, &aad).unwrap().as_slice(), plaintext);
        assert_eq!(decrypt(&dek, &blob_b, &aad).unwrap().as_slice(), plaintext);
    }

    #[test]
    fn tampered_ciphertext_fails_decryption() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("snippets", "snip-1", "command_body_enc", 1);

        let mut blob = encrypt(&dek, b"mysql -psecret", &aad).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;

        assert!(matches!(
            decrypt(&dek, &blob, &aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn tampered_nonce_fails_decryption() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("hosts", "host-1", "password_enc", 1);

        let mut blob = encrypt(&dek, b"hunter2", &aad).unwrap();
        blob[0] ^= 0x80;

        assert!(matches!(
            decrypt(&dek, &blob, &aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn truncated_blob_fails_decryption() {
        let dek = generate_dek().unwrap();
        let aad = column_aad("hosts", "host-1", "password_enc", 1);

        let short_blob = vec![0_u8; NONCE_LEN + TAG_LEN - 1];
        assert!(matches!(
            decrypt(&dek, &short_blob, &aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn wrong_aad_or_swapped_column_fails_decryption() {
        let dek = generate_dek().unwrap();
        let priv_aad = column_aad("ssh_keys", "key-1", "private_key_enc", 1);
        let pass_aad = column_aad("ssh_keys", "key-1", "passphrase_enc", 1);
        let other_row_aad = column_aad("ssh_keys", "key-2", "private_key_enc", 1);

        let blob = encrypt(&dek, b"private-key-bytes", &priv_aad).unwrap();

        assert!(matches!(
            decrypt(&dek, &blob, &pass_aad),
            Err(RiftError::Crypto(_))
        ));
        assert!(matches!(
            decrypt(&dek, &blob, &other_row_aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn wrong_key_fails_decryption() {
        let dek_a = generate_dek().unwrap();
        let dek_b = generate_dek().unwrap();
        let aad = column_aad("hosts", "host-1", "password_enc", 1);

        let blob = encrypt(&dek_a, b"secret", &aad).unwrap();
        assert!(matches!(
            decrypt(&dek_b, &blob, &aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn dek_wrap_and_unwrap_round_trip() {
        let kek = generate_bio_kek().unwrap();
        let wrong_kek = generate_bio_kek().unwrap();
        let dek = generate_dek().unwrap();
        let aad = column_aad("vault_meta", "1", "encrypted_dek", 1);
        let bio_aad = column_aad("vault_meta", "1", "biometric_encrypted_dek", 1);

        let wrapped = wrap_dek(&kek, &dek, &aad).unwrap();
        assert_eq!(wrapped.len(), NONCE_LEN + KEY_LEN + TAG_LEN);

        let unwrapped = unwrap_dek(&kek, &wrapped, &aad).unwrap();
        assert_eq!(unwrapped.as_bytes(), dek.as_bytes());

        assert!(matches!(
            unwrap_dek(&wrong_kek, &wrapped, &aad),
            Err(RiftError::Crypto(_))
        ));
        assert!(matches!(
            unwrap_dek(&kek, &wrapped, &bio_aad),
            Err(RiftError::Crypto(_))
        ));
    }

    #[test]
    fn unwrap_dek_rejects_wrong_plaintext_length() {
        let kek = generate_bio_kek().unwrap();
        let aad = column_aad("vault_meta", "1", "encrypted_dek", 1);
        let short_payload = encrypt_raw(kek.as_bytes(), b"too-short", &aad).unwrap();

        assert!(matches!(
            unwrap_dek(&kek, &short_payload, &aad),
            Err(RiftError::Crypto(msg)) if msg.contains("invalid length")
        ));
    }

    #[tokio::test]
    async fn derive_kek_with_default_argon2id_params_is_deterministic_and_distinct() {
        let salt_a = generate_salt().unwrap();
        let salt_b = generate_salt().unwrap();
        assert_ne!(salt_a, salt_b);

        let kek_1 = derive_kek(
            SecretString::new("correct-horse"),
            salt_a,
            KdfParams::DEFAULT,
        )
        .await
        .unwrap();
        let kek_2 = derive_kek(
            SecretString::new("correct-horse"),
            salt_a,
            KdfParams::DEFAULT,
        )
        .await
        .unwrap();
        let kek_diff_pwd = derive_kek(SecretString::new("wrong-horse"), salt_a, KdfParams::DEFAULT)
            .await
            .unwrap();
        let kek_diff_salt = derive_kek(
            SecretString::new("correct-horse"),
            salt_b,
            KdfParams::DEFAULT,
        )
        .await
        .unwrap();

        assert_eq!(kek_1.as_bytes(), kek_2.as_bytes());
        assert_ne!(kek_1.as_bytes(), kek_diff_pwd.as_bytes());
        assert_ne!(kek_1.as_bytes(), kek_diff_salt.as_bytes());
    }

    #[tokio::test]
    async fn derive_kek_rejects_invalid_params() {
        let salt = [7_u8; SALT_LEN];
        let invalid = KdfParams {
            m_cost_kib: 0,
            t_cost: 0,
            p_cost: 0,
        };
        assert!(matches!(
            derive_kek(SecretString::new("pw"), salt, invalid).await,
            Err(RiftError::Crypto(msg)) if msg.contains("invalid argon2id params")
        ));
    }

    #[test]
    fn secret_types_redact_debug_output() {
        let kek = Kek::from_bytes([0xAB; KEY_LEN]);
        let dek = Dek::from_bytes([0xCD; KEY_LEN]);
        let secret_str = SecretString::new("my-super-secret-password");
        let secret_bytes = SecretBytes::new(b"BEGIN PRIVATE KEY".to_vec());

        assert_eq!(format!("{kek:?}"), "[REDACTED]");
        assert_eq!(format!("{dek:?}"), "[REDACTED]");
        assert_eq!(format!("{secret_str:?}"), "[REDACTED]");
        assert_eq!(format!("{secret_bytes:?}"), "[REDACTED]");
    }

    #[test]
    fn aad_helpers_format_expected_bindings() {
        assert_eq!(
            column_aad("ssh_keys", "uuid-1", "private_key_enc", 1),
            b"ssh_keys:uuid-1:private_key_enc:1"
        );
        assert_eq!(sync_aad("hosts", "uuid-2", 1), b"sync:hosts:uuid-2:1");
    }
}

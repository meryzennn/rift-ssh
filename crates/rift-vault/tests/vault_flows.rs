use std::path::PathBuf;

use rift_vault::{CURRENT_SCHEMA_VERSION, KdfParams, RiftError, SecretString, Vault};
use uuid::Uuid;

struct TempVaultDb {
    dir: PathBuf,
    db_path: PathBuf,
}

impl TempVaultDb {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("rift-vault-test-{}", Uuid::now_v7()));
        let db_path = dir.join("vault.db");
        Self { dir, db_path }
    }
}

impl Drop for TempVaultDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Fast Argon2id parameters for unit/integration tests that exercise vault state machines.
/// Full 64 MiB default params are exercised separately in `default_argon2id_create_and_unlock`.
const FAST_KDF: KdfParams = KdfParams {
    m_cost_kib: 1024,
    t_cost: 1,
    p_cost: 1,
};

#[tokio::test]
async fn open_applies_required_memory_pragmas_and_runs_migrations() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();

    let pragmas = vault.inspect_pragmas().await.unwrap();
    assert_eq!(pragmas.journal_mode.to_ascii_lowercase(), "wal");
    assert_eq!(pragmas.synchronous, 1); // NORMAL
    assert_eq!(pragmas.cache_size, -4000);
    assert_eq!(pragmas.temp_store, 1); // FILE
    assert_eq!(pragmas.mmap_size, 0);
    assert_eq!(pragmas.foreign_keys, 1);
    assert_eq!(pragmas.user_version, CURRENT_SCHEMA_VERSION);

    let tables = vault.list_tables().await.unwrap();
    for expected in [
        "vault_meta",
        "groups",
        "ssh_keys",
        "hosts",
        "port_forwards",
        "snippets",
        "known_hosts",
        "command_history",
        "tombstones",
        "sync_state",
    ] {
        assert!(
            tables.iter().any(|t| t == expected),
            "missing table `{expected}` in {tables:?}"
        );
    }

    // Reopening an already-migrated database must succeed idempotently.
    drop(vault);
    let reopened = Vault::open(&tmp.db_path).await.unwrap();
    assert_eq!(
        reopened.inspect_pragmas().await.unwrap().user_version,
        CURRENT_SCHEMA_VERSION
    );
}

#[tokio::test]
async fn create_unlock_and_lock_lifecycle() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();

    assert!(!vault.is_initialized().await.unwrap());
    assert!(!vault.is_unlocked());
    assert!(matches!(
        vault.unlock(SecretString::new("any")).await,
        Err(RiftError::Vault(msg)) if msg.contains("not initialized")
    ));

    let meta = vault
        .create_vault_with_params(SecretString::new("master-pass-123"), FAST_KDF)
        .await
        .unwrap();
    assert_eq!(meta.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(meta.kdf_algorithm, "argon2id");
    assert_eq!(meta.kdf_params, FAST_KDF);
    assert!(!meta.vault_id.is_empty());
    assert!(vault.is_initialized().await.unwrap());
    assert!(vault.is_unlocked());

    // Encrypting works while unlocked.
    let ct = vault
        .encrypt_field("hosts", "h1", "password_enc", b"root-pass")
        .unwrap();
    assert_eq!(
        vault
            .decrypt_field("hosts", "h1", "password_enc", &ct)
            .unwrap()
            .as_slice(),
        b"root-pass"
    );

    // Locking wipes the DEK and blocks field encryption/decryption.
    vault.lock();
    assert!(!vault.is_unlocked());
    assert!(matches!(
        vault.encrypt_field("hosts", "h1", "password_enc", b"x"),
        Err(RiftError::Vault(msg)) if msg.contains("locked")
    ));
    assert!(matches!(
        vault.decrypt_field("hosts", "h1", "password_enc", &ct),
        Err(RiftError::Vault(msg)) if msg.contains("locked")
    ));

    // Wrong password fails and leaves vault locked.
    assert!(matches!(
        vault.unlock(SecretString::new("wrong-pass")).await,
        Err(RiftError::Crypto(_))
    ));
    assert!(!vault.is_unlocked());

    // Correct password unlocks and restores access to existing ciphertexts.
    let unlocked_meta = vault
        .unlock(SecretString::new("master-pass-123"))
        .await
        .unwrap();
    assert_eq!(unlocked_meta.vault_id, meta.vault_id);
    assert!(vault.is_unlocked());
    assert_eq!(
        vault
            .decrypt_field("hosts", "h1", "password_enc", &ct)
            .unwrap()
            .as_slice(),
        b"root-pass"
    );
}

#[tokio::test]
async fn create_vault_rejects_empty_password_and_reinitialization() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();

    assert!(matches!(
        vault
            .create_vault_with_params(SecretString::new(""), FAST_KDF)
            .await,
        Err(RiftError::Vault(msg)) if msg.contains("empty")
    ));

    vault
        .create_vault_with_params(SecretString::new("initial-secret"), FAST_KDF)
        .await
        .unwrap();

    assert!(matches!(
        vault
            .create_vault_with_params(SecretString::new("second-secret"), FAST_KDF)
            .await,
        Err(RiftError::Vault(msg)) if msg.contains("already initialized")
    ));
}

#[tokio::test]
async fn change_master_password_rewraps_dek_only_preserving_existing_secrets() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();
    vault
        .create_vault_with_params(SecretString::new("old-password"), FAST_KDF)
        .await
        .unwrap();

    let snippet_ct = vault
        .encrypt_field("snippets", "s1", "command_body_enc", b"docker ps -a")
        .unwrap();

    let (old_salt, old_wrapped_dek): (Vec<u8>, Vec<u8>) = {
        let conn = rusqlite::Connection::open(&tmp.db_path).unwrap();
        conn.query_row(
            "SELECT kdf_salt, encrypted_dek FROM vault_meta WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };

    vault
        .change_master_password_with_params(
            SecretString::new("old-password"),
            SecretString::new("new-strong-password"),
            FAST_KDF,
        )
        .await
        .unwrap();

    let (new_salt, new_wrapped_dek): (Vec<u8>, Vec<u8>) = {
        let conn = rusqlite::Connection::open(&tmp.db_path).unwrap();
        conn.query_row(
            "SELECT kdf_salt, encrypted_dek FROM vault_meta WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_ne!(old_salt, new_salt);
    assert_ne!(old_wrapped_dek, new_wrapped_dek);

    // Lock, reopen from disk, confirm old password fails and new password decrypts old secret.
    vault.lock();
    drop(vault);

    let reopened = Vault::open(&tmp.db_path).await.unwrap();
    assert!(matches!(
        reopened.unlock(SecretString::new("old-password")).await,
        Err(RiftError::Crypto(_))
    ));
    reopened
        .unlock(SecretString::new("new-strong-password"))
        .await
        .unwrap();
    assert_eq!(
        reopened
            .decrypt_field("snippets", "s1", "command_body_enc", &snippet_ct)
            .unwrap()
            .as_slice(),
        b"docker ps -a"
    );
}

#[tokio::test]
async fn change_master_password_rejects_locked_vault_wrong_current_or_empty_new() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();
    vault
        .create_vault_with_params(SecretString::new("cur-pass"), FAST_KDF)
        .await
        .unwrap();

    assert!(matches!(
        vault
            .change_master_password_with_params(
                SecretString::new("cur-pass"),
                SecretString::new(""),
                FAST_KDF,
            )
            .await,
        Err(RiftError::Vault(msg)) if msg.contains("empty")
    ));

    assert!(matches!(
        vault
            .change_master_password_with_params(
                SecretString::new("wrong-cur-pass"),
                SecretString::new("new-pass"),
                FAST_KDF,
            )
            .await,
        Err(RiftError::Crypto(_))
    ));

    vault.lock();
    assert!(matches!(
        vault
            .change_master_password_with_params(
                SecretString::new("cur-pass"),
                SecretString::new("new-pass"),
                FAST_KDF,
            )
            .await,
        Err(RiftError::Vault(msg)) if msg.contains("unlocked")
    ));
}

#[tokio::test]
async fn default_argon2id_create_and_unlock_end_to_end() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();

    let meta = vault
        .create_vault(SecretString::new("prod-master-password"))
        .await
        .unwrap();
    assert_eq!(meta.kdf_params, KdfParams::DEFAULT);

    vault.lock();
    let unlocked = vault
        .unlock(SecretString::new("prod-master-password"))
        .await
        .unwrap();
    assert_eq!(unlocked.vault_id, meta.vault_id);
    assert!(vault.is_unlocked());
}

#[tokio::test]
async fn vault_debug_output_redacts_secrets_and_shows_lock_state() {
    let tmp = TempVaultDb::new();
    let vault = Vault::open(&tmp.db_path).await.unwrap();
    assert!(format!("{vault:?}").contains("unlocked: false"));

    vault
        .create_vault_with_params(SecretString::new("top-secret-pw"), FAST_KDF)
        .await
        .unwrap();
    let debug = format!("{vault:?}");
    assert!(debug.contains("unlocked: true"));
    assert!(!debug.contains("top-secret-pw"));
}

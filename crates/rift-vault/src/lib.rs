use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rift_crypto::{
    Dek, SALT_LEN, column_aad, decrypt, derive_kek, encrypt, generate_dek, generate_salt,
    unwrap_dek, wrap_dek,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use rift_core::{Result, RiftError};
pub use rift_crypto::{KdfParams, SecretBytes, SecretString};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;
const KDF_ALGORITHM_ARGON2ID: &str = "argon2id";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const MIGRATIONS: &[(u32, &str)] = &[(1, include_str!("../migrations/0001_init.sql"))];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultMeta {
    pub schema_version: u32,
    pub kdf_algorithm: String,
    pub kdf_params: KdfParams,
    pub vault_id: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlitePragmas {
    pub journal_mode: String,
    pub synchronous: i64,
    pub cache_size: i64,
    pub temp_store: i64,
    pub mmap_size: i64,
    pub foreign_keys: i64,
    pub user_version: u32,
}

#[derive(Serialize, Deserialize)]
struct KdfParamsJson {
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
}

impl From<KdfParams> for KdfParamsJson {
    fn from(p: KdfParams) -> Self {
        Self {
            m_cost_kib: p.m_cost_kib,
            t_cost: p.t_cost,
            p_cost: p.p_cost,
        }
    }
}

impl From<KdfParamsJson> for KdfParams {
    fn from(p: KdfParamsJson) -> Self {
        Self {
            m_cost_kib: p.m_cost_kib,
            t_cost: p.t_cost,
            p_cost: p.p_cost,
        }
    }
}

struct StoredVaultMeta {
    meta: VaultMeta,
    kdf_salt: [u8; SALT_LEN],
    encrypted_dek: Vec<u8>,
}

/// Local SQLite vault managing connection pragmas, schema migrations, and in-memory DEK lifecycle.
pub struct Vault {
    conn: Arc<Mutex<Connection>>,
    dek: Mutex<Option<Dek>>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault")
            .field("unlocked", &self.is_unlocked())
            .finish()
    }
}

fn map_sql(err: rusqlite::Error) -> RiftError {
    RiftError::Vault(err.to_string())
}

fn unix_timestamp() -> Result<i64> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| RiftError::Vault(format!("system clock before unix epoch: {err}")))?
        .as_secs();
    i64::try_from(secs).map_err(|_| RiftError::Vault("timestamp overflow".into()))
}

fn apply_pragmas(conn: &Connection) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT).map_err(map_sql)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -4000;
         PRAGMA temp_store = FILE;
         PRAGMA mmap_size = 0;",
    )
    .map_err(map_sql)
}

fn run_migrations(conn: &mut Connection) -> Result<()> {
    let current: u32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(map_sql)?;

    if current > CURRENT_SCHEMA_VERSION {
        return Err(RiftError::Vault(format!(
            "unsupported vault schema version {current} (max supported: {CURRENT_SCHEMA_VERSION})"
        )));
    }

    for &(version, sql) in MIGRATIONS {
        if version > current {
            let tx = conn.transaction().map_err(map_sql)?;
            tx.execute_batch(sql).map_err(map_sql)?;
            tx.pragma_update(None, "user_version", version)
                .map_err(map_sql)?;
            tx.commit().map_err(map_sql)?;
        }
    }

    Ok(())
}

fn load_stored_meta(conn: &Connection) -> Result<Option<StoredVaultMeta>> {
    let row = conn
        .query_row(
            "SELECT schema_version, kdf_algorithm, kdf_params_json, kdf_salt, encrypted_dek, vault_id, created_at, updated_at
             FROM vault_meta WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                    r.get::<_, Vec<u8>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            },
        )
        .optional()
        .map_err(map_sql)?;

    let Some((
        schema_version,
        kdf_algorithm,
        kdf_params_json,
        salt_vec,
        encrypted_dek,
        vault_id,
        created_at,
        updated_at,
    )) = row
    else {
        return Ok(None);
    };

    if kdf_algorithm != KDF_ALGORITHM_ARGON2ID {
        return Err(RiftError::Vault(format!(
            "unsupported KDF algorithm: {kdf_algorithm}"
        )));
    }

    let kdf_params: KdfParamsJson = serde_json::from_str(&kdf_params_json)
        .map_err(|err| RiftError::Vault(format!("invalid kdf_params_json: {err}")))?;
    let kdf_salt: [u8; SALT_LEN] = salt_vec
        .try_into()
        .map_err(|_| RiftError::Vault("invalid kdf_salt length in vault_meta".into()))?;

    Ok(Some(StoredVaultMeta {
        meta: VaultMeta {
            schema_version,
            kdf_algorithm,
            kdf_params: kdf_params.into(),
            vault_id,
            created_at,
            updated_at,
        },
        kdf_salt,
        encrypted_dek,
    }))
}

impl Vault {
    /// Opens (or creates) the SQLite vault at `path`, applies memory/WAL pragmas, and runs migrations.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let conn = tokio::task::spawn_blocking(move || -> Result<Connection> {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            let mut conn = Connection::open(&path).map_err(map_sql)?;
            apply_pragmas(&conn)?;
            run_migrations(&mut conn)?;
            Ok(conn)
        })
        .await
        .map_err(|err| RiftError::Runtime(format!("vault open task failed: {err}")))??;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            dek: Mutex::new(None),
        })
    }

    async fn with_conn<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock();
            f(&mut guard)
        })
        .await
        .map_err(|err| RiftError::Runtime(format!("vault db task failed: {err}")))?
    }

    /// Queries the active SQLite pragmas on the open connection.
    pub async fn inspect_pragmas(&self) -> Result<SqlitePragmas> {
        self.with_conn(|conn| {
            let journal_mode: String = conn
                .pragma_query_value(None, "journal_mode", |r| r.get(0))
                .map_err(map_sql)?;
            let synchronous: i64 = conn
                .pragma_query_value(None, "synchronous", |r| r.get(0))
                .map_err(map_sql)?;
            let cache_size: i64 = conn
                .pragma_query_value(None, "cache_size", |r| r.get(0))
                .map_err(map_sql)?;
            let temp_store: i64 = conn
                .pragma_query_value(None, "temp_store", |r| r.get(0))
                .map_err(map_sql)?;
            let mmap_size: i64 = conn
                .pragma_query_value(None, "mmap_size", |r| r.get(0))
                .map_err(map_sql)?;
            let foreign_keys: i64 = conn
                .pragma_query_value(None, "foreign_keys", |r| r.get(0))
                .map_err(map_sql)?;
            let user_version: u32 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .map_err(map_sql)?;

            Ok(SqlitePragmas {
                journal_mode,
                synchronous,
                cache_size,
                temp_store,
                mmap_size,
                foreign_keys,
                user_version,
            })
        })
        .await
    }

    /// Lists all user tables (including FTS5 virtual tables) in the database.
    pub async fn list_tables(&self) -> Result<Vec<String>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )
                .map_err(map_sql)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(map_sql)?;
            let mut tables = Vec::new();
            for row in rows {
                tables.push(row.map_err(map_sql)?);
            }
            Ok(tables)
        })
        .await
    }

    /// Returns `true` if `vault_meta` has been created.
    pub async fn is_initialized(&self) -> Result<bool> {
        self.with_conn(|conn| {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM vault_meta WHERE id = 1)",
                    [],
                    |r| r.get(0),
                )
                .map_err(map_sql)?;
            Ok(exists)
        })
        .await
    }

    /// Returns `true` when the unwrapped DEK is currently held in memory.
    pub fn is_unlocked(&self) -> bool {
        self.dek.lock().is_some()
    }

    /// Initializes a brand-new vault with default Argon2id parameters (`m=65536 KiB, t=3, p=4`)
    /// and unlocks it in memory.
    pub async fn create_vault(&self, master_password: SecretString) -> Result<VaultMeta> {
        self.create_vault_with_params(master_password, KdfParams::DEFAULT)
            .await
    }

    /// Initializes a brand-new vault with explicit Argon2id parameters and unlocks it in memory.
    pub async fn create_vault_with_params(
        &self,
        master_password: SecretString,
        params: KdfParams,
    ) -> Result<VaultMeta> {
        if master_password.as_str().is_empty() {
            return Err(RiftError::Vault("master password cannot be empty".into()));
        }
        if self.is_initialized().await? {
            return Err(RiftError::Vault("vault is already initialized".into()));
        }

        let salt = generate_salt()?;
        let dek = generate_dek()?;
        let kek = derive_kek(master_password, salt, params).await?;
        let aad = column_aad("vault_meta", "1", "encrypted_dek", CURRENT_SCHEMA_VERSION);
        let encrypted_dek = wrap_dek(&kek, &dek, &aad)?;
        drop(kek);

        let now = unix_timestamp()?;
        let vault_id = Uuid::now_v7().to_string();
        let params_json = serde_json::to_string(&KdfParamsJson::from(params))
            .map_err(|err| RiftError::Vault(format!("failed to serialize kdf params: {err}")))?;

        let meta = VaultMeta {
            schema_version: CURRENT_SCHEMA_VERSION,
            kdf_algorithm: KDF_ALGORITHM_ARGON2ID.to_string(),
            kdf_params: params,
            vault_id: vault_id.clone(),
            created_at: now,
            updated_at: now,
        };

        self.with_conn(move |conn| {
            let tx = conn.transaction().map_err(map_sql)?;
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM vault_meta WHERE id = 1)",
                    [],
                    |r| r.get(0),
                )
                .map_err(map_sql)?;
            if exists {
                return Err(RiftError::Vault("vault is already initialized".into()));
            }
            tx.execute(
                "INSERT INTO vault_meta (
                    id, schema_version, kdf_algorithm, kdf_params_json, kdf_salt,
                    encrypted_dek, biometric_encrypted_dek, vault_id, created_at, updated_at
                 ) VALUES (1, ?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
                params![
                    CURRENT_SCHEMA_VERSION,
                    KDF_ALGORITHM_ARGON2ID,
                    params_json,
                    salt.as_slice(),
                    encrypted_dek.as_slice(),
                    vault_id,
                    now,
                    now,
                ],
            )
            .map_err(map_sql)?;
            tx.commit().map_err(map_sql)?;
            Ok(())
        })
        .await?;

        *self.dek.lock() = Some(dek);
        Ok(meta)
    }

    /// Derives the KEK from `master_password`, unwraps the DEK, and unlocks the vault in memory.
    pub async fn unlock(&self, master_password: SecretString) -> Result<VaultMeta> {
        let stored = self
            .with_conn(|conn| load_stored_meta(conn))
            .await?
            .ok_or_else(|| RiftError::Vault("vault is not initialized".into()))?;

        let kek = derive_kek(master_password, stored.kdf_salt, stored.meta.kdf_params).await?;
        let aad = column_aad(
            "vault_meta",
            "1",
            "encrypted_dek",
            stored.meta.schema_version,
        );
        let dek = unwrap_dek(&kek, &stored.encrypted_dek, &aad)?;
        drop(kek);

        *self.dek.lock() = Some(dek);
        Ok(stored.meta)
    }

    /// Immediately drops and zeroizes the in-memory DEK.
    pub fn lock(&self) {
        let _ = self.dek.lock().take();
    }

    /// Re-wraps the existing DEK under a newly derived KEK (fresh salt & nonce) using default Argon2id params.
    pub async fn change_master_password(
        &self,
        current_password: SecretString,
        new_password: SecretString,
    ) -> Result<()> {
        self.change_master_password_with_params(current_password, new_password, KdfParams::DEFAULT)
            .await
    }

    /// Re-wraps the existing DEK under a newly derived KEK with explicit Argon2id params.
    /// Existing encrypted vault columns remain untouched because the DEK itself does not change.
    pub async fn change_master_password_with_params(
        &self,
        current_password: SecretString,
        new_password: SecretString,
        new_params: KdfParams,
    ) -> Result<()> {
        if !self.is_unlocked() {
            return Err(RiftError::Vault(
                "vault must be unlocked to change master password".into(),
            ));
        }
        if new_password.as_str().is_empty() {
            return Err(RiftError::Vault(
                "new master password cannot be empty".into(),
            ));
        }

        let stored = self
            .with_conn(|conn| load_stored_meta(conn))
            .await?
            .ok_or_else(|| RiftError::Vault("vault is not initialized".into()))?;

        let aad = column_aad(
            "vault_meta",
            "1",
            "encrypted_dek",
            stored.meta.schema_version,
        );
        let old_kek = derive_kek(current_password, stored.kdf_salt, stored.meta.kdf_params).await?;
        let dek = unwrap_dek(&old_kek, &stored.encrypted_dek, &aad)?;
        drop(old_kek);

        let new_salt = generate_salt()?;
        let new_kek = derive_kek(new_password, new_salt, new_params).await?;
        let new_encrypted_dek = wrap_dek(&new_kek, &dek, &aad)?;
        drop(new_kek);
        drop(dek);

        let now = unix_timestamp()?;
        let new_params_json = serde_json::to_string(&KdfParamsJson::from(new_params))
            .map_err(|err| RiftError::Vault(format!("failed to serialize kdf params: {err}")))?;

        self.with_conn(move |conn| {
            let tx = conn.transaction().map_err(map_sql)?;
            tx.execute(
                "UPDATE vault_meta
                 SET kdf_params_json = ?1, kdf_salt = ?2, encrypted_dek = ?3, updated_at = ?4
                 WHERE id = 1",
                params![
                    new_params_json,
                    new_salt.as_slice(),
                    new_encrypted_dek.as_slice(),
                    now,
                ],
            )
            .map_err(map_sql)?;
            tx.commit().map_err(map_sql)?;
            Ok(())
        })
        .await
    }

    /// Encrypts a secret column value using the unlocked DEK and column-bound AAD.
    pub fn encrypt_field(
        &self,
        table: &str,
        record_id: &str,
        column: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>> {
        let guard = self.dek.lock();
        let dek = guard
            .as_ref()
            .ok_or_else(|| RiftError::Vault("vault is locked".into()))?;
        let aad = column_aad(table, record_id, column, CURRENT_SCHEMA_VERSION);
        encrypt(dek, plaintext, &aad)
    }

    /// Decrypts a secret column value (`nonce(24) || ciphertext`) using the unlocked DEK and column-bound AAD.
    pub fn decrypt_field(
        &self,
        table: &str,
        record_id: &str,
        column: &str,
        blob: &[u8],
    ) -> Result<SecretBytes> {
        let guard = self.dek.lock();
        let dek = guard
            .as_ref()
            .ok_or_else(|| RiftError::Vault("vault is locked".into()))?;
        let aad = column_aad(table, record_id, column, CURRENT_SCHEMA_VERSION);
        decrypt(dek, blob, &aad)
    }
}

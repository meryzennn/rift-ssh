# 2026-12-07 - Implement rift-vault (SQLite, Pragmas, Migrations, Vault Lifecycle)

## Goal
Implement the encrypted local vault crate `rift-vault` (`#12`) using `rusqlite` (`bundled` SQLite + FTS5) behind `parking_lot::Mutex` via `tokio::task::spawn_blocking`, strict memory pragmas, `PRAGMA user_version` migrations for the `docs/ARCHITECTURE.md` §7 schema, and create / unlock / lock / change-master-password flows with temp-DB integration tests.

## Changes Made
- `Cargo.toml` & `crates/rift-vault/Cargo.toml`:
  - Added `rusqlite 0.43` (`default-features = false, features = ["bundled"]`), `parking_lot 0.13`, `serde 1` (`derive`), `serde_json 1`, `uuid 1` (`v7`), `rift-crypto`, and `tokio`.
- `crates/rift-vault/migrations/0001_init.sql`:
  - Full §7 schema (`vault_meta` with `biometric_encrypted_dek`, `groups`, `ssh_keys`, `hosts`, `port_forwards`, `snippets` with `command_body_enc`, `known_hosts`, FTS5 `command_history`, `tombstones`, `sync_state`) with zero separate `*_nonce` columns.
- `crates/rift-vault/src/lib.rs`:
  - `Vault::open`: opens SQLite via `spawn_blocking`, sets `busy_timeout(5s)`, enforces `foreign_keys = ON`, `journal_mode = WAL`, `synchronous = NORMAL`, `cache_size = -4000`, `temp_store = FILE`, `mmap_size = 0`, and runs embedded `user_version` migrations atomically (rejecting unsupported future schema versions).
  - `Vault::create_vault` / `create_vault_with_params`: validates non-empty password and uninitialized state, generates 32-byte salt + DEK + UUIDv7 `vault_id`, derives KEK via `rift-crypto`, wraps DEK with AAD `vault_meta:1:encrypted_dek:1`, persists `vault_meta`, unlocks in memory, and drops KEK immediately.
  - `Vault::unlock` & `Vault::lock`: unwraps DEK into `Mutex<Option<Dek>>`; `lock()` drops the `Dek` immediately so `Zeroizing` wipes all 32 key bytes.
  - `Vault::change_master_password` / `change_master_password_with_params`: requires unlocked vault, verifies current password against `vault_meta.encrypted_dek`, generates a fresh 32-byte salt and nonce, re-wraps **only** the existing DEK without re-encrypting vault rows, and updates `vault_meta` atomically.
  - `Vault::encrypt_field` / `decrypt_field`: encrypts/decrypts column blobs using column-bound AAD (`table:record_id:column:schema_version`) when unlocked and errors cleanly when locked.
  - Custom `Debug` prints only `Vault { unlocked: <bool> }`.
- `crates/rift-vault/tests/vault_flows.rs`:
  - 7 integration tests on real temp SQLite files verifying pragmas & idempotent migrations, create/unlock/lock lifecycle, empty-password & re-init rejection, change-master-password DEK re-wrap preserving existing ciphertexts, error cases, default 64 MiB Argon2id end-to-end flow, and redacted `Debug`.
- `docs/ROADMAP.md`: marked Phase 1 `rift-vault` task `[x]`.

## Decisions & Notes
- Disabled `rusqlite 0.43`'s default features (`default-features = false, features = ["bundled"]`) to avoid pulling `sqlite-wasm-rs` / `wasm-bindgen` into native desktop builds while keeping bundled SQLite + FTS5.
- Kept JSON serialization (`KdfParamsJson`) private inside `rift-vault` so `rift-crypto` stays free of `serde` dependencies.
- Zero `.unwrap()` / `.expect()` in production code paths; integration tests clean up temp directories via an RAII `TempVaultDb` guard (no `tempfile` dev-dependency needed).

## Verification
- Followed TDD: ran all 7 integration tests first (RED: 7 failed on stubs), implemented `rift-vault`, and verified GREEN.
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`24` tests passed, `0` failed — 7 in `rift-vault`, 14 in `rift-crypto`, 2 in `rift-app`, 1 in `rift-core`).
- `cargo build --release`: passed (`riftssh.exe` = `0.89 MiB`).
- GitHub Actions CI (`ubuntu-latest`, `macos-latest`, `windows-latest`, `Cargo Deny`): verified green on PR.

## Next Steps
- Next in Phase 1: `#14` (`rift-pty` with OS shell detection) or `#13` (`iced` Vault Setup & Lock Screen UI with idle auto-lock).

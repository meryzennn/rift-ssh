# 2026-12-07 - Implement rift-crypto (Argon2id KDF, XChaCha20-Poly1305, Zeroizing)

## Goal
Implement the vault cryptography crate `rift-crypto` (`#11`) with Argon2id key derivation (`m=65536 KiB, t=3, p=4`), XChaCha20-Poly1305 AEAD storing `nonce(24) || ciphertext` with column-bound AAD (`#2`), DEK generation and wrapping/unwrapping, and `Zeroizing` secret wrappers with redacted `Debug` output.

## Changes Made
- `Cargo.toml` & `crates/rift-crypto/Cargo.toml`: added `argon2 0.6` (`alloc`, `zeroize`), `chacha20poly1305 0.11` (`alloc`, `zeroize`), `getrandom 0.4`, `zeroize 1` (`alloc`), and `tokio` (`spawn_blocking`).
- `crates/rift-crypto/src/lib.rs`:
  - Distinct zeroize-on-drop secret types (`Kek`, `Dek`, `SecretString`, `SecretBytes`) all implementing custom `Debug` printing `[REDACTED]`.
  - `KdfParams::DEFAULT` (`m=65536 KiB`, `t=3`, `p=4`) and async `derive_kek(...)` running Argon2id v0x13 inside `tokio::task::spawn_blocking`.
  - Explicit `Zeroizing<Vec<argon2::Block>>` passed to `Argon2::hash_password_into_with_memory` so the full 64 MiB working buffer is wiped before drop and returned promptly via `mimalloc`.
  - `generate_salt`, `generate_dek`, `generate_bio_kek` backed by OS CSPRNG (`getrandom::fill`).
  - `encrypt` / `decrypt` and `wrap_dek` / `unwrap_dek` using `XChaCha20Poly1305` with fresh random 24-byte nonces per call, outputting self-contained `nonce(24) || ciphertext` blobs and binding AAD.
  - `column_aad(table, record_id, column, schema_version)` and `sync_aad(entity_type, entity_id, schema_version)` helpers matching `docs/ARCHITECTURE.md` §6.
  - 14 TDD unit tests covering round-trip (non-empty and empty), fresh distinct nonces per encryption, tampered ciphertext/nonce, truncated blobs, wrong/swapped-column AAD, wrong key, DEK wrap/unwrap + invalid unwrapped length rejection, default 64 MiB Argon2id determinism & invalid-param rejection, `[REDACTED]` `Debug`, and AAD formatting.
- `docs/ROADMAP.md`: marked Phase 1 `rift-crypto` task `[x]`.

## Decisions & Notes
- Inspecting `argon2 0.6.0` (`src/block.rs`) showed its internal `Blocks::drop` deallocates without calling `zeroize()`, whereas `Block` implements `Zeroize` under the `zeroize` feature. Passing our own `Zeroizing<Vec<Block>>` to `hash_password_into_with_memory` guarantees every byte of the 64 MiB working buffer is wiped on both success and error paths.
- Separate `Kek` and `Dek` newtypes prevent accidentally encrypting vault columns with a `Kek` or wrapping a `Dek` with a `Dek` at compile time.
- Used `getrandom 0.4` directly instead of pulling in `rand`, keeping the dependency tree and binary size lean.

## Verification
- Followed TDD: ran all tests first (RED: 12 failed on unimplemented stubs), then implemented and verified GREEN.
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings; `unwrap_used`/`expect_used` denied in production code).
- `cargo test --workspace`: passed (`17` tests passed, `0` failed — 14 in `rift-crypto`, 2 in `rift-app`, 1 in `rift-core`).
- `cargo build --release`: passed (`riftssh.exe` = `0.89 MiB`).
- GitHub Actions CI (`ubuntu-latest`, `macos-latest`, `windows-latest`, `Cargo Deny`): verified green on PR.

## Next Steps
- Implement Phase 1 `#12` (`rift-vault`: `rusqlite` `bundled`, memory pragmas, `user_version` migrations, create/unlock/lock/change-password flows).

# 2026-12-07 - Fix Nonce Reuse in Schema and Bind Column in AAD

## Goal
Eliminate the XChaCha20-Poly1305 nonce-reuse vulnerability in the `ssh_keys` schema and prevent cross-column ciphertext swapping by prefixing every encrypted blob with its own 24-byte random nonce and binding the column name in AAD (`#2`).

## Changes Made
- `docs/ARCHITECTURE.md` §6 (Key Hierarchy):
  - Specified `nonce(24) || ciphertext` as the single self-contained BLOB format for `encrypted_dek`, all encrypted columns, and BYO-Sync payloads, with a fresh random 24-byte nonce per encryption.
  - Updated AAD format to `table:record_id:column:schema_version` for database columns (and `sync:<entity_type>:<entity_id>:<schema_version>` for BYO-Sync blobs).
  - Documented the mandatory `rift-crypto` unit test invariant (fresh random nonce per encryption, failure on tampered ciphertext / wrong key / mismatched row or column AAD).
- `docs/ARCHITECTURE.md` §7 (SQLite Database Schema):
  - Dropped all separate/shared nonce columns (`vault_meta.dek_nonce`, `ssh_keys.nonce`, `hosts.password_nonce`, `hosts.notes_nonce`, `sync_state.config_nonce`).
  - Annotated every encrypted BLOB column as `XChaCha20-Poly1305: nonce(24) || ciphertext`.
- `docs/ARCHITECTURE.md` §8 (BYO-Sync Protocol):
  - Removed `dek_nonce` from `manifest.json` and aligned `encrypted_dek`, `.riftenc` entity blobs, and `tombstones.riftenc` on `nonce(24) || ciphertext`.

## Decisions & Notes
- Storing `nonce(24) || ciphertext` in a single column makes nonce sharing structurally impossible at the schema level and simplifies both SQLite CRUD and BYO-Sync serialization.
- Binding `column` in AAD (`table:record_id:column:schema_version`) stops an attacker with DB write access from swapping e.g. `private_key_enc` and `passphrase_enc` (or `password_enc` and `notes_enc`) on the same row.
- `rift-crypto` crate implementation and fresh-nonce unit tests are tracked in Phase 1 issue `#11` (which depends on `#10` and `#2`).

## Verification
- Verified zero remaining `*_nonce` or standalone `nonce` column definitions in `docs/ARCHITECTURE.md` §7–§8.
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Continue remaining Phase 0 issues (`#3` biometric wrapped-key design, `#4`/`#6` design decisions, `#5`/`#7` doc cleanups, `#8` CI).

# 2026-12-07 - Biometric Unlock Wrapped-Key Design

## Goal
Resolve the contradiction between `docs/SPEC.md` §1.1 and `docs/ARCHITECTURE.md` §6.5 so biometric unlock never stores the raw DEK in the OS keychain (`#3`).

## Changes Made
- `docs/ARCHITECTURE.md` §4, §6.5, §7:
  - Defined a two-piece biometric unlock design: a random 32-byte biometric wrapping key (`bio_kek`) is stored in the OS keychain (`keyring`) behind native Windows Hello / Touch ID / Polkit verification, and wraps a dedicated copy of the DEK into `vault_meta.biometric_encrypted_dek` (`nonce(24) || ciphertext`, AAD `vault_meta:1:biometric_encrypted_dek:<schema_version>`).
  - Documented disable/cleanup semantics (delete `bio_kek` from OS keychain and set `biometric_encrypted_dek = NULL`).
  - Added nullable `biometric_encrypted_dek BLOB` column to `vault_meta`.
- `docs/SPEC.md` §1.1: aligned biometric unlock wording to match the `bio_kek` + `vault_meta.biometric_encrypted_dek` design explicitly.
- `docs/ROADMAP.md` Phase 6: updated the biometric unlock task description to match.

## Decisions & Notes
- Storing `bio_kek` in the OS keychain and the wrapped DEK in SQLite guarantees that neither store alone exposes the unwrapped DEK, while keeping master-password changes independent from biometric re-enrollment (re-wrapping `encrypted_dek` does not invalidate `biometric_encrypted_dek`).
- Matches the single-blob `nonce(24) || ciphertext` and column-bound AAD rules introduced in `#2`.

## Verification
- Verified no remaining "Unwrapped `DEK` stored in OS Keychain" references across docs.
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Resolve Phase 0 issue `#5` (replace "100% Pure Rust" claim and drop `git2`).

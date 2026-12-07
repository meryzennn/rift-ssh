# 2026-12-07 - Vault Data-at-Rest Policy & Encrypted Snippet Bodies

## Goal
Define clearly which vault fields are encrypted vs. plaintext in local SQLite, encrypt snippet command bodies, harden FTS5 command history, and align "Zero-Knowledge" terminology across docs (`#4`).

## Changes Made
- `docs/ARCHITECTURE.md` §6 & §7:
  - Added **Data-at-Rest Policy & Threat Model** table explicitly separating encrypted secret columns from plaintext local inventory metadata, stating that the local SQLite file protects secrets (not the server list) while **Zero-Knowledge** applies to BYO-Sync (entire entities encrypted end-to-end before upload).
  - Replaced `snippets.command_body` (`TEXT`) with `snippets.command_body_enc` (`BLOB NOT NULL`, `XChaCha20-Poly1305: nonce(24) || ciphertext`, AAD `snippets:<id>:command_body_enc:<schema_version>`), keeping `name`, `folder`, `description`, and `tags_json` plaintext for fast search.
  - Added `command_body_enc` and `biometric_encrypted_dek` to the §6 Record Encryption list.
  - Documented `hosts.extra_cfg_json` as plaintext and noted that startup commands must not contain secrets (use encrypted snippets instead).
  - Hardened `command_history` (FTS5) policy: opt-in (default OFF via `"Save command history"`), skip lines starting with a space (`ignorespace`), redact secret patterns (`-p<password>`, `password=`, `passwd=`, `token=`, `secret=`, `api_key=`, `Authorization: Bearer ...`, AWS `AKIA[0-9A-Z]{16}`) to `[REDACTED]` before insert, cap at 10,000 rows (evict oldest), and expose a `"Clear history"` action (also in Command Palette).
  - Documented why SQLCipher is not adopted now (bundled SQLCipher pulls in OpenSSL, adds binary size and a second unlock KDF) and noted `rusqlite`'s `bundled-sqlcipher` as a future option.
- `docs/SPEC.md` §1.1 & §1.10, `README.md`, `AGENTS.md` §5.1: aligned local-vault vs. Zero-Knowledge BYO-Sync wording, encrypted snippet bodies, and opt-in redacted command history.
- `docs/ROADMAP.md` Phase 5: updated the FTS5 history task with opt-in, `ignorespace`, secret redaction, 10,000-row cap, `"Clear history"`, and an acceptance criterion requiring unit tests for every redaction pattern.

## Decisions & Notes
- Column-level encryption for secrets keeps local host/group/snippet search fast and zero-OpenSSL while closing the highest-risk leaks (snippet command bodies and unredacted FTS5 command history).
- Full-database encryption remains straightforward to offer later via `rusqlite` `bundled-sqlcipher`.

## Verification
- Verified `snippets.command_body` no longer appears in `docs/ARCHITECTURE.md` §7 (`command_body_enc` in place with `nonce(24) || ciphertext`).
- Verified `docs/SPEC.md`, `docs/ARCHITECTURE.md`, `README.md`, `AGENTS.md`, and `docs/ROADMAP.md` consistently distinguish local secret encryption from Zero-Knowledge BYO-Sync.
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Complete Phase 0 issue `#7` (standardize root folder name to `rift-ssh/` and remove unused `flume` reference).

# 2026-12-07 - Replace "100% Pure Rust" Claim and Drop git2

## Goal
Correct inaccurate "100% Pure Rust" wording across repository documentation (given C dependencies such as SQLite, `mimalloc`, and `aws-lc-rs`) and drop `git2` (`libgit2`) from the sync stack in favor of `gix` or the `git` CLI (`#5`).

## Changes Made
- Reworded "100% Pure Rust" / "Pure Rust" claims to "native Rust (no Electron, no WebView, no JS runtime)" across:
  - `README.md`
  - `AGENTS.md`
  - `docs/SPEC.md`
  - `docs/ARCHITECTURE.md` (including acknowledging focused C dependencies such as SQLite, `mimalloc`, and `aws-lc-rs`)
  - `docs/CONTRIBUTING.md`
  - `docs/ROADMAP.md`
- Replaced `git2` with `gix` (or `git` CLI) in `docs/ARCHITECTURE.md` §4 (`BYO-Sync & AI` crate table).
- Updated GitHub repository description to match.

## Decisions & Notes
- The architectural differentiator is zero Electron / zero WebView / zero JS runtime with a single native binary — claiming "100% Pure Rust" was misleading because SQLite, `mimalloc`, and `aws-lc-rs` include C/asm.
- Dropping `git2` removes the heavy `libgit2` / OpenSSL C build surface for Git BYO-Sync, leaving `gix` (Rust-native) or shelling out to `git` CLI as cleaner options.

## Verification
- Verified zero remaining `Pure Rust` or `git2` occurrences outside historical devlogs.
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Lock in the two Phase 0 design decisions (`#4` plaintext vault metadata vs encryption scope, `#6` `rusqlite` vs `sqlx`), then complete `#7` (doc cross-reference cleanup).

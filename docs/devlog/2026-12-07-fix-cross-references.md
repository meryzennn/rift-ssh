# 2026-12-07 - Fix Documentation Cross-Reference Inconsistencies

## Goal
Resolve the remaining documentation cross-reference inconsistencies tracked in `#7` now that the Phase 0 dependency decisions (`#5`, `#6`) have landed.

## Changes Made
- `docs/ARCHITECTURE.md` §2: replaced unused `In-Process Channels (flume / tokio)` with `In-Process Channels (tokio::sync)`.
- `docs/ARCHITECTURE.md` §3: standardized root directory name from `riftssh/` to `rift-ssh/` (matching `README.md` and the `meryzennn/rift-ssh` repository name) and added `rust-toolchain.toml` and `.gitattributes` to the tree.

## Decisions & Notes
- Verified the other checklist items from `#7` are already satisfied on `main`:
  - `AGENTS.md` uses the `docs/` prefix for `docs/SPEC.md`, `docs/ARCHITECTURE.md`, `docs/ROADMAP.md`, `docs/CONTRIBUTING.md`, and `docs/devlog/README.md`.
  - `AGENTS.md` §3.4 enforces the mandatory per-task dev log rule.
  - `git2` and `sqlx` mentions were already removed in `#5` and `#6`.

## Verification
- Verified zero remaining `flume`, `sqlx`, `git2`, or bare `riftssh/` root tree references across active docs (`README.md`, `AGENTS.md`, `.github/`, `docs/*.md`).
- Verified `AGENTS.md` has zero bare `SPEC.md`/`ARCHITECTURE.md`/`ROADMAP.md`/`CONTRIBUTING.md` paths without `docs/`.
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Phase 0 doc/spec prep is complete (`#1`–`#7` closed); next up is Phase 1 `#10` (Cargo workspace initialization) followed immediately by `#8` (GitHub Actions CI matrix).

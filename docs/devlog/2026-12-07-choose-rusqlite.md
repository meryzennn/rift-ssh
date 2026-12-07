# 2026-12-07 - Choose rusqlite Over sqlx for Vault Database

## Goal
Finalize the SQLite crate decision (`#6`): adopt `rusqlite` (`bundled`) over `sqlx` and align architecture, README, and Phase 1 roadmap docs.

## Changes Made
- `docs/ARCHITECTURE.md`:
  - §3: updated `rift-vault` tree description to `SQLite/rusqlite models, user_version migrations, encrypted CRUD, FTS5 history`.
  - §4: replaced `sqlx` in the `Database` row with `rusqlite` (`bundled`), documenting `parking_lot::Mutex` + `tokio::task::spawn_blocking`, `PRAGMA user_version` + `include_str!` migrations, and `bundled-sqlcipher` as a future option.
  - §5.2: documented the single-connection `rusqlite` access model alongside the existing SQLite memory pragmas (`WAL`, `synchronous = NORMAL`, `cache_size = -4000`, `temp_store = FILE`, `mmap_size = 0`).
- `README.md`: updated Architecture Overview `Storage & History` row from `sqlx` to `rusqlite` (`bundled`).
- `docs/ROADMAP.md`: updated Phase 1 `rift-vault` task from `sqlx` migrations to `rusqlite` (`bundled`) with `user_version` migrations (`include_str!`) via `spawn_blocking`.

## Decisions & Notes
- `rusqlite` with `bundled` compiles SQLite directly into the binary with FTS5 already enabled, removing any dependency on a system SQLite library.
- All database access goes through `tokio::task::spawn_blocking` using a single `rusqlite::Connection` behind `parking_lot::Mutex` (single writer, one local file — an async driver adds no concurrency benefit).
- Migrations use `PRAGMA user_version` + SQL files embedded via `include_str!`, requiring zero extra migration crates.
- Dropping `sqlx` eliminates compile-time macro overhead (`DATABASE_URL` / `.sqlx/` offline cache in CI) and cuts a much heavier dependency tree, helping keep the stripped binary under `< 15 MB`.
- `rusqlite` exposes `bundled-sqlcipher` as a clean escape hatch if whole-database encryption is ever opted into in the future.

## Verification
- Verified zero remaining `sqlx` occurrences across active docs (`README.md`, `AGENTS.md`, `.github/`, `docs/*.md`).
- Verified LF line endings (`i/lf w/lf`) for all tracked files via `git ls-files --eol`.

## Next Steps
- Complete Phase 0 issue `#4` (vault data-at-rest plaintext policy & encrypted snippet bodies) and `#7` (doc cross-reference cleanup).

# 2026-12-07 - Pin Rust 1.100.1 Toolchain and Edition 2024

## Goal
Align the repository toolchain configuration and documentation on Rust 1.100.1 and Edition 2024, and document the Windows C++ Build Tools prerequisite for native C dependencies (`#1`).

## Changes Made
- Added `rust-toolchain.toml` pinning `channel = "1.100.1"` with `rustfmt` and `clippy` components.
- Updated `AGENTS.md` §4 from Rust 2021 (MSRV 1.82+) to Rust 2024 (MSRV 1.100+, pinned to `1.100.1` via `rust-toolchain.toml`).
- Updated `README.md` Development & Verification prerequisites to Rust 1.100+ (Edition 2024) and added the Windows Visual Studio Build Tools ("Desktop development with C++") requirement for C dependencies (SQLite, `aws-lc`), plus updated the repository tree.

## Decisions & Notes
- Target crates (`iced` 0.14, `russh` 0.66, `sqlx` 0.9, `gix` 0.91) require newer Rust releases than 1.82; pinning `1.100.1` keeps local builds and CI consistent across Windows, macOS, and Linux.
- No Cargo workspace exists yet (tracked in `#10`), so `cargo` verification gates will activate once `#10` lands.

## Verification
- Verified no remaining `1.82` or `Edition 2021` references across all markdown files.
- Verified LF line endings (`i/lf w/lf`) for all tracked and newly added files via `git ls-files --eol`.

## Next Steps
- Resolve Phase 0 issue `#2` (fix nonce reuse in `ssh_keys` schema and bind column name in AAD).

# 2026-12-07 - Initialize Cargo Workspace, mimalloc, Bounded Tokio & Release Profile

## Goal
Bootstrap the native Rust Cargo workspace (`#10`) with Edition 2024, strict Clippy lints denying `.unwrap()`/`.expect()` in production code, `mimalloc` global allocator, a bounded Tokio runtime (`min(cores, 4)`), shared `RiftError`, and the optimized release build profile.

## Changes Made
- Root `Cargo.toml`:
  - Workspace (`resolver = "3"`, `edition = "2024"`, `rust-version = "1.100"`, `publish = false`) with members `rift-core`, `rift-crypto`, `rift-vault`, `rift-term`, `rift-pty`, `rift-app`.
  - `[workspace.lints.clippy]` denying `unwrap_used` and `expect_used` across all workspace crates (`[lints] workspace = true`).
  - `[profile.release]` with `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.
- `clippy.toml`: enabled `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true` so unit tests can ergonomically use `.unwrap()` while production paths cannot.
- `crates/rift-core`: shared `RiftError` (`thiserror` v2) and `Result<T>` alias with domain variants (`Crypto`, `Vault`, `Term`, `Pty`, `Theme`, `Runtime`, `Io`) + unit test.
- `crates/rift-crypto`, `crates/rift-vault`, `crates/rift-term`, `crates/rift-pty`: minimal workspace library crates re-exporting `rift_core::{Result, RiftError}`.
- `crates/rift-app`: binary crate `riftssh` with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, `mimalloc::MiMalloc` global allocator, bounded multi-thread Tokio runtime (`min(cores, 4)`, fallback `2`), `tracing-subscriber` initialization, and unit tests.
- `docs/ARCHITECTURE.md`: added `rift-core/` and `clippy.toml` to §3 tree, updated §5.3 `[profile.release]` to `lto = "fat"`.
- `docs/ROADMAP.md`: marked Phase 1 Cargo workspace initialization task `[x]`.
- Committed `Cargo.lock` for reproducible binary builds.

## Decisions & Notes
- Placed shared `RiftError` in a tiny `rift-core` leaf crate so every workspace crate (`rift-crypto`, `rift-vault`, `rift-term`, `rift-pty`, `rift-app`) shares one error type without coupling unrelated subsystems.
- Used `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` so release builds open cleanly with no console flash on Windows while debug runs keep terminal logs visible.
- Omitted unused intra-workspace dependencies from skeleton crates (`rift-app`, `rift-vault`) to satisfy Rust 1.100's `cargo::unused_dependencies` lint cleanly; each dependency will be wired in when its subsystem lands (`#11`, `#12`, `#14`, `#15`).

## Verification
- `cargo fmt --all -- --check`: passed (`0` diffs).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed with `0` warnings.
- `cargo test --workspace`: passed (`3` tests passed, `0` failed).
- `cargo build --release`: passed; stripped `riftssh.exe` size is `0.89 MB` (`930,816` bytes, target `< 15 MB`).
- `git ls-files --eol`: `i/lf w/lf` for all tracked files.

## Next Steps
- Implement `#8` (GitHub Actions CI matrix + `cargo-deny` + release binary size reporting) right away now that the Cargo workspace exists.

# 2026-12-07 - GitHub Actions CI Matrix & cargo-deny

## Goal
Add cross-platform GitHub Actions CI (`windows-latest`, `macos-latest`, `ubuntu-latest`) covering formatting, Clippy, tests, release builds, Cargo caching, `cargo-deny` checks, and release binary size reporting (`#8`).

## Changes Made
- Added `.github/workflows/ci.yml`:
  - `check` job matrix across `ubuntu-latest`, `macos-latest`, and `windows-latest` (`fail-fast: false`).
  - Installs the pinned toolchain directly from `rust-toolchain.toml` via `rustup show`.
  - Caches `~/.cargo` and `target/` via `Swatinem/rust-cache@v2`.
  - Runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`, and `cargo build --release --locked`.
  - Reports the stripped release binary size (`MiB` and bytes vs. `< 15 MiB` budget) into `$GITHUB_STEP_SUMMARY`.
  - `deny` job running `EmbarkStudios/cargo-deny-action@v2` (`check advisories licenses bans sources`).
- Added `deny.toml` (v2 format) enforcing SPDX license allow-list, RustSec advisories, wildcard ban, and crates.io-only sources (ignoring unpublished workspace crates via `[licenses.private] ignore = true`).

## Decisions & Notes
- Running `rustup show` in CI installs the exact version and components from `rust-toolchain.toml` without duplicating the Rust version string inside `.github/workflows/ci.yml`.
- Binary size reporting uses POSIX `wc -c` + `awk` under `shell: bash` so all three runners (Ubuntu, macOS, Windows Git Bash) share one code path without `stat` flag differences.

## Verification
- Verified local Cargo gates (`fmt`, `clippy`, `test`, `build --release`) and LF line endings (`i/lf w/lf`).
- Verified live GitHub Actions PR checks pass across all 4 CI jobs (`ubuntu-latest`, `macos-latest`, `windows-latest`, and `Cargo Deny`) before merging PR.

## Next Steps
- Phase 0 (`#1`–`#8`) is now 100% complete! Next up in Phase 1: `#11` (`rift-crypto`) and `#9` (spike measuring `iced` + `alacritty_terminal` + ConPTY against CPU/RAM budgets).

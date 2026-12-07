# 2026-12-07 - Implement `rift-pty` (`portable-pty`, `CancellationToken`, OS Shell Detection)

## Goal
Implement Phase 1 issue `#14`: cross-platform local PTY spawning (`portable-pty`) with clean `CancellationToken` lifecycle teardown and automatic OS shell detection (PowerShell 7, Windows PowerShell, CMD, Git Bash, WSL 2 distros on Windows; `$SHELL` and `/etc/shells` Zsh/Bash/Fish on macOS/Linux).

## Changes Made
- `Cargo.toml`: added workspace dependencies `bytes = "1"`, `portable-pty = "0.9"`, and `tokio-util = "0.7"`.
- `crates/rift-pty/Cargo.toml`: wired `bytes`, `parking_lot`, `portable-pty`, `rift-core`, `tokio`, and `tokio-util`.
- `crates/rift-pty/src/shell.rs`: implemented `ShellKind`, `ShellProfile`, `ShellDetector` trait, `NativeShellDetector`, `detect_shells()`, `default_shell()`, `parse_wsl_distro_list()` (handling UTF-16LE with/without BOM and UTF-8), and `parse_etc_shells()`, with OS-specific detection isolated under `#[cfg(target_os = "windows" | "macos" | "linux")]`.
- `crates/rift-pty/src/session.rs`: implemented `PtyDimensions`, `PtySpawnConfig`, and `PtySession` (`spawn`, `write`, `try_write`, `resize`, `cancel_token`, `close`, and `Drop`) using a reusable 32 KiB reader buffer, bounded async read/write channels (`64` / `128`), `CancellationToken::run_until_cancelled`, and idempotent synchronous/async teardown.
- `crates/rift-pty/src/lib.rs`: exported public API and added 7 TDD unit/integration tests covering UTF-16LE/UTF-8 WSL parsing, `/etc/shells` parsing, native shell detection, zero-dimension rejection, live PTY write/read/resize/DSR-reply/cancellation round-trip, and `Drop`-based cleanup.
- `docs/ROADMAP.md` & `docs/devlog/README.md`: marked the `rift-pty` Phase 1 task complete and indexed this devlog entry.

## Decisions & Notes
- **ConPTY teardown safety:** `PtyResources::teardown()` kills the child process, drops the PTY master (`ClosePseudoConsole` on Windows / master fd on Unix) to immediately unblock the `spawn_blocking` reader, drops the writer handle, and reaps the child — running both from the async cancellation watcher and synchronously from `close()`/`Drop` so runtime shutdown or panics never leave a blocked reader thread behind.
- **Non-blocking `try_write`:** Added `PtySession::try_write` specifically for synchronous terminal emulator callbacks such as answering ConPTY's initial DSR cursor query (`ESC[6n` -> `ESC[1;1R`) without blocking or deadlocking.
- **No console flash on Windows:** `wsl.exe -l -q` runs with `CREATE_NO_WINDOW` (`0x0800_0000`) and parses output only when exit status succeeds.
- **Lean Tokio features:** Used `CancellationToken::run_until_cancelled` instead of `tokio::select!` so release builds do not pull in `tokio/macros`.

## Verification
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`39/39` tests across `rift-app` 10, `rift-core` 1, `rift-crypto` 14, `rift-pty` 7, `rift-vault` 7; live Windows ConPTY round-trip + cancellation completed in `0.15s`).
- `cargo build --release`: passed.
- Dependency license check via `cargo metadata`: all new crates use MIT / Apache-2.0 / BSD-2-Clause, compliant with `deny.toml`.

## Next Steps
- Implement Phase 1 issue `#15`: `rift-term` (`alacritty_terminal` with bounded 5,000-line scrollback, 16 ms coalescing, scrollback search `Ctrl+F`) and native `iced` `TerminalView` widget wired into the unlocked workspace.

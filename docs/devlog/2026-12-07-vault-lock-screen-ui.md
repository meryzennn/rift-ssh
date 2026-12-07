# 2026-12-07 - Native iced Vault Setup, Lock Screen & Idle Auto-Lock UI

## Goal
Build the first native `iced 0.14` (`tiny-skia`) desktop UI in `rift-app` (`#13`): first-run master password setup (strength meter + confirmation), unlock screen with off-thread Argon2id KDF spinner, idle auto-lock (5 min / 15 min / Never) + OS sleep/resume detection, and full keyboard-first navigation.

## Changes Made
- `Cargo.toml` & `crates/rift-app/Cargo.toml`:
  - Added `iced 0.14` (`default-features = false, features = ["tiny-skia", "crisp", "tokio"]`, with Linux-only `x11` & `wayland` target features), `rift-vault`, and `zeroize`.
- `deny.toml`: added permissive license `"BSL-1.0"` used by an `iced` transitive dependency.
- `crates/rift-app/src/main.rs`:
  - Wired `iced::application` with `BoundedTokioExecutor` (single bounded Tokio runtime, max 4 workers, shared between `iced` and `rift-vault` / `rift-crypto`), `mimalloc`, and `window::Settings` (920×620, min 560×440).
- `crates/rift-app/src/app.rs`:
  - `RiftApp` Elm state machine (`Opening`, `Setup`, `Locked`, `Unlocked`) opening `Vault` asynchronously at the platform config directory (`%APPDATA%\RiftSSH\vault.db` on Windows, `~/Library/Application Support/RiftSSH/vault.db` on macOS, `$XDG_CONFIG_HOME/riftssh/vault.db` on Linux, overridable via `RIFTSSH_VAULT_PATH`).
  - All in-memory password text buffers wrapped in `Zeroizing<String>` and cleared immediately on submit, lock, or screen transition; custom `Debug` on `Message` prints `[REDACTED]` for all password inputs.
  - `IdleWatchdog`: 15-second low-frequency check when unlocked (zero polling when locked or when `Never` + `lock_on_sleep = false`), resetting on keyboard/mouse activity (mouse move tracked via static `AtomicU64` with zero Elm messages on hover) and locking on both idle timeout (5 min / 15 min) and OS sleep/resume clock jumps (`>= 35s`).
  - Keyboard-first bindings: auto-focus password input on setup/lock/error, `Enter` advances Setup Password → Confirm → Submit (and submits Unlock directly), `Tab`/`Shift+Tab` focus cycling, and `Ctrl/Cmd+L` instant lock.
- `crates/rift-app/src/views/unlock.rs` & `mod.rs`:
  - Opening loading view, Setup view (live `PasswordStrength` evaluation + confirm validation + Show/Hide toggle + Argon2id spinner), Lock view (lock reason banner + Argon2id spinner + clear error banner), and Unlocked shell (Lock Now, 5m/15m/Never selector, Lock on OS sleep toggle, working Change Master Password panel).
  - 8 new unit tests in `rift-app` covering `PasswordStrength`, setup validation, `AutoLockTimeout`, `IdleWatchdog` (idle timeout, activity reset, OS sleep jump, zero-poll disable), platform vault path resolution, and redacted `Message` `Debug`.
- `docs/ROADMAP.md`: marked Phase 1 Vault Setup & Lock Screen UI task `[x]`.

## Decisions & Notes
- Omitted any speculative `gpu-wgpu` feature from `rift-app/Cargo.toml` so `Cargo.lock` and `cargo-deny --all-features` stay free of ~150 unused GPU crates (`tiny-skia` is our verified default from `#9`).
- Mouse movement resets idle auto-lock via an `AtomicU64` updated directly inside `event::listen_with` returning `None`, preventing Elm message/redraw overhead while hovering.
- Cross-platform OS sleep/resume lock uses monotonic + wall-clock jump detection on the 15s watchdog tick, avoiding unsafe Win32/IOKit/DBus glue while covering S3 suspend and Windows Modern Standby.

## Verification
- Followed TDD: wrote 7 failing unit tests first (RED), implemented UI & watchdog (GREEN).
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`32` passed, `0` failed — 10 in `rift-app`, 7 in `rift-vault`, 14 in `rift-crypto`, 1 in `rift-core`).
- `cargo build --release`: passed (`riftssh.exe` = **5.56 MiB** / `5,829,632` bytes, budget `< 15 MiB`).
- Live `--release` launch verification (Windows 11 Pro, temp `RIFTSSH_VAULT_PATH`):
  - Vault opened & migrated on boot (`vault.db` created cleanly)
  - Idle RSS: **20.96 MiB** (`< 40 MiB` budget) | Private: **14.46 MiB**
  - Idle CPU (6s): **0.065%** (`< 0.5%` budget)
  - OS threads (idle): **15** (single bounded Tokio runtime)
- GitHub Actions CI (`ubuntu-latest`, `macos-latest`, `windows-latest`, `Cargo Deny`): verified green on PR.

## Next Steps
- Implement Phase 1 `#14` (`rift-pty` with OS shell detection) and `#15` (`rift-term` + run-batched `TerminalView` with 16 ms coalescing) so users can open live local terminals inside the unlocked window.

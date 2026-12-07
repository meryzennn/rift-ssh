# AGENTS.md — RiftSSH Agent Engineering Guidelines (Ultra-Low CPU & RAM Edition)

This file defines the operational rules, architectural boundaries, strict CPU/RAM resource budgets, security invariants, and verification gates for **Antigravity CLI** and any AI coding agent working on **RiftSSH**.

---

## 1. Project Mission

**RiftSSH** is a native Rust, local-first, cross-platform (Windows, macOS, Linux) SSH, SFTP, and multi-protocol terminal client designed to deliver feature parity with **Termius Premium** while maintaining **ultra-low CPU and RAM usage** (no Electron, no WebView2, no Chromium, no JavaScript runtime).

Read all accompanying specification documents before writing code:
1. `docs/SPEC.md` — Complete product feature specification and strict resource budgets.
2. `docs/ARCHITECTURE.md` — Native Rust GUI (`iced` + `alacritty_terminal`), crate choices, memory/CPU rules, cryptography, and SQLite schema.
3. `docs/ROADMAP.md` — Phased execution checklist and acceptance criteria.
4. `docs/CONTRIBUTING.md` — Commit conventions, branching strategy, and pre-push checks.
5. `docs/devlog/README.md` — Chronological development log index and entry format.

---

## 2. Non-Negotiable Resource Budgets (CPU & RAM)

Every architectural and implementation decision MUST obey these hard limits:

| Metric | Hard Target |
| :--- | :--- |
| **Idle RAM (unlocked, 1 local/SSH tab)** | **< 40 MB RSS** (single native process) |
| **Active RAM (10 SSH panes + SFTP queue)** | **< 90 MB RSS** |
| **Idle CPU Usage** | **< 0.5% (target 0.0%)** — zero active spin loops |
| **Heavy Log Flood CPU (`cat` / `htop`)** | **< 5% CPU** via 60Hz dirty-frame coalescing |
| **Cold Startup Time** | **< 300 ms** |
| **Stripped Native Binary Size** | **< 15 MB** |

### Mandatory Low-CPU & Low-RAM Coding Rules
1. **Zero WebView / Zero JS Runtime:** The entire app (UI + terminal + node graphs) MUST be built natively in Rust using `iced` (`tiny-skia` default renderer, optional opt-in `wgpu`) and `alacritty_terminal` — no Electron, no WebView2/WebKitGTK, and no JavaScript runtime.
2. **Strictly Event-Driven Rendering:** NEVER run an unconditional 60 FPS tick/subscription loop. Trigger UI repaints ONLY when:
   - Terminal grid cells are marked dirty by incoming PTY/SSH bytes,
   - User keyboard/mouse events occur, or
   - Active transfer/HUD updates arrive while the window is focused.
3. **Pause Work When Unfocused / Minimized:** Stop cursor-blink timers, pause agentless HUD polling, and suspend non-critical UI animations whenever a tab is in the background or the OS window is minimized/unfocused.
4. **Output Coalescing & Frame Pacing:** Never trigger a UI message per incoming TCP/PTY byte packet. Process incoming bytes into `alacritty_terminal::Term` inside the session worker, set an `AtomicBool` dirty flag, and emit at most one redraw notification per 16 ms (~60Hz cap).
5. **Bounded Buffers Everywhere:**
   - Default terminal scrollback MUST be capped (e.g., `5_000` lines, configurable) and freed immediately when a pane/tab closes.
   - SFTP uploads, downloads, and Remote↔Remote transfers MUST stream using fixed-size reusable chunk buffers (`64 KB – 256 KB`), never buffering whole files in RAM.
   - SQLite MUST enforce `PRAGMA cache_size = -4000;` (4 MB cap) and lazy-load encrypted notes/keys on demand.
6. **Single Bounded Tokio Thread Pool:** Initialize one Tokio runtime with `worker_threads(std::thread::available_parallelism().map(|n| n.get().min(4)).unwrap_or(2))` and pass it to `iced` via a custom `iced::Executor` (`BoundedTokioExecutor`) so RiftSSH never spawns a second unbounded runtime or 16–32 idle worker threads on high-core CPUs.
7. **Immediate KDF Memory Release:** Argon2id temporarily allocates ~64 MiB during master password unlock. Execute it inside `tokio::task::spawn_blocking`, zeroize and drop the buffer immediately upon deriving the KEK, and use `mimalloc` as the global allocator so freed pages return promptly to the OS.

---

## 3. Agent Execution Protocol

1. **Phase-by-Phase Execution:** Follow `docs/ROADMAP.md` sequentially unless explicitly instructed otherwise. Do not start Phase 5/6 features while Phase 1/2 fundamentals are incomplete or untested.
2. **Small, Verifiable Increments:** Implement one small, testable slice at a time and run verification gates immediately.
3. **Update Progress:** Mark `[x]` in `docs/ROADMAP.md` only after code compiles cleanly, tests pass, and resource behavior is verified.
4. **Dev Log for Every Task:** For every task worked on, write a concise dev log entry in `docs/devlog/YYYY-MM-DD-<short-slug>.md` and add it to the index in `docs/devlog/README.md`. Record what was worked on, key changes/decisions, verification results, and next steps.
5. **No Stubbing Security:** Never substitute real encryption with Base64, plaintext storage, hardcoded keys, or `TODO` placeholders.
6. **Cross-Platform Isolation:** Isolate all OS-specific code (ConPTY vs Unix PTY, OpenSSH Named Pipe vs Unix socket, Windows Hello / Touch ID / Secret Service, COM vs `/dev/tty*`) behind clean Rust traits with `#[cfg(target_os = "...")]` implementations for `windows`, `macos`, and `linux`.

---

## 4. Rust Coding Standards

- **Edition:** Rust 2024 (MSRV 1.100+, pinned to `1.100.1` via `rust-toolchain.toml`)
- **No `.unwrap()` or `.expect()` in production code paths.** Use `thiserror` domain errors (`RiftError`) and propagate with `?`. `.unwrap()` is allowed only in unit tests.
- **Minimize Allocations on Hot Paths:** Avoid cloning `String` or `Vec<u8>` inside terminal parsing, rendering, or SSH read loops. Reuse buffers (`bytes::BytesMut`) and use `Arc<str>` / `SmallVec` where appropriate.
- **Clean Task Cancellation:** Every spawned `tokio::task` (SSH reader, PTY reader, port forwarder, SFTP worker, HUD poller) MUST accept a `tokio_util::sync::CancellationToken` and exit cleanly when a session closes.
- **Keyboard-First UX:** Every primary workflow (connect host, split pane, switch tab, Command Palette `Ctrl/Cmd+K`, toggle broadcast) must work seamlessly without a mouse.
- **Formatting & Linting:** All code must pass `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.

---

## 5. Non-Negotiable Security Invariants

1. **Secret Encryption & Zero-Knowledge BYO-Sync:** Plaintext passwords, private keys, passphrases, secret notes, snippet command bodies (`command_body_enc`), and sync credentials MUST NEVER be written unencrypted to SQLite, logs, crash dumps, or sync remotes. Local SQLite stores host inventory metadata in plaintext (see `docs/ARCHITECTURE.md` §6 Data-at-Rest Policy); BYO-Sync MUST encrypt entire entity payloads end-to-end before leaving the device.
2. **Memory Hygiene:** Wrap all secret buffers (master key, KEK, DEK, private key material, passwords) in `zeroize::Zeroizing<T>` so sensitive bytes are wiped on drop.
3. **Log Redaction:** Never log credentials, passphrases, tokens, or decrypted vault payloads via `tracing`. Implement custom `Debug` (printing `[REDACTED]`) on all credential structs.
4. **Host Key Verification:** Enforce strict TOFU (*Trust On First Use*) and `known_hosts` SHA-256 fingerprint verification. Any host key mismatch MUST block connection and show an explicit MITM alert dialog.
5. **Production Safety Guardrails:** Hosts tagged `production` MUST display a high-visibility badge and require confirmation before bulk snippet execution or broadcast input.

---

## 6. Mandatory Verification Gates

Run all checks before finishing any task or committing changes:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

For UI/session/SFTP changes, also verify that idle CPU stays `< 0.5%` and idle RAM stays `< 40 MB` in release mode.

---

## 7. Git & Commit Discipline

Follow the Conventional Commits rules in `docs/CONTRIBUTING.md` (e.g., `perf(term): coalesce dirty cell redraws to 60hz cap`). Never commit `.env` files, real private keys, SQLite database files (`*.db`), or build artifacts.

**Line endings:** `.gitattributes` forces LF for every text file (`* text=auto eol=lf`). When adding a file type that needs CRLF (e.g. `.bat`, `.cmd`), add a rule for it in the same change, such as `*.bat text eol=crlf`.

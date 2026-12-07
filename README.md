# RiftSSH

**A native Rust, local-first SSH, SFTP, and multi-protocol terminal client (no Electron, no WebView, no JS runtime) engineered for ultra-low CPU and RAM usage.**

RiftSSH targets feature parity with Termius Premium without Electron, WebView2, Chromium, or a JavaScript runtime. It runs as a single native binary across Windows, macOS, and Linux, using `iced` (`tiny-skia` default renderer with optional opt-in `wgpu`) and `alacritty_terminal` for event-driven rendering, an encrypted local vault, and Zero-Knowledge Bring Your Own Sync (BYO-Sync).

> **Project Status:** Specification and technical architecture are finalized; Phase 1 implementation (Cargo workspace, encrypted vault, and native local terminal) is next. See [docs/ROADMAP.md](docs/ROADMAP.md) and [docs/devlog/](docs/devlog/README.md) for current progress.

---

## Design Resource Budgets

Every crate and UI decision is bound by strict release-build resource targets:

| Metric | Target |
| :--- | :--- |
| Idle RAM (unlocked, single native process) | `< 40 MB RSS` |
| Active RAM (10 SSH panes + SFTP transfer queue) | `< 90 MB RSS` |
| Idle CPU usage | `< 0.5%` (target `0.0%`, zero spin loops) |
| Heavy log flood CPU (`cat` / `htop`) | `< 5% CPU` (16 ms / 60Hz dirty-frame coalescing) |
| Cold startup time | `< 300 ms` |
| Stripped native binary size | `< 15 MB` |
| Keystroke-to-render latency | `< 10 ms` |

---

## Planned Feature Highlights

- **Encrypted Local Vault & Zero-Knowledge BYO-Sync:** Local SQLite vault where secrets (passwords, private keys, passphrases, notes, snippet bodies, sync credentials) are encrypted at rest (`Argon2id` KDF with immediate memory release + `XChaCha20-Poly1305` AEAD + `zeroize`) while host inventory metadata is stored in plaintext locally; idle auto-lock, native biometrics (Windows Hello, macOS Touch ID, Linux Secret Service/Polkit), and Zero-Knowledge BYO-Sync (every entity encrypted in full before upload) over Private Git, S3/R2/MinIO, WebDAV, or local/cloud folders.
- **Native Rust Terminal:** `alacritty_terminal` rendered directly on `iced` (`tiny-skia` default for `< 40 MB` RAM & instant cold start; optional `wgpu` feature), TrueColor, Nerd Font glyphs, bounded scrollback (default 5,000 lines), regex search (`Ctrl/Cmd+F`), recursive horizontal/vertical split panes, broadcast input with `PROD` guardrails, and streaming asciinema v2 (`.cast`) recording.
- **Native Async SSH Engine (`russh`):** Password, Public Key (`Ed25519`, `ECDSA`, `RSA`), Passphrase, Keyboard-Interactive (2FA/PAM), Certificates, FIDO2/YubiKey, OS SSH Agent integration/forwarding, multi-hop `ProxyJump` chaining, strict TOFU `known_hosts` verification with blocking MITM alerts, and auto-reconnect.
- **Dual-Pane Streaming SFTP:** Local-to-Remote and Remote-to-Remote transfers using fixed 64-256 KB reusable chunk buffers (constant RAM for multi-GB files), concurrent queue controls, visual `chmod` editor, and Live Remote Editing via OS-native file watching (`notify`).
- **Visual Port Forwarding:** Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`) tunnels visualized on a native `iced::widget::Canvas` node-and-edge graph with live atomic RX/TX counters.
- **Snippets & Multi-Host Execution:** Folder-organized snippets with `{{var:default}}` templates and parallel execution across selected hosts or tags.
- **Multi-Protocol Support:** Local PTY (PowerShell 7, Windows PowerShell, CMD, Git Bash, WSL 2, Zsh, Bash, Fish), Serial Console (COM / `/dev/ttyUSB*` / `/dev/cu.*`), Telnet (with unencrypted warning banner), and optional Mosh integration.
- **Power-Aware Agentless HUD:** Collapsible live CPU/RAM/Swap/Disk/Net/Uptime bar over SSH that pauses automatically when unfocused or minimized.
- **Themes & Appearance:** Bundled themes (Rift Dark/Light, Dracula, Nord, Solarized, Gruvbox, Catppuccin, Tokyo Night, Kanagawa) that recolor both the app and the terminal, Light/Dark/Follow-System mode, per-host themes, Alacritty TOML and iTerm2 `.itermcolors` import, and font/cursor controls.
- **Fast Discovery & Keyboard-First UX:** Sub-5 ms Command Palette (`Ctrl/Cmd+K` via `nucleo-matcher`), opt-in (default OFF) redacted SQLite FTS5 command history (10,000-row cap), on-demand importers (`~/.ssh/config`, PuTTY, Tailscale, Docker, AWS EC2, DigitalOcean), and optional on-demand AI Command Helper (`Ctrl/Cmd+I` via BYOK or local Ollama).

---

## Architecture Overview

| Layer | Technology |
| :--- | :--- |
| Native GUI & Canvas | `iced` (`tiny-skia` default + optional opt-in `wgpu` feature) |
| Global Allocator | `mimalloc` (prompt OS page return after Argon2id unlock) |
| Terminal Emulation | `alacritty_terminal`, `vte` |
| Async Runtime | `tokio` (bounded to max 4 worker threads), `tokio-util` (`CancellationToken`) |
| SSH & SFTP | `russh`, `russh-sftp`, `ssh-key` |
| Local & Serial I/O | `portable-pty`, `serialport` |
| Storage & History | `rusqlite` (`bundled`, SQLite WAL, `cache_size = -4000`, `mmap_size = 0`, FTS5, `user_version` migrations) |
| Cryptography | `argon2`, `chacha20poly1305`, `zeroize`, `sha2`, `keyring` |
| Fuzzy Search | `nucleo-matcher` |

For the full crate layout, rendering pipeline, key hierarchy, and SQLite schema, read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Roadmap

RiftSSH is built sequentially across six phases (tracked in [docs/ROADMAP.md](docs/ROADMAP.md)):

1. **Phase 1:** Native Rust workspace, encrypted local vault, unlock screen, and native local terminal.
2. **Phase 2:** Core SSH engine, Host/Group CRUD, SSH Key Manager, OS Agent, Split Panes, Command Palette, `.cast` recorder.
3. **Phase 3:** Dual-Pane Streaming SFTP Manager & Live Remote Editing.
4. **Phase 4:** Multi-hop Jump Hosts, Visual Port Forwarding Canvas, Snippets, and Broadcast Input.
5. **Phase 5:** Serial/Telnet/Mosh, Power-Aware Live HUD, Auto-Importers, and FTS5 History.
6. **Phase 6:** BYO-Sync, Biometrics, FIDO2, AI Command Helper, Cloud Importers, and Cross-OS Installers.

---

## Repository Structure

```text
rift-ssh/
├── README.md                  # Project overview
├── AGENTS.md                  # Engineering guidelines, resource budgets & security invariants
├── rust-toolchain.toml        # Pinned Rust 1.100.1 toolchain (rustfmt, clippy)
├── .gitattributes
├── .gitignore
├── .github/
│   └── PULL_REQUEST_TEMPLATE.md
└── docs/
    ├── SPEC.md                # Full product specification
    ├── ARCHITECTURE.md        # Native Rust technical architecture & SQLite schema
    ├── ROADMAP.md             # Phased execution plan & acceptance criteria
    ├── CONTRIBUTING.md        # Commit conventions, branching & pre-push checks
    └── devlog/                # Per-task development logs
        └── README.md
```

---

## Development & Verification

Prerequisites:
- **Rust 1.100+** (Edition 2024; pinned to `1.100.1` via [`rust-toolchain.toml`](rust-toolchain.toml))
- **Windows:** Visual Studio Build Tools with the **"Desktop development with C++"** workload (required for native C dependencies such as SQLite and `aws-lc`)

Once the Cargo workspace is initialized in Phase 1, every change must pass:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

---

## Documentation & Contributing

- [Product Specification](docs/SPEC.md)
- [Technical Architecture](docs/ARCHITECTURE.md)
- [Execution Roadmap](docs/ROADMAP.md)
- [Development Logs](docs/devlog/README.md)
- [Contributing Guide](docs/CONTRIBUTING.md)
- [Agent Engineering Guidelines](AGENTS.md)

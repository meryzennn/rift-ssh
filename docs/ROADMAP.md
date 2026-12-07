# ROADMAP.md — RiftSSH Phased Execution Plan (Ultra-Low CPU & RAM)

Execute phases sequentially. Do not advance to the next phase until every acceptance criterion—including CPU and RAM budgets—is verified.

---

## Phase 1: Native Rust Foundation, Encrypted Vault & Native Local Terminal

**Goal:** Single-binary native Rust desktop app (`iced` + `alacritty_terminal`, no Electron/WebView/JS runtime) with encrypted local vault, unlock flow, and ultra-low CPU/RAM local terminal.

### Tasks
- [x] Initialize Cargo workspace (`rift-crypto`, `rift-vault`, `rift-term`, `rift-pty`, `rift-app`), configure `mimalloc` global allocator, bounded Tokio runtime (max 4 workers), and release build profile.
- [x] Implement `rift-crypto`: Argon2id KDF (ephemeral blocking allocation + zeroize), XChaCha20-Poly1305 AEAD with AAD, and `Zeroizing` wrappers + unit tests.
- [x] Implement `rift-vault`: `rusqlite` (`bundled`) with `user_version` migrations (`include_str!`), strict memory pragmas (`cache_size = -4000`, `mmap_size = 0`, `WAL`), single `Connection` behind `parking_lot::Mutex` via `spawn_blocking`, and create/unlock/lock/change-password flows.
- [x] Build native `iced` Vault Setup & Lock Screen UI with idle auto-lock timer.
- [x] Implement `rift-pty` (`portable-pty`) with auto OS shell detection (PowerShell 7, Windows PowerShell, WSL2 distros on Windows; Zsh/Bash/Fish on macOS/Linux).
- [ ] Implement `rift-term` (`alacritty_terminal` with bounded 5,000-line scrollback) and custom `iced` `TerminalView` widget with 16ms dirty-frame coalescing, TrueColor, Nerd Font rendering, and scrollback search (`Ctrl+F`).
- [ ] Implement Window Focus/Minimize Power Manager (stops cursor blink & background redraws when unfocused) + basic sidebar and tab bar.
- [ ] Implement Theme System (`docs/ARCHITECTURE.md` §10): theme TOML model + parser, bundled themes, Light/Dark/System mode, `config.toml`, and Appearance settings (theme gallery with live preview, font family/size/line height, cursor style & blink).

### Acceptance Criteria
- Release binary cold-starts in `< 300 ms`, idles at **< 40 MB RAM** and **< 0.5% CPU** (0.0% at rest).
- Heavy output test (`yes` / large file `cat`) stays smooth without spiking UI thread CPU above 5%.
- `cargo fmt`, `cargo clippy -- -D warnings`, and `cargo test --workspace` pass cleanly.
- Every bundled theme parses in a unit test; switching theme repaints visible panes once and adds no idle CPU.

---

## Phase 2: Core SSH Engine, Split Panes, Key Manager & Command Palette

**Goal:** Full native async SSHv2 connectivity, native binary-tree split panes, host management, and sub-5ms Command Palette.

### Tasks
- [ ] Implement `rift-ssh` using `russh`:
  - Password, Public Key (`Ed25519`, `ECDSA`, `RSA`), Passphrase, and Keyboard-Interactive auth.
  - Strict TOFU host key verification and `known_hosts` management with blocking MITM alert dialog.
  - Configurable KeepAlive and automatic/one-click reconnect.
- [ ] Build Host & Group CRUD views: nested folders, color tags, encrypted Markdown notes, Environment Badges (`PROD`, `STAGING`, `DEV`, `LAB`).
- [ ] Build SSH Key Manager view: generate Ed25519/ECDSA/RSA keys, import keys, copy public key, and one-click deploy public key (`authorized_keys`).
- [ ] Implement OS SSH Agent support (Windows OpenSSH Named Pipe + Unix `SSH_AUTH_SOCK`) and Agent Forwarding toggle.
- [ ] Implement native recursive horizontal/vertical **Split Panes** layout with drag-to-resize and keyboard navigation.
- [ ] Implement Global **Command Palette (`Ctrl+K` / `Cmd+K`)** backed by `nucleo-matcher` for instant fuzzy host launching and actions.
- [ ] Add streaming `.cast` (asciinema v2) session recorder directly to disk.
- [ ] Add per-host/group theme override (`hosts.theme_override`), custom theme import (TOML/Alacritty + iTerm2 `.itermcolors`), and `Theme: …` actions in the Command Palette.

### Acceptance Criteria
- 10 concurrent SSH panes remain under **< 90 MB RAM** and **< 1% CPU** at rest.
- Changing a test server's host key blocks authentication with a clear MITM warning.
- Closing any split pane immediately cancels its Tokio tasks and reclaims terminal scrollback memory.

---

## Phase 3: Dual-Pane SFTP Manager & Live Remote Editing

**Goal:** Constant-memory streaming SFTP file manager matching Termius SFTP capabilities.

### Tasks
- [ ] Implement `rift-sftp` over `russh-sftp`: directory listing, stat, mkdir, rename, recursive delete, symlink inspection, and `chmod`.
- [ ] Build asynchronous **Streaming Transfer Queue** using fixed 128 KB reusable chunk buffers (constant RAM for multi-GB transfers) with concurrent worker limit (default 3), speed/ETA, pause/resume, cancel, and overwrite/skip/rename prompts.
- [ ] Support **Remote ↔ Remote** chunked streaming transfers without buffering entire files in memory or disk.
- [ ] Build native Dual-Pane SFTP view with drag-and-drop, hidden files toggle, breadcrumb bar, and visual `chmod` permission matrix.
- [ ] Implement **Live Remote Editing**: download remote file to secure temp path, open in configured external editor, watch via OS-native `notify` events, auto-upload on save, and clean up temp files on close.

### Acceptance Criteria
- Transferring a 1+ GB file keeps process RAM flat (< 5 MB delta) and UI completely responsive.
- Editing a remote config file in VS Code/Neovim auto-syncs cleanly back to the server upon save.

---

## Phase 4: Visual Port Forwarding, Jump Hosts, Snippets & Broadcast

**Goal:** Power-user tunneling, bastion chaining, and multi-server productivity with zero WebView overhead.

### Tasks
- [ ] Implement multi-hop **Jump Host (`ProxyJump`)** TCP channel chaining in `rift-ssh` (arbitrary bastion depth).
- [ ] Implement Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`) port forwarding engine in `rift-ssh` with atomic RX/TX byte counters and auto-reconnect.
- [ ] Build native **Visual Port Forwarding Canvas** using `iced::widget::Canvas` rendering interactive `Localhost -> Bastion -> Target -> Destination` node diagrams with one-click toggles.
- [ ] Build **Snippets Library**: folder organization, `{{variable:default}}` template parser with inline prompt dialog, and quick execution.
- [ ] Implement **Multi-Host Snippet Execution** runner with parallel execution, per-host stdout/stderr output, and exit status codes.
- [ ] Implement **Broadcast Input** across selected or all split panes with prominent safety banner and confirmation guardrail for `PROD`-badged hosts.

### Acceptance Criteria
- Multi-hop SSH (`Local -> Bastion -> Private Node`) works seamlessly for terminal, SFTP, and tunnels.
- Local, Remote, and SOCKS5 tunnels forward traffic reliably and auto-recover after network drops.
- Visual Tunnel Canvas uses 0% CPU when tunnel state is idle.

---

## Phase 5: Multi-Protocol, Power-Aware Live HUD & Auto-Import

**Goal:** Expand protocol support and infrastructure discovery without adding background CPU drain.

### Tasks
- [ ] Implement **Serial Console** in `rift-pty` (`serialport`: COM/tty discovery, baud rate, data/stop bits, parity, flow control).
- [ ] Implement **Telnet** client with unencrypted warning banner and optional **Mosh** external client runner.
- [ ] Implement `rift-hud`: power-aware agentless telemetry poller (5s default interval, **auto-paused** when tab unfocused/minimized) parsing Linux `/proc` + macOS/BSD fallback for CPU, RAM, Swap, Disk, Load, Uptime, and Net I/O.
- [ ] Implement `rift-import` (strictly on-demand, zero background polling):
  - `~/.ssh/config` importer (`Include`, `IdentityFile`, `ProxyJump`, `LocalForward`).
  - PuTTY session importer.
  - **Tailscale** node discovery (`tailscale status --json`).
  - **Docker** container discovery (`docker ps`) with one-click `docker exec -it` attach.
- [ ] Implement SQLite FTS5 command history indexing and inline autocomplete suggestions: opt-in (default OFF via `"Save command history"`), skip leading-space lines (`ignorespace`), redact secret patterns (`-p<password>`, `password=`, `passwd=`, `token=`, `secret=`, `api_key=`, `Authorization: Bearer ...`, AWS `AKIA[0-9A-Z]{16}` -> `[REDACTED]`) before saving, cap at 10,000 rows (evict oldest), and add a `"Clear history"` action (also in Command Palette).

### Acceptance Criteria
- HUD polling drops to 0 packets/sec and 0% CPU when tab is in background or window is minimized.
- Importing `~/.ssh/config` preserves aliases, keys, ports, and jump hosts idempotently without duplicates.
- Unit tests verify secret redaction for every pattern, leading-space skipping, and 10,000-row eviction in `command_history`.

---

## Phase 6: BYO-Sync, Biometrics, AI Helper & Cross-OS Packaging

**Goal:** Multi-device encrypted sync, OS biometrics, optional AI assistant, and lean cross-OS installers.

### Tasks
- [ ] Implement `rift-sync` engine with per-entity XChaCha20-Poly1305 blobs, LWW merge + tombstone resolution:
  - Private Git repository provider
  - S3 / Cloudflare R2 / MinIO provider
  - WebDAV provider
  - Local / Cloud-synced folder provider
- [ ] Integrate native **Biometric Unlock** (Windows Hello, macOS Touch ID, Linux Secret Service/Polkit) storing a random biometric wrapping key (`bio_kek`) in the OS keychain to unwrap `vault_meta.biometric_encrypted_dek`.
- [ ] Implement FIDO2 / YubiKey hardware SSH key support (`sk-ssh-ed25519` / `sk-ecdsa`).
- [ ] Implement `rift-ai` (**AI Command Helper**, `Ctrl+I`): on-demand HTTP client (`reqwest` + `rustls-tls`) for BYOK (OpenAI, Anthropic, Gemini) and local **Ollama**, with command explanation preview (zero idle RAM overhead).
- [ ] Optional on-demand cloud inventory importers (AWS EC2 & DigitalOcean droplets).
- [ ] Set up GitHub Actions CI/CD matrix building lean stripped installers for Windows (`.msi`/portable `.exe`), macOS (`.dmg` Universal), and Linux (`.AppImage`, `.deb`, `.rpm`).

### Acceptance Criteria
- Synced vault across Windows and Linux decrypts cleanly, handles simultaneous edits to different hosts without conflict, and never leaks plaintext.
- Release installers stay under **15 MB**, with final benchmark confirming **< 40 MB idle RAM** and **< 0.5% idle CPU** across Windows, macOS, and Linux.

# SPEC.md — RiftSSH Product Specification (Ultra-Low CPU & RAM Edition)

**Product Name:** RiftSSH  
**Category:** Native Rust Cross-Platform SSH, SFTP & Multi-Protocol Terminal Client (No Electron / No WebView / No JS Runtime)  
**Target Platforms:** Windows 10/11 (x64/ARM64), macOS 13+ (Apple Silicon & Intel), Linux (x64/ARM64 — AppImage, DEB, RPM, Arch)  
**Core Positioning:** Full feature parity with **Termius Premium**, engineered natively in **Rust** (no Electron, no WebView2, no JavaScript runtime) for ultra-low CPU usage (<0.5% idle), tiny memory footprint (<40 MB RAM idle), instant startup (<300 ms), strict local-first privacy, and free **Bring Your Own Sync (BYO-Sync)**.

---

## 1. Feature Matrix (Termius Premium Parity)

### 1.1 Encrypted Local Vault & Zero-Knowledge BYO-Sync
- **Master Password Vault:** Local SQLite vault where **secrets are encrypted at rest** (passwords, private keys, key passphrases, server notes, snippet command bodies, and sync provider credentials), while **host inventory metadata is stored in plaintext locally** (labels, hostnames, ports, usernames, groups, tags, port-forwarding rules, and public key metadata; see `docs/ARCHITECTURE.md` §6 for the full threat model).
- **Cryptography:** Key derivation via `Argon2id` (memory immediately reclaimed post-unlock); record & blob encryption via `XChaCha20-Poly1305` (AEAD, `nonce(24) || ciphertext` with column-bound AAD).
- **Auto-Lock & Biometrics:**
  - Configurable idle timeout (e.g., 5 min, 15 min, on system sleep/lock).
  - Native biometric unlock via **Windows Hello**, **macOS Touch ID**, and **Linux Secret Service / Polkit**: stores a random biometric wrapping key in the OS secure keychain to unwrap a dedicated wrapped copy of the DEK in `vault_meta` (the raw DEK is never stored in the OS keychain).
- **Zero-Knowledge Bring Your Own Sync (BYO-Sync):**
  - End-to-end encrypted synchronization across Windows, macOS, and Linux with zero vendor cloud lock-in: every entity (including host inventory metadata and secrets) is encrypted in full before leaving the device, so the sync remote never sees plaintext metadata or credentials.
  - Supported sync backends:
    1. **Private Git Repository** (GitHub, GitLab, Gitea, self-hosted via SSH/PAT)
    2. **S3-Compatible Object Storage** (AWS S3, Cloudflare R2, MinIO, Backblaze B2)
    3. **WebDAV** (Nextcloud, ownCloud)
    4. **Local / Cloud-Synced Folder** (Syncthing, Dropbox, iCloud Drive, OneDrive)
  - Conflict resolution via per-entity logical timestamps + tombstones for safe deletion sync.

### 1.2 Native Terminal Engine & Workspace
- **Native Rust Terminal (`alacritty_terminal` + `iced`):**
  - Native event-driven rendering via `iced`'s `tiny-skia` renderer by default (meeting the `< 40 MB` idle RAM and `< 300 ms` cold-start budgets without GPU driver bloat), with an optional opt-in `wgpu` (DX12 / Metal / Vulkan) build feature.
  - **Event-Driven Rendering:** 0% CPU when idle; dirty-cell damage tracking with 60Hz frame-pacing cap during high-throughput output.
  - Full TrueColor (24-bit), Unicode/emoji, Nerd Font glyph rendering, and bounded ring-buffer scrollback (default 5,000 lines, configurable).
- **Tabs & Flexible Split Panes:**
  - Unlimited horizontal and vertical splits within any tab via native binary-tree pane layout.
  - Drag-to-resize split dividers and full keyboard pane navigation.
- **Broadcast Input (Multi-Exec):**
  - Toggle broadcast mode to mirror keystrokes simultaneously across all panes in the active tab or a chosen subset.
  - High-contrast visual border and banner whenever broadcast mode is active.
- **Terminal Productivity:**
  - Instant regex/case-sensitive scrollback search (`Ctrl/Cmd+F`).
  - Clickable URLs and file paths (`Ctrl/Cmd+Click`).
  - Bundled themes, custom theme import, per-host themes, and font controls (see **1.11 Themes & Appearance**).
  - **Session Recording & Replay:** Stream directly to disk in standard **asciinema v2 (`.cast`)** format with minimal memory overhead.

### 1.3 SSH Engine & Authentication
- **Native Async SSH (`russh`):**
  - Authentication methods: Password, Public Key (`Ed25519`, `ECDSA`, `RSA`), Passphrase-protected keys, Keyboard-Interactive (2FA/PAM), SSH Certificates, and **FIDO2 / YubiKey** (`sk-ssh-ed25519`, `sk-ecdsa`).
  - **SSH Agent Integration:** Authenticate and forward via local OS SSH agents (Windows OpenSSH Named Pipe, Pageant, macOS/Linux `SSH_AUTH_SOCK`).
- **Jump Host / Bastion Chaining:**
  - Multi-hop `ProxyJump` support (`Local -> Bastion A -> Bastion B -> Target`) configurable visually per host.
- **Connection Resilience:**
  - Configurable TCP KeepAlive / SSH ServerAliveInterval.
  - Automatic or one-click reconnect after transient network drops.
- **Host Key Security:**
  - Built-in `known_hosts` manager with SHA-256 fingerprint inspection, TOFU verification dialog, and blocking MITM mismatch alerts.

### 1.4 Dual-Pane SFTP Manager
- **Dual-Pane Explorer:**
  - **Local ↔ Remote** and **Remote ↔ Remote** file browsing and transfers.
  - Drag-and-drop between panes or from OS file explorers (Explorer/Finder/Nautilus).
- **Zero-Bloat Streaming Transfer Queue:**
  - Concurrent transfers streamed in fixed 64–256 KB reusable chunk buffers (constant RAM even for multi-GB files).
  - Live speed (MB/s), ETA, progress bar, pause/resume, retry, cancel, and conflict handling (Overwrite, Skip, Rename, Apply to All).
- **Live Remote Editing:**
  - Open any remote file in the user's preferred local editor (VS Code, Neovim, Zed, Notepad++).
  - Lightweight OS-native file watcher (`notify`) detects saves and auto-uploads changes back to the remote server.
- **File Operations:**
  - Create/rename/delete files & directories, inspect symlinks, toggle hidden dotfiles, copy remote path, and visual `chmod` (numeric + `rwx` matrix) editor.

### 1.5 Visual Port Forwarding (Tunneling)
- **Supported Tunnel Types:**
  - **Local Port Forwarding (`-L`)** — Expose remote service on local port.
  - **Remote Port Forwarding (`-R`)** — Expose local service on remote server port.
  - **Dynamic Forwarding (`-D`)** — Local SOCKS5 proxy through SSH host.
- **Native Visual Topology Canvas:**
  - Interactive node-and-edge flow diagram rendered natively on `iced::widget::Canvas` (zero DOM/JS overhead) showing `Localhost -> Jump Host -> Target Host -> Destination Service` with live state indicators.
- **Tunnel Management:**
  - One-click start/stop toggle, standalone reusable profiles, auto-start on launch/connect, auto-reconnect, and live RX/TX atomic byte counters.

### 1.6 Snippets & Multi-Host Automation
- **Snippet Library:**
  - Folder & tag organization with Mustache-style dynamic variables (e.g., `docker logs -f --tail {{lines:100}} {{container}}`).
- **Multi-Host Execution:**
  - Execute a snippet across multiple selected hosts or an entire tag/group concurrently, displaying per-host stdout/stderr output, exit codes, and duration.

### 1.7 Multi-Protocol Support
- **Local Terminal:**
  - Auto-detect installed OS shells: PowerShell 7, Windows PowerShell, CMD, Git Bash, **WSL 2 distros** (Windows); Zsh, Bash, Fish (macOS/Linux).
- **Serial Console:**
  - Auto-enumerate COM / `/dev/ttyUSB*` / `/dev/cu.*` devices with configurable baud rate, data bits, stop bits, parity, and flow control.
- **Telnet:** Legacy appliance support with clear unencrypted-protocol warning badge.
- **Mosh (Mobile Shell):** Optional integration when `mosh-client` is installed on the system for roaming connections.

### 1.8 Live Host Monitoring HUD (Agentless & Power-Aware)
- Collapsible, ultra-light status bar pinned to active SSH panes displaying CPU %, Load Average, RAM/Swap, Disk %, Net RX/TX, and Uptime without installing any server agent.
- **Low-CPU Guarantee:** Default polling interval 5 seconds (configurable), using a single persistent lightweight SSH exec session; **automatically pauses** when the tab is unfocused or window is minimized.

### 1.9 Auto-Import & Infrastructure Discovery
- **One-Click Importers:**
  - OpenSSH `~/.ssh/config` (`Include`, `IdentityFile`, `ProxyJump`, `LocalForward`).
  - PuTTY sessions (Windows Registry / `.reg`).
- **On-Demand Discovery (No Background Polling Loops):**
  - **Tailscale:** Run `tailscale status --json` on demand to list mesh nodes, MagicDNS names, IPs, and online status.
  - **Docker:** Query running local/remote containers on demand and open `docker exec -it <container> sh` in a pane.
  - **Cloud Sync Connectors (Phase 6):** On-demand read-only inventory sync for AWS EC2 and DigitalOcean droplets.

### 1.10 Organization, Command Palette & AI Command Helper
- **Hierarchy & Metadata:** Nested host folders, color tags, Markdown notes per host, and Environment Badges (`PROD` red, `STAGING` amber, `DEV` emerald, `LAB` cyan).
- **Global Command Palette (`Ctrl+K` / `Cmd+K`):** Zero-allocation fuzzy search (`nucleo-matcher`) across hosts, groups, tunnels, snippets, local shells, and actions in <5 ms.
- **Smart History & Autocomplete:** Opt-in (default OFF via `"Save command history"`) local SQLite FTS5 command history index with inline suggestions, `ignorespace` (leading-space commands skipped), automatic secret redaction (`-p<password>`, `password=`, `passwd=`, `token=`, `secret=`, `api_key=`, `Authorization: Bearer ...`, AWS `AKIA...` -> `[REDACTED]`), 10,000-row cap, and a `"Clear history"` action (also in Command Palette).
- **AI Command Helper (Optional & Privacy-First):** Trigger via `Ctrl+I` / `Cmd+I` to translate natural language into shell/Linux/Docker/kubectl commands with preview before insertion. Supports **BYOK** (OpenAI, Anthropic, Gemini) and local **Ollama** (loaded strictly on demand — zero idle memory cost).

### 1.11 Themes & Appearance
- **One Theme = App UI + Terminal Colors:** Each theme recolors the whole app (sidebar, tabs, dialogs, SFTP, palette) *and* the terminal (foreground, background, cursor, selection, 16 ANSI colors) together, so the window always looks consistent.
- **Bundled Themes (offline, built into the binary):** Rift Dark (default), Rift Light, Dracula, Nord, Solarized Dark/Light, Gruvbox Dark/Light, Catppuccin Mocha/Latte, Tokyo Night, Kanagawa.
- **Light / Dark / Follow System:** Pick one theme for light mode and one for dark mode; in "System" mode RiftSSH switches automatically with the OS appearance.
- **Per-Host Theme Override:** Any host (or group) can use its own terminal theme, so a production server can look visibly different from a dev box at a glance.
- **Custom Themes:** Create or import themes as TOML files. The terminal color section uses the Alacritty `[colors]` layout, so existing Alacritty theme files import as-is; iTerm2 `.itermcolors` import is also supported.
- **Appearance Settings:** Theme gallery with live preview, font family (Nerd Font aware), font size, line height, cursor style (block / beam / underline) and cursor blink on/off.
- **Keyboard-First:** Switch theme from the Command Palette (`Theme: …`) without opening Settings.
- **Safety Colors Are Fixed:** Environment badges (`PROD` red, `STAGING` amber, `DEV` emerald, `LAB` cyan), the broadcast-mode banner, and MITM alerts keep their colors in every theme so warnings can never be themed away.

---

## 2. Keychain & SSH Key Manager
- Generate keypairs in-app (`Ed25519`, `ECDSA-P256/P384`, `RSA-4096`) with optional passphrase.
- Import existing keys from disk or clipboard (PEM / OpenSSH format).
- One-click **Copy Public Key** and **Deploy Public Key (`ssh-copy-id` equivalent)**.

---

## 3. Strict Performance & Resource Targets

| Metric | Target |
| :--- | :--- |
| **Idle RAM (Single Process)** | **< 40 MB RSS** |
| **Active RAM (10 SSH Tabs + SFTP)** | **< 90 MB RSS** |
| **Idle CPU Usage** | **< 0.5% (0.0% at rest)** |
| **Heavy Output CPU (`htop` / log flood)** | **< 5% CPU** |
| **Cold Startup Time** | **< 300 ms** |
| **Native Binary Size (Stripped)** | **< 15 MB** |
| **Keystroke-to-Render Latency** | **< 10 ms** |
| **Telemetry** | Zero tracking / zero mandatory accounts |

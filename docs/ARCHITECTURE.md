# ARCHITECTURE.md — RiftSSH Pure Rust Technical Architecture

This document defines the **100% Pure Rust** workspace architecture, native GUI rendering pipeline (`iced` + `alacritty_terminal`), CPU/RAM optimization strategy, Zero-Knowledge Cryptography, SQLite schema, and BYO-Sync protocol for **RiftSSH**.

---

## 1. Why 100% Pure Rust (No Electron / No WebView)?

WebView-based desktop stacks (Electron or Tauri + WebView2/WebKitGTK) spawn multiple browser subprocesses and a JavaScript runtime, consuming **120–300+ MB RAM** even when idle. By building the entire application in **Pure Rust** using **`iced`** and **`alacritty_terminal`**:

- **Single native process:** ~25–40 MB RAM at rest.
- **Event-driven GPU rendering:** 0.0% CPU when idle; no DOM diffing, no GC pauses, no IPC JSON serialization overhead.
- **Direct shared memory between terminal engine & renderer:** Zero-copy rendering directly from `alacritty_terminal`'s cell grid into GPU quads (`wgpu` / `tiny-skia`).

---

## 2. High-Level System Architecture

```text
+-----------------------------------------------------------------------------+
|                    NATIVE PURE RUST GUI (rift-app / iced)                   |
|   Single Native Process — wgpu (DX12/Metal/Vulkan) + tiny-skia fallback     |
|  +------------------+  +---------------------+  +------------------------+  |
|  | Command Palette  |  | Native Terminal     |  | Dual-Pane SFTP, Vault, |  |
|  | (nucleo-matcher) |  | (alacritty_terminal |  | Visual Tunnel Canvas   |  |
|  | Sidebar & Tabs   |  |  + Dirty-Cell Grid) |  | Snippets & AI Overlay  |  |
|  +--------+---------+  +----------+----------+  +-----------+------------+  |
|           |                       |                         |               |
|           +-----------------------+-------------------------+               |
|                                   | In-Process Channels (flume / tokio)     |
+-----------------------------------+-----------------------------------------+
                                    |
+-----------------------------------v-----------------------------------------+
|               BOUNDED ASYNC RUNTIME (Tokio, max 4 workers)                  |
|  +-----------------------------------------------------------------------+  |
|  |            SessionRegistry, CancellationTokens & Broadcaster          |  |
|  +----+------------+------------+------------+------------+--------------+  |
|       |            |            |            |            |                 |
|  +----v----+  +----v----+  +----v----+  +----v----+  +----v----+  +------+  |
|  |rift-ssh |  |rift-sftp|  |rift-pty |  |rift-hud |  |rift-sync|  |rift- |  |
|  | (russh, |  |(russh-  |  |(portable|  |(power-  |  |(Git, S3,|  |import|  |
|  | tunnels,|  | sftp,   |  | -pty,   |  | aware   |  | WebDAV, |  |(ssh  |  |
|  | jump,   |  | stream  |  | serial) |  | /proc   |  | folder) |  |cfg,  |  |
|  | agent)  |  | watcher)|  +---------+  | poller) |  +----+----+  |ts)   |  |
|  +----+----+  +---------+               +---------+       |       +------+  |
|       |                                                   |                 |
|  +----v---------------------------------------------------v--------------+  |
|  |              rift-vault & rift-crypto (Zero-Knowledge)                |  |
|  |   Argon2id (ephemeral) + XChaCha20-Poly1305 + Zeroize + SQLite (4MB)  |  |
|  +-----------------------------------------------------------------------+  |
+-----------------------------------------------------------------------------+
```

---

## 3. Cargo Workspace Structure

```text
riftssh/
├── README.md
├── AGENTS.md
├── .gitignore
├── docs/
│   ├── SPEC.md
│   ├── ARCHITECTURE.md
│   ├── ROADMAP.md
│   ├── CONTRIBUTING.md
│   └── devlog/
│       └── README.md              # Per-task development logs
├── .github/
│   ├── PULL_REQUEST_TEMPLATE.md
│   └── workflows/
│       └── ci.yml
├── Cargo.toml                     # Cargo workspace root + release size/speed profile
├── crates/
│   ├── rift-crypto/               # Argon2id KDF, XChaCha20-Poly1305 AEAD, Zeroizing wrappers
│   ├── rift-vault/                # SQLite/sqlx models, migrations, encrypted CRUD, FTS5 history
│   ├── rift-term/                 # alacritty_terminal wrapper, bounded scrollback, .cast recorder
│   ├── rift-ssh/                  # russh client, Jump Host chaining, agent forwarding, tunnels, known_hosts
│   ├── rift-sftp/                 # russh-sftp browser, 64-256KB streaming queue, notify remote-edit watcher
│   ├── rift-pty/                  # portable-pty local shells, serialport console, telnet, mosh wrapper
│   ├── rift-hud/                  # Power-aware agentless remote metrics parser (Linux/BSD/macOS)
│   ├── rift-import/               # ~/.ssh/config, PuTTY, Tailscale JSON, Docker on-demand discovery
│   ├── rift-sync/                 # BYO-Sync adapters (Git, S3/R2, WebDAV, Folder) & LWW merge engine
│   ├── rift-ai/                   # On-demand BYOK (OpenAI/Anthropic/Gemini) & local Ollama client
│   └── rift-app/                  # Native Pure Rust desktop GUI binary (iced)
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs            # mimalloc setup, bounded Tokio runtime, iced application launch
│           ├── app.rs             # Top-level Elm state, event routing, focus/idle power manager
│           ├── theme.rs           # Built-in themes & custom theme loader
│           ├── shortcuts.rs       # Global keyboard-first shortcut dispatcher
│           ├── widgets/
│           │   ├── terminal_view.rs   # Custom GPU-accelerated iced Shader/Canvas terminal renderer
│           │   ├── split_pane.rs      # Binary-tree recursive split pane layout
│           │   └── tunnel_canvas.rs   # Native Canvas node-and-edge port-forwarding visualizer
│           └── views/
│               ├── unlock.rs          # Vault setup, unlock screen & biometric trigger
│               ├── sidebar.rs         # Nested groups, tags, environment badges
│               ├── sftp.rs            # Dual-pane SFTP explorer, transfer queue, chmod modal
│               ├── tunnels.rs         # Visual tunnel topology & profile editor
│               ├── snippets.rs        # Snippet folders, {{var}} modal, multi-host runner
│               ├── keys.rs            # SSH key generator, importer & authorized_keys deployer
│               ├── palette.rs         # Global Command Palette (Ctrl+K, nucleo-matcher)
│               ├── hud.rs             # Collapsible live server telemetry bar
│               └── ai_overlay.rs      # Inline AI Command Helper (Ctrl+I)
```

---

## 4. Core Rust Crates & Rationale

| Domain | Crate(s) | Purpose |
| :--- | :--- | :--- |
| Native GUI | `iced` (`wgpu`, `tiny-skia`, `tokio`, `canvas`, `advanced`) | Pure Rust cross-platform GUI with event-driven rendering & low RAM |
| Memory Allocator | `mimalloc` | Low-fragmentation global allocator that promptly releases freed pages to OS |
| Terminal Emulation | `alacritty_terminal`, `vte` | Battle-tested VT100/ANSI/TrueColor parser & bounded grid state |
| Fuzzy Search | `nucleo-matcher` | Zero-allocation microsecond fuzzy search for Command Palette (`Ctrl+K`) |
| Async Runtime | `tokio`, `tokio-util`, `bytes`, `parking_lot` | Bounded worker pool (max 4 threads), zero-overhead mutexes, reusable buffers |
| SSH & SFTP | `russh`, `russh-sftp`, `ssh-key` | Pure Rust async SSHv2, multi-hop channel forwarding, Ed25519/ECDSA/RSA/FIDO2 |
| Local & Serial | `portable-pty`, `serialport` | Cross-OS ConPTY/Unix PTY and serial port I/O |
| Database | `sqlx` (`sqlite`, `macros`, `migrate`) | Async SQLite with strict 4 MB page cache cap & FTS5 command history |
| Cryptography | `argon2`, `chacha20poly1305`, `rand`, `zeroize`, `sha2`, `base64` | Zero-Knowledge vault encryption, memory wiping, key fingerprinting |
| OS Keychain | `keyring` | Secure storage of wrapped biometric unlock keys on Windows/macOS/Linux |
| File Watching | `notify` | Event-driven OS file watcher for SFTP "Edit in Local Editor" |
| Config Import | `ssh2-config`, `serde`, `serde_json` | Parsing `~/.ssh/config`, Tailscale JSON, Docker CLI output |
| BYO-Sync & AI | `reqwest` (`rustls-tls`), `git2` (or CLI git), `object_store` | Zero-OpenSSL-bloat TLS via `rustls` for S3/WebDAV/BYOK/Ollama |
| Error & Logs | `thiserror`, `tracing`, `tracing-subscriber` | Structured domain errors and redacted diagnostics |

---

## 5. Low-CPU & Low-RAM Engineering Architecture

### 5.1 Zero-Idle-CPU Rendering Pipeline
```text
SSH/PTY Socket ──(bytes)──▶ Session Worker Task
                                │
                                ▼ (lock briefly via parking_lot::Mutex)
                         alacritty_terminal::Term
                                │ (sets dirty = true)
                                ▼
                    16ms Frame-Pacing Coalescer
                                │ (fires ONLY if dirty == true)
                                ▼
                  iced::widget::Canvas / Shader Redraw
                    (glyph atlas cached on GPU)
```
- **At rest:** No bytes arrive -> `dirty == false` -> **0 redraws/sec -> 0.0% CPU**.
- **Under log flood (e.g., `yes` or 50 MB/s `cat`):** Background task feeds `vte` parser continuously in 32 KB chunks without waking the GUI thread on every packet. The coalescer wakes the GUI at most every **16 ms** (60Hz cap), skipping all intermediate states.
- **Window unfocused/minimized:** Cursor blink timer stops, HUD poller suspends, and hidden tabs update their offscreen grid without scheduling GPU repaints.

### 5.2 Memory Hygiene & Footprint Control
- **Global Allocator (`mimalloc`):** Prevents glibc/Windows heap retention after large temporary allocations (such as the 64 MiB Argon2id unlock phase or large directory listings).
- **Glyph Atlas & Font Cache:** Share a single font/glyph cache across all tabs and split panes rather than duplicating textures per terminal.
- **Bounded Scrollback:** Default 5,000 lines per pane (`~1–2 MB` per active terminal). Closing a tab drops `Term` and cancels its Tokio task immediately.
- **Streaming SFTP:** Fixed `128 KB` reusable `BytesMut` ring buffers per active transfer worker (max 3 concurrent transfers by default -> `< 1 MB` RAM even when transferring 10 GB files).
- **SQLite Limits:**
  ```sql
  PRAGMA journal_mode = WAL;
  PRAGMA synchronous = NORMAL;
  PRAGMA cache_size = -4000;   -- Hard cap at ~4 MB RAM
  PRAGMA temp_store = FILE;    -- Keep large sorts off RAM
  PRAGMA mmap_size = 0;        -- Avoid inflating RSS via mmap
  ```

### 5.3 Release Build Profile (`Cargo.toml`)
```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
panic = "abort"
```

---

## 6. Zero-Knowledge Cryptography & Vault Design

### Key Hierarchy
1. **Master Password** (never persisted, wrapped in `Zeroizing<String>`).
2. **Salt** (32 random bytes stored in `vault_meta`).
3. **Key Encryption Key (KEK):** Derived via `Argon2id` (`m=65536 KiB`, `t=3`, `p=4`, 32-byte output) inside a blocking task whose memory is immediately dropped & zeroized after unwrapping the DEK.
4. **Data Encryption Key (DEK):** Random 32-byte symmetric key stored in `vault_meta.encrypted_dek`, wrapped by `KEK` with `XChaCha20-Poly1305` (24-byte random nonce). Changing the Master Password only re-wraps the DEK.
5. **Biometric Unlock (Optional):** Unwrapped `DEK` stored in OS Keychain (`keyring`), gated behind native Windows Hello / Touch ID / Polkit verification.
6. **Record Encryption:** Sensitive columns (`password_enc`, `private_key_enc`, `passphrase_enc`, `notes_enc`, `config_enc`) and BYO-Sync blobs are encrypted with `DEK` + unique 24-byte nonce + AAD (`table_name:record_id:schema_version`).

---

## 7. SQLite Database Schema

```sql
CREATE TABLE vault_meta (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version  INTEGER NOT NULL,
    kdf_algorithm   TEXT NOT NULL DEFAULT 'argon2id',
    kdf_params_json TEXT NOT NULL,
    kdf_salt        BLOB NOT NULL,
    encrypted_dek   BLOB NOT NULL,
    dek_nonce       BLOB NOT NULL,
    vault_id        TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE groups (
    id              TEXT PRIMARY KEY,          -- UUIDv7
    parent_id       TEXT REFERENCES groups(id) ON DELETE SET NULL,
    name            TEXT NOT NULL,
    icon            TEXT,
    color           TEXT,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE ssh_keys (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    key_type        TEXT NOT NULL,             -- ed25519 | ecdsa | rsa | fido2
    public_key      TEXT NOT NULL,
    fingerprint     TEXT NOT NULL,
    private_key_enc BLOB,                      -- XChaCha20-Poly1305 ciphertext
    passphrase_enc  BLOB,
    nonce           BLOB NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE hosts (
    id              TEXT PRIMARY KEY,
    group_id        TEXT REFERENCES groups(id) ON DELETE SET NULL,
    label           TEXT NOT NULL,
    protocol        TEXT NOT NULL DEFAULT 'ssh', -- ssh | serial | telnet | mosh
    hostname        TEXT NOT NULL,
    port            INTEGER NOT NULL DEFAULT 22,
    username        TEXT,
    auth_method     TEXT NOT NULL DEFAULT 'key', -- password | key | agent | interactive
    ssh_key_id      TEXT REFERENCES ssh_keys(id) ON DELETE SET NULL,
    password_enc    BLOB,
    password_nonce  BLOB,
    jump_host_id    TEXT REFERENCES hosts(id) ON DELETE SET NULL,
    agent_forward   INTEGER NOT NULL DEFAULT 0,
    environment     TEXT NOT NULL DEFAULT 'dev', -- prod | staging | dev | lab
    tags_json       TEXT NOT NULL DEFAULT '[]',
    theme_override  TEXT,
    hud_enabled     INTEGER NOT NULL DEFAULT 1,
    notes_enc       BLOB,
    notes_nonce     BLOB,
    extra_cfg_json  TEXT NOT NULL DEFAULT '{}', -- serial baud/parity, keepalive, startup cmd
    last_used_at    INTEGER,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE port_forwards (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    host_id         TEXT NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
    forward_type    TEXT NOT NULL,             -- local | remote | dynamic
    bind_address    TEXT NOT NULL DEFAULT '127.0.0.1',
    bind_port       INTEGER NOT NULL,
    target_host     TEXT,                      -- NULL for dynamic SOCKS5
    target_port     INTEGER,
    auto_start      INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE snippets (
    id              TEXT PRIMARY KEY,
    folder          TEXT,
    name            TEXT NOT NULL,
    description     TEXT,
    command_body    TEXT NOT NULL,             -- supports {{var:default}}
    tags_json       TEXT NOT NULL DEFAULT '[]',
    updated_at      INTEGER NOT NULL
);

CREATE TABLE known_hosts (
    id              TEXT PRIMARY KEY,
    hostname        TEXT NOT NULL,
    port            INTEGER NOT NULL,
    key_algorithm   TEXT NOT NULL,
    fingerprint     TEXT NOT NULL,
    public_key_b64  TEXT NOT NULL,
    first_seen_at   INTEGER NOT NULL,
    last_seen_at    INTEGER NOT NULL,
    UNIQUE(hostname, port, key_algorithm)
);

CREATE VIRTUAL TABLE command_history USING fts5(
    command,
    host_id UNINDEXED,
    executed_at UNINDEXED
);

CREATE TABLE tombstones (
    entity_type     TEXT NOT NULL,
    entity_id       TEXT NOT NULL,
    deleted_at      INTEGER NOT NULL,
    PRIMARY KEY (entity_type, entity_id)
);

CREATE TABLE sync_state (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    provider        TEXT NOT NULL,             -- none | git | s3 | webdav | folder
    config_enc      BLOB,
    config_nonce    BLOB,
    last_sync_at    INTEGER,
    last_revision   TEXT
);
```

---

## 8. BYO-Sync Protocol

1. **Per-Entity Encrypted Layout:**
   - `manifest.json` (`vault_id`, `schema_version`, `kdf_salt`, `kdf_params`, `encrypted_dek`, `dek_nonce`, `revision`).
   - `entities/<entity_type>/<entity_id>.riftenc` — Individual XChaCha20-Poly1305 encrypted JSON payloads.
   - `tombstones.riftenc` — Encrypted deletion log.
2. **Conflict-Free Merging:** Per-entity files eliminate Git/S3 conflicts when different hosts are edited across Windows, macOS, and Linux simultaneously. Last-Write-Wins (`updated_at`) with tombstone dominance (`deleted_at > updated_at`).

---

## 9. Cross-Platform OS Abstraction Matrix

| Subsystem | Windows | macOS | Linux |
| :--- | :--- | :--- | :--- |
| GPU Renderer | `wgpu` (DX12 / Vulkan) + `tiny-skia` | `wgpu` (Metal) + `tiny-skia` | `wgpu` (Vulkan / GL) + `tiny-skia` |
| Local PTY | ConPTY (`portable-pty`) + PowerShell/WSL2 | Unix PTY + Zsh/Bash/Fish | Unix PTY + `$SHELL` / `/etc/shells` |
| SSH Agent | Named Pipe `\\.\pipe\openssh-ssh-agent` | `$SSH_AUTH_SOCK` Unix socket | `$SSH_AUTH_SOCK` Unix socket |
| Keychain / Biometric | Credential Manager + Windows Hello | Keychain Services + Touch ID | Secret Service + Polkit |
| Serial Ports | `COM1..COMn` | `/dev/cu.*` | `/dev/ttyUSB*`, `/dev/ttyACM*` |
| Packaging | Portable `.exe` / `.msi` (WiX) | `.app` / `.dmg` (Universal) | `.AppImage`, `.deb`, `.rpm` |

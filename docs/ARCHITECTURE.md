# ARCHITECTURE.md — RiftSSH Native Rust Technical Architecture

This document defines the native Rust workspace architecture (no Electron, no WebView, no JS runtime), native GUI rendering pipeline (`iced` + `alacritty_terminal`), CPU/RAM optimization strategy, Vault Cryptography, SQLite schema, and Zero-Knowledge BYO-Sync protocol for **RiftSSH**.

---

## 1. Why Native Rust (No Electron / No WebView / No JS Runtime)?

WebView-based desktop stacks (Electron or Tauri + WebView2/WebKitGTK) spawn multiple browser subprocesses and a JavaScript runtime, consuming **120–300+ MB RAM** even when idle. By building the entire application natively in **Rust** using **`iced`** and **`alacritty_terminal`** (with focused C dependencies only where warranted, such as SQLite, `mimalloc`, and `aws-lc-rs`):

- **Single native process:** ~25–40 MB RAM at rest.
- **Event-driven native rendering:** 0.0% CPU when idle; no DOM diffing, no GC pauses, no IPC JSON serialization overhead. Defaults to `tiny-skia` (verified at ~19.5 MiB idle RSS and ~51 ms cold start in `docs/devlog/2026-12-07-spike-iced-term-budget.md`), avoiding 100–200 MiB GPU driver overhead; `wgpu` remains an optional opt-in feature.
- **Direct shared memory between terminal engine & renderer:** Zero-copy, run-batched rendering directly from `alacritty_terminal`'s cell grid into `iced` `Canvas` geometry (`tiny-skia` default, optional `wgpu`).

---

## 2. High-Level System Architecture

```text
+-----------------------------------------------------------------------------+
|                      NATIVE RUST GUI (rift-app / iced)                      |
|   Single Native Process — tiny-skia default (optional opt-in wgpu backend)    |
|  +------------------+  +---------------------+  +------------------------+  |
|  | Command Palette  |  | Native Terminal     |  | Dual-Pane SFTP, Vault, |  |
|  | (nucleo-matcher) |  | (alacritty_terminal |  | Visual Tunnel Canvas   |  |
|  | Sidebar & Tabs   |  |  + Dirty-Cell Grid) |  | Snippets & AI Overlay  |  |
|  +--------+---------+  +----------+----------+  +-----------+------------+  |
|           |                       |                         |               |
|           +-----------------------+-------------------------+               |
|                                   | In-Process Channels (tokio::sync)       |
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
|  |              rift-vault & rift-crypto (Encrypted Vault)               |  |
|  |   Argon2id (ephemeral) + XChaCha20-Poly1305 + Zeroize + SQLite (4MB)  |  |
|  +-----------------------------------------------------------------------+  |
+-----------------------------------------------------------------------------+
```

---

## 3. Cargo Workspace Structure

```text
rift-ssh/
├── README.md
├── AGENTS.md
├── rust-toolchain.toml
├── .gitattributes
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
├── clippy.toml                    # Allow unwrap/expect in tests only
├── crates/
│   ├── rift-core/                 # Shared domain errors (RiftError) and Result alias
│   ├── rift-crypto/               # Argon2id KDF, XChaCha20-Poly1305 AEAD, Zeroizing wrappers
│   ├── rift-vault/                # SQLite/rusqlite models, user_version migrations, encrypted CRUD, FTS5 history
│   ├── rift-term/                 # alacritty_terminal wrapper, bounded scrollback, .cast recorder
│   ├── rift-ssh/                  # russh client, Jump Host chaining, agent forwarding, tunnels, known_hosts
│   ├── rift-sftp/                 # russh-sftp browser, 64-256KB streaming queue, notify remote-edit watcher
│   ├── rift-pty/                  # portable-pty local shells, serialport console, telnet, mosh wrapper
│   ├── rift-hud/                  # Power-aware agentless remote metrics parser (Linux/BSD/macOS)
│   ├── rift-import/               # ~/.ssh/config, PuTTY, Tailscale JSON, Docker on-demand discovery
│   ├── rift-sync/                 # BYO-Sync adapters (Git, S3/R2, WebDAV, Folder) & LWW merge engine
│   ├── rift-ai/                   # On-demand BYOK (OpenAI/Anthropic/Gemini) & local Ollama client
│   └── rift-app/                  # Native Rust desktop GUI binary (iced)
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs            # mimalloc setup, bounded Tokio runtime, iced application launch
│           ├── app.rs             # Top-level Elm state, event routing, focus/idle power manager
│           ├── theme.rs           # Theme model, bundled themes, TOML/.itermcolors loader (see §10)
│           ├── shortcuts.rs       # Global keyboard-first shortcut dispatcher
│           ├── widgets/
│           │   ├── terminal_view.rs   # Custom run-batched iced Canvas terminal renderer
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
| Native GUI | `iced` (`tiny-skia`, `tokio`, `canvas`, `crisp`, `advanced`; optional `wgpu`) | Native Rust cross-platform GUI with event-driven rendering, `< 20 MiB` baseline RSS & custom `BoundedTokioExecutor` |
| Memory Allocator | `mimalloc` | Low-fragmentation global allocator that promptly releases freed pages to OS |
| Terminal Emulation | `alacritty_terminal`, `vte` | Battle-tested VT100/ANSI/TrueColor parser & bounded grid state |
| Fuzzy Search | `nucleo-matcher` | Zero-allocation microsecond fuzzy search for Command Palette (`Ctrl+K`) |
| Async Runtime | `tokio`, `tokio-util`, `bytes`, `parking_lot` | Bounded worker pool (max 4 threads), zero-overhead mutexes, reusable buffers |
| SSH & SFTP | `russh`, `russh-sftp`, `ssh-key` | Native async SSHv2, multi-hop channel forwarding, Ed25519/ECDSA/RSA/FIDO2 |
| Local & Serial | `portable-pty`, `serialport` | Cross-OS ConPTY/Unix PTY and serial port I/O |
| Database | `rusqlite` (`bundled`) | Local SQLite (bundled with FTS5) behind `parking_lot::Mutex` via `tokio::task::spawn_blocking`, `PRAGMA user_version` + `include_str!` migrations, 4 MB page cache cap (avoids async driver & compile-time `DATABASE_URL` overhead; `bundled-sqlcipher` available as a future option) |
| Cryptography | `argon2`, `chacha20poly1305`, `rand`, `zeroize`, `sha2`, `base64` | Vault secret encryption, Zero-Knowledge BYO-Sync, memory wiping, key fingerprinting |
| OS Keychain | `keyring` | Secure storage of the biometric wrapping key (`bio_kek`) on Windows/macOS/Linux |
| File Watching | `notify` | Event-driven OS file watcher for SFTP "Edit in Local Editor" |
| Config Import | `ssh2-config`, `serde`, `serde_json` | Parsing `~/.ssh/config`, Tailscale JSON, Docker CLI output |
| Settings & Themes | `toml`, `plist` | `config.toml`, theme files, iTerm2 `.itermcolors` import |
| BYO-Sync & AI | `reqwest` (`rustls-tls`), `gix` (or `git` CLI), `object_store` | Zero-OpenSSL-bloat TLS via `rustls` for S3/WebDAV/BYOK/Ollama; Git sync via `gix` or `git` CLI |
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
                  iced::widget::Canvas Cached Redraw
                    (run-batched text + shared glyph cache)
```
- **At rest:** No bytes arrive -> `dirty == false` -> **0 redraws/sec -> 0.0% CPU**.
- **Under log flood (e.g., `yes` or 50 MB/s `cat`):** Background task feeds `vte` parser continuously in 32 KB chunks without waking the GUI thread on every packet. The coalescer wakes the GUI at most every **16 ms** (60Hz cap), skipping all intermediate states.
- **Window unfocused/minimized:** Cursor blink timer stops, HUD poller suspends, and hidden tabs update their offscreen grid without scheduling repaints.

### 5.2 Memory Hygiene & Footprint Control
- **Global Allocator (`mimalloc`):** Prevents glibc/Windows heap retention after large temporary allocations (such as the 64 MiB Argon2id unlock phase or large directory listings).
- **Glyph Atlas & Font Cache:** Share a single font/glyph cache across all tabs and split panes rather than duplicating textures per terminal.
- **Bounded Scrollback:** Default 5,000 lines per pane (`~1–2 MB` per active terminal). Closing a tab drops `Term` and cancels its Tokio task immediately.
- **Streaming SFTP:** Fixed `128 KB` reusable `BytesMut` ring buffers per active transfer worker (max 3 concurrent transfers by default -> `< 1 MB` RAM even when transferring 10 GB files).
- **SQLite Limits & Access Model:** Single `rusqlite::Connection` (`bundled` SQLite with FTS5) guarded by `parking_lot::Mutex`, called from `tokio::task::spawn_blocking`; schema migrations run via `PRAGMA user_version` and embedded SQL (`include_str!`), enforcing:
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
lto = "fat"
codegen-units = 1
strip = "symbols"
panic = "abort"
```

---

## 6. Vault Cryptography & Data-at-Rest Policy

### Key Hierarchy
1. **Master Password** (never persisted, wrapped in `Zeroizing<String>`).
2. **Salt** (32 random bytes stored in `vault_meta`).
3. **Key Encryption Key (KEK):** Derived via `Argon2id` (`m=65536 KiB`, `t=3`, `p=4`, 32-byte output) inside a blocking task whose memory is immediately dropped & zeroized after unwrapping the DEK.
4. **Data Encryption Key (DEK):** Random 32-byte symmetric key stored in `vault_meta.encrypted_dek` as a self-contained BLOB (`nonce(24) || ciphertext`), wrapped by `KEK` with `XChaCha20-Poly1305` using a fresh 24-byte random nonce and AAD `vault_meta:1:encrypted_dek:<schema_version>`. Changing the Master Password generates a fresh nonce and re-wraps only the DEK.
5. **Biometric Unlock (Optional):** When enabled, RiftSSH generates a random 32-byte biometric wrapping key (`bio_kek`) stored in the OS Keychain (`keyring`, gated behind native Windows Hello / Touch ID / Polkit user verification) and wraps a second copy of the `DEK` with `XChaCha20-Poly1305` into `vault_meta.biometric_encrypted_dek` (`nonce(24) || ciphertext`, AAD `vault_meta:1:biometric_encrypted_dek:<schema_version>`). Neither the OS keychain nor the SQLite database alone ever holds an unwrapped `DEK`. Disabling biometric unlock deletes `bio_kek` from the OS keychain and sets `biometric_encrypted_dek = NULL`.
6. **Record Encryption:** Every encrypted value (`encrypted_dek`, `biometric_encrypted_dek`, `private_key_enc`, `passphrase_enc`, `password_enc`, `notes_enc`, `command_body_enc`, `config_enc`, and BYO-Sync blobs) is stored as a single self-contained BLOB `nonce(24) || ciphertext` encrypted with `XChaCha20-Poly1305` using a fresh cryptographically random 24-byte nonce per encryption (never shared across columns or reused on updates). Database columns bind their exact location in AAD as `table:record_id:column:schema_version` (preventing cross-row and cross-column ciphertext swapping); BYO-Sync blobs bind `sync:<entity_type>:<entity_id>:<schema_version>`. `rift-crypto` unit tests must assert that encrypting the same plaintext twice always produces distinct nonces and that tampered ciphertext, wrong keys, or mismatched row/column AAD fail authentication.

### Data-at-Rest Policy & Threat Model

- **Local SQLite Vault:** Protects **secrets** at rest, not the server inventory list. Anyone with read access to the local SQLite database file can inspect host inventory metadata (labels, hostnames, ports, usernames, groups, tags). Rely on OS disk encryption (BitLocker, FileVault, LUKS) if local host inventory confidentiality is required.
- **Zero-Knowledge BYO-Sync:** Every entity payload (`entities/<entity_type>/<entity_id>.riftenc`) and deletion log (`tombstones.riftenc`) is encrypted end-to-end with the `DEK` *before* leaving the device. The sync backend (Git, S3/R2, WebDAV, or cloud folder) never sees secrets **or** host/group/snippet metadata.

| Category | Tables / Columns | Storage | Rationale |
| :--- | :--- | :--- | :--- |
| **Vault Keys** | `vault_meta.encrypted_dek`, `vault_meta.biometric_encrypted_dek` | Encrypted (`nonce(24) \|\| ciphertext`) | Wrapped by Argon2id `KEK` / OS keychain `bio_kek` |
| **Credentials & Notes** | `ssh_keys.private_key_enc`, `ssh_keys.passphrase_enc`, `hosts.password_enc`, `hosts.notes_enc`, `sync_state.config_enc` | Encrypted (`nonce(24) \|\| ciphertext`) | Secrets must never be written unencrypted to disk |
| **Snippet Bodies** | `snippets.command_body_enc` | Encrypted (`nonce(24) \|\| ciphertext`, AAD `snippets:<id>:command_body_enc:<schema_version>`) | Command templates often contain sensitive arguments or internal commands; `name`, `folder`, `description`, and `tags_json` stay plaintext for fast search |
| **Host Inventory Metadata** | `hosts` (`label`, `hostname`, `port`, `username`, `protocol`, `auth_method`, `environment`, `tags_json`, `group_id`, `jump_host_id`, `theme_override`, `hud_enabled`, `last_used_at`), `groups`, `port_forwards` | Plaintext (local SQLite only) | Enables fast SQL filtering, grouping, and low-RAM startup; encrypted end-to-end when synced via BYO-Sync |
| **Public Key Material** | `known_hosts`, `ssh_keys` (`public_key`, `fingerprint`, `key_type`) | Plaintext (local SQLite only) | Public cryptographic material |
| **Host Extra Config** | `hosts.extra_cfg_json` | Plaintext (local SQLite only) | Serial baud/parity, keepalive, startup command — **startup commands MUST NOT contain secrets** (use an encrypted snippet instead) |
| **Command History (FTS5)** | `command_history` | Plaintext (local SQLite only, **opt-in, default OFF**) | FTS5 cannot index ciphertext; guarded by opt-in setting `"Save command history"`, leading-space skip (`HISTCONTROL=ignorespace`), automatic secret redaction before insert, 10,000-row cap, and a `"Clear history"` action (also in Command Palette) |

- **Command History Redaction Rules:** Before inserting into `command_history`, lines starting with a space are discarded, and secret values matching at minimum `-p<password>` (e.g. `mysql`), `password=`, `passwd=`, `token=`, `secret=`, `api_key=`, `Authorization: Bearer ...`, and AWS access keys (`AKIA[0-9A-Z]{16}`) are replaced with `[REDACTED]`. Storage is bounded to **10,000 rows** (evicting oldest entries).
- **Why Not SQLCipher Today:** Bundled SQLCipher pulls in OpenSSL (conflicting with `rustls` / zero-OpenSSL), increases binary size, and adds a second key derivation on unlock. Full-database encryption remains a clean future opt-in via `rusqlite`'s `bundled-sqlcipher` feature.

---

## 7. SQLite Database Schema

```sql
CREATE TABLE vault_meta (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version  INTEGER NOT NULL,
    kdf_algorithm   TEXT NOT NULL DEFAULT 'argon2id',
    kdf_params_json TEXT NOT NULL,
    kdf_salt        BLOB NOT NULL,
    encrypted_dek   BLOB NOT NULL,             -- XChaCha20-Poly1305: nonce(24) || ciphertext
    biometric_encrypted_dek BLOB,              -- Optional DEK wrapped by OS keychain bio_kek: nonce(24) || ciphertext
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
    private_key_enc BLOB,                      -- XChaCha20-Poly1305: nonce(24) || ciphertext
    passphrase_enc  BLOB,                      -- XChaCha20-Poly1305: nonce(24) || ciphertext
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
    password_enc    BLOB,                      -- XChaCha20-Poly1305: nonce(24) || ciphertext
    jump_host_id    TEXT REFERENCES hosts(id) ON DELETE SET NULL,
    agent_forward   INTEGER NOT NULL DEFAULT 0,
    environment     TEXT NOT NULL DEFAULT 'dev', -- prod | staging | dev | lab
    tags_json       TEXT NOT NULL DEFAULT '[]',
    theme_override  TEXT,
    hud_enabled     INTEGER NOT NULL DEFAULT 1,
    notes_enc       BLOB,                      -- XChaCha20-Poly1305: nonce(24) || ciphertext
    extra_cfg_json  TEXT NOT NULL DEFAULT '{}', -- serial baud/parity, keepalive, startup cmd (no secrets)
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
    id               TEXT PRIMARY KEY,
    folder           TEXT,
    name             TEXT NOT NULL,
    description      TEXT,
    command_body_enc BLOB NOT NULL,            -- XChaCha20-Poly1305: nonce(24) || ciphertext (supports {{var:default}})
    tags_json        TEXT NOT NULL DEFAULT '[]',
    updated_at       INTEGER NOT NULL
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

-- Opt-in (default OFF), skips leading-space lines, redacts secret patterns before insert, capped at 10,000 rows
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
    config_enc      BLOB,                      -- XChaCha20-Poly1305: nonce(24) || ciphertext
    last_sync_at    INTEGER,
    last_revision   TEXT
);
```

---

## 8. BYO-Sync Protocol

1. **Per-Entity Encrypted Layout:**
   - `manifest.json` (`vault_id`, `schema_version`, `kdf_salt`, `kdf_params`, `encrypted_dek`, `revision`), where `encrypted_dek` is base64-encoded `nonce(24) || ciphertext`.
   - `entities/<entity_type>/<entity_id>.riftenc` — Individual XChaCha20-Poly1305 encrypted JSON payloads (`nonce(24) || ciphertext`).
   - `tombstones.riftenc` — Encrypted deletion log (`nonce(24) || ciphertext`).
2. **Conflict-Free Merging:** Per-entity files eliminate Git/S3 conflicts when different hosts are edited across Windows, macOS, and Linux simultaneously. Last-Write-Wins (`updated_at`) with tombstone dominance (`deleted_at > updated_at`).

---

## 9. Cross-Platform OS Abstraction Matrix

| Subsystem | Windows | macOS | Linux |
| :--- | :--- | :--- | :--- |
| Renderer | `tiny-skia` default (optional `wgpu` DX12/Vulkan) | `tiny-skia` default (optional `wgpu` Metal) | `tiny-skia` default (optional `wgpu` Vulkan/GL) |
| Local PTY | ConPTY (`portable-pty`) + PowerShell/WSL2 | Unix PTY + Zsh/Bash/Fish | Unix PTY + `$SHELL` / `/etc/shells` |
| SSH Agent | Named Pipe `\\.\pipe\openssh-ssh-agent` | `$SSH_AUTH_SOCK` Unix socket | `$SSH_AUTH_SOCK` Unix socket |
| Keychain / Biometric | Credential Manager + Windows Hello | Keychain Services + Touch ID | Secret Service + Polkit |
| Serial Ports | `COM1..COMn` | `/dev/cu.*` | `/dev/ttyUSB*`, `/dev/ttyACM*` |
| Packaging | Portable `.exe` / `.msi` (WiX) | `.app` / `.dmg` (Universal) | `.AppImage`, `.deb`, `.rpm` |
| Config Dir | `%APPDATA%\RiftSSH` | `~/Library/Application Support/RiftSSH` | `$XDG_CONFIG_HOME/riftssh` (`~/.config/riftssh`) |

---

## 10. Theme System

### 10.1 Theme File Format
A theme is one small TOML file. `[ui]` drives the `iced` app chrome; `[colors]` drives the terminal renderer and uses the Alacritty layout, so Alacritty theme files load unchanged.

```toml
[meta]
name    = "Dracula"
variant = "dark"            # dark | light

[ui]                        # optional; derived from [colors] when omitted
background = "#282a36"
text       = "#f8f8f2"
primary    = "#bd93f9"
success    = "#50fa7b"
warning    = "#f1fa8c"
danger     = "#ff5555"

[colors.primary]
background = "#282a36"
foreground = "#f8f8f2"

[colors.cursor]
cursor = "#f8f8f2"
text   = "#282a36"

[colors.selection]
background = "#44475a"
text       = "#f8f8f2"

[colors.normal]             # ANSI 0-7
black   = "#21222c"
red     = "#ff5555"
green   = "#50fa7b"
yellow  = "#f1fa8c"
blue    = "#bd93f9"
magenta = "#ff79c6"
cyan    = "#8be9fd"
white   = "#f8f8f2"

[colors.bright]             # ANSI 8-15, same eight keys
black   = "#6272a4"
red     = "#ff6e6e"
green   = "#69ff94"
yellow  = "#ffffa5"
blue    = "#d6acff"
magenta = "#ff92df"
cyan    = "#a4ffff"
white   = "#ffffff"
```

- ANSI indices 16-255 are computed (standard 6×6×6 cube + 24-step grayscale), never stored.
- `[ui]` maps to `iced::Theme`: bundled themes that `iced` already ships (Dracula, Nord, Solarized, Gruvbox, Catppuccin, Tokyo Night, Kanagawa) reuse the built-in variant; everything else uses `Theme::custom`.
- Parsing rejects invalid hex colors and unknown variants with a `RiftError::Theme` instead of falling back silently.

### 10.2 Storage & Loading
- **Bundled themes** are embedded with `include_str!` (a few KB each) and parsed only when selected.
- **Custom themes** live in `<config dir>/themes/*.toml`; imported `.itermcolors` files are converted to TOML once at import time.
- **Selection** (light theme, dark theme, mode `light|dark|system`, font, cursor) is stored in plaintext `<config dir>/config.toml`, because the unlock screen must be themed *before* the vault is decrypted. Themes contain no secrets.
- **Per-host override** uses the existing `hosts.theme_override` column (theme name); `NULL` means "use the global theme".
- The theme list in Settings reads only `[meta]` names; there is no file watcher on the themes folder (a manual "Reload themes" action instead), keeping idle CPU at 0.

### 10.3 Rendering Rules (CPU/RAM)
- Colors are resolved at draw time; switching theme never rebuilds the shared glyph atlas.
- A theme switch marks each *visible* pane dirty once (one redraw); hidden tabs pick up the new colors on their next repaint.
- Safety colors (environment badges, broadcast banner, MITM alert) are constants outside the theme system and must keep WCAG AA contrast against every bundled theme background (checked by a unit test).

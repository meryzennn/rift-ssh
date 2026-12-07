# Contributing to RiftSSH

Thank you for contributing to **RiftSSH**. To keep this native Rust codebase fast, ultra-light on CPU/RAM, and rock-solid across Windows, macOS, and Linux, please follow the commit conventions, branching strategy, and validation workflow below.

---

## 1. Commit Message Convention

RiftSSH strictly enforces **Conventional Commits v1.0.0**.

### Format

```text
<type>(<scope>): <short imperative summary>

[optional body explaining WHY the change was made]

[optional footer(s): BREAKING CHANGE, Closes #123]
```

### Allowed Types

| Type | When to Use |
| :--- | :--- |
| `feat` | A new user-facing feature or capability |
| `fix` | A bug fix |
| `perf` | CPU/RAM reduction, allocation cleanup, frame pacing, or throughput optimization |
| `security` | Security hardening, cryptography fix, key hygiene, or vulnerability patch |
| `refactor` | Code restructuring that neither fixes a bug nor adds a feature |
| `docs` | Documentation updates (`README.md`, `docs/SPEC.md`, `docs/ARCHITECTURE.md`, `docs/devlog/`, comments) |
| `style` | Formatting or linting fixes (no logic changes) |
| `test` | Adding or updating unit/integration tests or benchmarks |
| `build` | Cargo dependencies, feature flags, allocator, or release profile changes |
| `ci` | GitHub Actions workflows and cross-OS packaging |
| `chore` | Routine maintenance tasks outside `crates/` |

### Recommended Scopes

- `vault` — Encrypted SQLite storage, memory pragmas, unlock flow, biometrics
- `crypto` — Argon2id, XChaCha20-Poly1305, key wrapping, zeroize
- `term` — `alacritty_terminal`, glyph rendering, dirty-cell coalescing, scrollback, `.cast`
- `ssh` — `russh` connections, auth, jump hosts, agent forwarding, `known_hosts`
- `sftp` — Dual-pane file manager, streaming transfer queue, live remote editing
- `tunnel` — Port forwarding (`-L`, `-R`, `-D`) and native `Canvas` topology
- `pty` — Local terminal, shell discovery, Serial console, Telnet, Mosh
- `hud` — Power-aware agentless live host monitoring metrics
- `snippet` — Snippet templates, multi-host execution, broadcast input
- `sync` — BYO-Sync providers (Git, S3, WebDAV, folder) and conflict merge
- `import` — `~/.ssh/config`, PuTTY, Tailscale, Docker, cloud importers
- `ai` — On-demand AI Command Helper (BYOK / Ollama)
- `ui` — `iced` views, split panes, themes, Command Palette, keyboard shortcuts
- `ci` — Workflows and cross-OS installers

### Examples

**Good:**
```text
perf(term): coalesce dirty cell redraws to 16ms cap under log flood
feat(ssh): add multi-hop proxyjump channel chaining
fix(sftp): reuse 128kb chunk buffer during remote-to-remote streaming
security(crypto): zeroize unwrapped DEK buffer on vault lock
docs(roadmap): mark Phase 1 native local terminal tasks complete
```

**Breaking Change:**
```text
feat(vault)!: upgrade vault schema to v2 with per-entity tombstones

BREAKING CHANGE: Vaults created with v1 require automatic migration on first unlock.
Closes #42
```

**Avoid:**
- `update code` / `fix bug` / `wip`
- Mixing unrelated features and formatting refactors in a single commit
- Capitalizing the summary or ending it with a period (`.`)

---

## 2. Branching Strategy

Create focused branches from `main` using clear prefixes:

- `feat/<short-topic>` — e.g., `feat/native-tunnel-canvas`
- `fix/<short-topic>` — e.g., `fix/windows-conpty-resize`
- `perf/<short-topic>` — e.g., `perf/idle-cpu-power-manager`
- `security/<short-topic>` — e.g., `security/strict-tofu-prompt`
- `refactor/<short-topic>` — e.g., `refactor/session-registry`
- `docs/<short-topic>` — e.g., `docs/byo-sync-guide`
- `release/v<semver>` — e.g., `release/v0.1.0`

---

## 3. Pre-Push Validation Checklist

Before pushing commits or opening a Pull Request, run all checks locally:

```bash
# 1. Rust formatting & strict static analysis
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Unit & integration tests
cargo test --workspace

# 3. Release build check (verifies LTO, symbols strip, no debug-only code)
cargo build --release
```

---

## 4. Performance, Security & Hygiene Rules

1. **Respect CPU & RAM Budgets:** Never introduce unconditional 60 FPS background timers, unbounded buffers, or full-file in-memory reads. Pause timers/polling when windows or tabs are unfocused.
2. **Never commit secrets:** Do not commit `.env`, real SSH private keys, API keys, or local `.db` vault files. Use ephemerally generated keys inside test fixtures only.
3. **No `.unwrap()` in production code:** Return structured `Result<T, RiftError>` values and surface actionable messages to the UI.
4. **Cross-Platform Awareness:** Never hardcode `/` or `\` path separators (use `std::path::PathBuf`) or assume Unix-only sockets/shells without Windows fallbacks.

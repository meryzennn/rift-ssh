# RiftSSH Development Log

This directory tracks development progress on a per-task basis. Every task or milestone adds a dated markdown file (`YYYY-MM-DD-<short-slug>.md`) and appends a row to the index below.

## Index

| Date | Task | File |
| :--- | :--- | :--- |
| 2026-12-07 | Repository setup, docs organization, devlog workflow & public GitHub repo | [2026-12-07-repo-setup-and-docs.md](2026-12-07-repo-setup-and-docs.md) |
| 2026-12-07 | Theme system specification (SPEC 1.11, ARCHITECTURE §10, roadmap tasks) | [2026-12-07-theme-system-spec.md](2026-12-07-theme-system-spec.md) |
| 2026-12-07 | Enforce LF line endings via `.gitattributes` | [2026-12-07-gitattributes-lf.md](2026-12-07-gitattributes-lf.md) |
| 2026-12-07 | Pin Rust 1.100.1 toolchain and Edition 2024 (`#1`) | [2026-12-07-pin-rust-toolchain.md](2026-12-07-pin-rust-toolchain.md) |
| 2026-12-07 | Fix nonce reuse in schema and bind column in AAD (`#2`) | [2026-12-07-fix-nonce-reuse-aad.md](2026-12-07-fix-nonce-reuse-aad.md) |
| 2026-12-07 | Align biometric unlock on OS-keychain wrapping key (`#3`) | [2026-12-07-biometric-wrapped-key.md](2026-12-07-biometric-wrapped-key.md) |
| 2026-12-07 | Replace "100% Pure Rust" claim and drop `git2` (`#5`) | [2026-12-07-native-rust-and-drop-git2.md](2026-12-07-native-rust-and-drop-git2.md) |
| 2026-12-07 | Choose `rusqlite` (`bundled`) over `sqlx` (`#6`) | [2026-12-07-choose-rusqlite.md](2026-12-07-choose-rusqlite.md) |
| 2026-12-07 | Define vault plaintext policy & encrypt snippet bodies (`#4`) | [2026-12-07-vault-plaintext-policy.md](2026-12-07-vault-plaintext-policy.md) |
| 2026-12-07 | Fix doc cross-references, root folder name & drop `flume` (`#7`) | [2026-12-07-fix-cross-references.md](2026-12-07-fix-cross-references.md) |
| 2026-12-07 | Initialize Cargo workspace, `mimalloc`, bounded Tokio & release profile (`#10`) | [2026-12-07-init-cargo-workspace.md](2026-12-07-init-cargo-workspace.md) |
| 2026-12-07 | Add GitHub Actions CI matrix & `cargo-deny` (`#8`) | [2026-12-07-github-actions-ci.md](2026-12-07-github-actions-ci.md) |
| 2026-12-07 | Spike: `iced 0.14` + `alacritty_terminal` + ConPTY RAM/CPU budget (`#9`) | [2026-12-07-spike-iced-term-budget.md](2026-12-07-spike-iced-term-budget.md) |
| 2026-12-07 | Adopt `tiny-skia` default renderer & `BoundedTokioExecutor` | [2026-12-07-tiny-skia-default-renderer.md](2026-12-07-tiny-skia-default-renderer.md) |
| 2026-12-07 | Implement `rift-crypto` (Argon2id, XChaCha20-Poly1305, Zeroizing) (`#11`) | [2026-12-07-implement-rift-crypto.md](2026-12-07-implement-rift-crypto.md) |
| 2026-12-07 | Implement `rift-vault` (`rusqlite` `bundled`, pragmas, migrations, lifecycle) (`#12`) | [2026-12-07-implement-rift-vault.md](2026-12-07-implement-rift-vault.md) |
| 2026-12-07 | Build native `iced` Vault Setup, Lock Screen & Idle Auto-Lock UI (`#13`) | [2026-12-07-vault-lock-screen-ui.md](2026-12-07-vault-lock-screen-ui.md) |
| 2026-12-07 | Implement `rift-pty` (`portable-pty`, `CancellationToken`, OS shell detection) (`#14`) | [2026-12-07-implement-rift-pty.md](2026-12-07-implement-rift-pty.md) |
| 2026-12-07 | Implement `rift-term` & native `TerminalView` widget with 16 ms coalescing (`#15`) | [2026-12-07-implement-rift-term-and-view.md](2026-12-07-implement-rift-term-and-view.md) |
| 2026-12-07 | Implement Power Manager, local-shell Sidebar & Multi-Tab Bar (`#16`) | [2026-12-07-power-manager-sidebar-tabs.md](2026-12-07-power-manager-sidebar-tabs.md) |
| 2026-12-07 | Implement Theme System, `config.toml` & Appearance Settings (`#17`) | [2026-12-07-theme-system-and-appearance.md](2026-12-07-theme-system-and-appearance.md) |

## Entry Format

Each dev log entry uses a short, consistent structure:

```markdown
# <YYYY-MM-DD> - <Short Task Title>

## Goal
What this task set out to do.

## Changes Made
- Concrete files added, moved, or modified.

## Decisions & Notes
- Important technical choices, trade-offs, or constraints.

## Verification
- Commands run and observed results.

## Next Steps
- Immediate follow-up work.
```

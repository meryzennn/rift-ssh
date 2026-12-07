## Summary

<!-- Briefly describe what this PR changes and why. -->

## Related Issues / Roadmap Phase

- Closes #
- Roadmap Phase: <!-- e.g., Phase 2 — Core SSH Engine -->

## Type of Change

- [ ] `feat`: New feature
- [ ] `fix`: Bug fix
- [ ] `perf`: CPU / RAM / latency optimization
- [ ] `security`: Security or cryptography hardening
- [ ] `refactor`: Code refactoring (no behavior change)
- [ ] `docs`: Documentation update
- [ ] `build` / `ci`: Build, dependencies, or CI/CD change

## Screenshots / Demo (if UI/UX changed)

<!-- Attach screenshots, GIFs, or terminal recordings showing the change. -->

## Resource Impact Check (Mandatory for Core / UI / Session PRs)

<!-- Measure on a `--release` build -->
- Idle RAM (RSS): `___ MB` (Target: `< 40 MB`)
- Idle CPU: `___ %` (Target: `< 0.5%`)
- Notes on memory/CPU behavior (e.g., under log flood or large SFTP transfer):

## Cross-Platform Verification

Check the platforms where this change was built and verified:

- [ ] Windows 10/11 (ConPTY / OpenSSH Agent / DX12 or Vulkan)
- [ ] macOS (Apple Silicon / Intel / Metal)
- [ ] Linux (X11 / Wayland / Vulkan or tiny-skia)
- [ ] N/A (platform-agnostic logic / docs only)

## Technical, Performance & Security Checklist

### Code Quality
- [ ] Commit messages follow Conventional Commits (`docs/CONTRIBUTING.md`)
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes (new tests added for new logic)
- [ ] `cargo build --release` succeeds cleanly
- [ ] No `.unwrap()` or `.expect()` added to production Rust code paths

### Ultra-Low CPU & RAM Invariants
- [ ] No unconditional background tick / 60 FPS spin loops added
- [ ] Timers / HUD polling / animations pause cleanly when tab or window is unfocused
- [ ] All buffers (scrollback, SFTP streaming chunks, SQLite cache) are strictly bounded
- [ ] Spawned Tokio tasks terminate cleanly via `CancellationToken` on session close

### Security Invariants
- [ ] No plaintext passwords, private keys, tokens, or decrypted vault payloads are logged or stored unencrypted
- [ ] Sensitive buffers are wrapped with `zeroize::Zeroizing`
- [ ] `docs/ROADMAP.md` / `docs/SPEC.md` / `docs/ARCHITECTURE.md` / `docs/devlog/` updated if applicable

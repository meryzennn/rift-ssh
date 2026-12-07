# 2026-12-07 - Implement Power Manager, Local-Shell Sidebar & Multi-Tab Bar (`#16`)

## Goal
Implement Phase 1 issue `#16`: add a window focus/minimize Power Manager that stops cursor blink and background redraws when unfocused/minimized, keep hidden tabs updating their terminal grid offscreen without scheduling UI repaints, and build a collapsible local-shell sidebar + keyboard-first multi-tab bar.

## Changes Made
- `crates/rift-app/src/power.rs`:
  - Implemented `PowerManager` (`on_focus_changed`, `on_window_resized`, `should_schedule_terminal_redraws`, `should_blink_cursor`, `on_blink_tick`, `reset_cursor_blink`, `is_cursor_visible`) and tab-index helpers (`next_tab_index`, `prev_tab_index`, `active_tab_after_close`) with 3 unit tests (TDD RED -> GREEN).
- `crates/rift-app/src/widgets/terminal_view.rs`:
  - Split canvas geometry caching into `grid_cache` (cells, selection, search highlights) and `cursor_cache` (cursor rectangle only) so cursor blink never invalidates or re-renders terminal text cells.
- `crates/rift-app/src/views/sidebar.rs` & `crates/rift-app/src/views/mod.rs`:
  - Built collapsible local-shell sidebar listing detected OS shells (click to open new tab), open tab count, Vault Settings / Lock footer, and keyboard shortcut legend.
- `crates/rift-app/src/views/unlock.rs`:
  - Built multi-tab bar (`TabSummary` chips with dynamic titles, active highlight, close `×`, `+` new tab, sidebar toggle `»`, `Find`, `Vault`, `Lock`) composing sidebar + main terminal workspace.
- `crates/rift-app/src/app.rs` & `crates/rift-app/src/main.rs`:
  - Upgraded single terminal to `Vec<TerminalTab>` + `active_tab: Option<usize>` where ONLY the single active visible tab subscribes to `terminal_redraw_stream` (and ONLY while `window_focused && !window_minimized`). Hidden tabs keep draining PTY bytes into `alacritty_terminal::Term` offscreen with zero UI repaints, and sync resize/exit/cache immediately upon activation or focus restore.
  - Wired cursor blink timer (`530 ms`) gated strictly by `PowerManager::should_blink_cursor`, stopping immediately on unfocus, minimize, lock, or text input focus.
  - Added full keyboard tab/sidebar shortcuts (`Ctrl+Shift+T` new tab, `Ctrl+Shift+W` close tab, `Ctrl+Tab`/`Ctrl+Shift+Tab`/`Ctrl+PageUp`/`Ctrl+PageDown` switch tab, `Alt+1..9` jump to tab, `Ctrl+Shift+B` toggle sidebar while keeping `Ctrl+B` free for `tmux`).
  - Fixed clean window close teardown (`exit_on_close_request: false` + `window::close_requests()` handler draining & shutting down every `TerminalTab` and locking the vault before `iced::exit()`, preventing ConPTY `spawn_blocking` readers from holding the process open after clicking `X`).
- `docs/ROADMAP.md` & `docs/devlog/README.md`: marked `#16` complete and indexed this devlog entry.

## Decisions & Notes
- **Dual `Canvas::Cache` (`grid_cache` + `cursor_cache`):** Isolating cursor blink onto a second tiny `Cache` eliminates full-grid software rasterization on blink ticks while focused, and unsubscribing the blink timer on unfocus/minimize drops background wakeups to zero.
- **`Ctrl+Shift+B` for sidebar toggle:** Leaves plain `Ctrl+B` untouched for `tmux` prefix and bash cursor-backward inside terminals.
- **Explicit `CloseRequested` teardown:** `iced`'s Tokio executor drop order can drop the runtime while `RiftApp` still holds live `PtySession`s; intercepting `CloseRequested` shuts down every PTY child and unblocks all ConPTY/Unix readers cleanly before `iced::exit()`.

## Verification
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`55/55` tests across all 6 crates — 17 in `rift-app`).
- `cargo build --release`: passed (`target/release/riftssh.exe` = **6.51 MiB**, `< 15 MiB` budget).
- Live `--release` verification (Windows 11 Pro, 10s idle sample):
  - Idle RSS: **22.27 MiB** (`< 40 MiB` budget) | Private: **16.64 MiB**
  - Idle CPU: **0.013%** (`< 0.5%` budget) | OS threads: **14**
  - Clean exit via `CloseMainWindow`: **PASS (exit code 0)**

## Next Steps
- Implement Phase 1 `#17`: Theme System (`docs/ARCHITECTURE.md` §10) — TOML parser, bundled themes, Light/Dark/System mode, `config.toml`, and Appearance Settings (gallery, font controls, cursor style & blink) + WCAG AA safety color contrast tests.

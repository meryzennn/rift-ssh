# 2026-12-07 - Implement `rift-term` & Native `TerminalView` Widget (`#15`)

## Goal
Implement Phase 1 issue `#15`: wrap `alacritty_terminal` with 5,000-line bounded scrollback and 16 ms dirty-frame coalescing in `rift-term`, build the custom run-batched `iced` `TerminalView` widget (TrueColor, Nerd Font/Unicode shaping, cursor, selection, copy/paste, `Ctrl+F` scrollback search), and wire live local OS shell terminals directly into the unlocked `rift-app` desktop workspace.

## Changes Made
- `Cargo.toml` & `crates/rift-term/Cargo.toml` & `crates/rift-app/Cargo.toml`:
  - Added `alacritty_terminal = { version = "0.26", default-features = false }` and enabled `iced` `"canvas"` and `"advanced"` features (zero new external crates; `tiny-skia` remains the default renderer).
  - Wired `rift-pty`, `rift-term`, and `tokio-util` into `rift-app`.
- `crates/rift-term/src/engine.rs`:
  - `TerminalEngine`: thread-safe `alacritty_terminal::Term` wrapper with `DEFAULT_SCROLLBACK_LINES = 5_000`, synchronous `TermEvent::PtyWrite` forwarding (for ConPTY DSR `\x1b[6n` -> `\x1b[1;1R` replies), async `attach_byte_stream` session worker, `viewport_to_point`, selection start/update/clear/extract, `scroll_to_line`, and full-history `search_scrollback` (literal escaping + regex + case-sensitivity toggle via `RegexIter`).
  - `spawn_coalescer`: leading-edge + trailing-edge frame coalescer parked on `tokio::sync::Notify` (0 wakeups/0% CPU at rest, `< 10 ms` leading-edge keystroke latency, strictly capped at `<= 1` redraw per 16 ms during floods).
- `crates/rift-term/src/color.rs`:
  - `TerminalPalette` (`rift_dark` default) resolving 24-bit TrueColor, full ANSI 16 named + dim colors, xterm 216-color cube, and 24 grayscale steps.
- `crates/rift-term/src/input.rs`:
  - Pure Rust VT/xterm keyboard encoder (`encode_key` supporting `TermMode::APP_CURSOR`, xterm modifier parameters, Ctrl/Alt combos, F1–F12) and bracketed-paste sanitizer (`encode_paste`, stripping nested `\x1b[201~` end markers).
- `crates/rift-term/src/lib.rs`: 9 TDD unit/integration tests covering bounded 5,000-line scrollback, DSR `PtyWrite` reply, idle zero-redraw + burst coalescing, `< 10 ms` leading-edge keystroke latency, heavy 8,000-line flood ceiling, literal/regex scrollback search, selection extraction, keyboard/paste encoding, and TrueColor/256-color palette resolution.
- `crates/rift-app/src/widgets/terminal_view.rs` & `mod.rs`:
  - Custom `iced::widget::Canvas` `TerminalView` widget with `CellMetrics::measure` (sub-pixel accurate advance width via `cosmic-text`'s shared global font/glyph atlas), run-batched background spans and foreground text runs (`Shaping::Advanced` for Nerd Font/Unicode fallback), wide-char alignment, selection + search match highlighting, cursor shapes, scrollback indicator pill, single/double/triple-click selection, right-click copy/paste, wheel scroll, auto-resize on layout bounds changes, and zero hover overhead.
- `crates/rift-app/src/app.rs`, `crates/rift-app/src/views/unlock.rs`, `crates/rift-app/src/main.rs`:
  - Auto-detect OS shells off-thread on boot and auto-spawn the default shell immediately upon vault unlock.
  - Added compact workspace toolbar with OS shell switcher pills, `Ctrl+F` scrollback search bar (`Aa`, `.*`, `Prev`/`Next`, `Esc`), collapsible Vault Security drawer, and `Ctrl+Shift+L` lock shortcut (freeing `Ctrl+L` for terminal clear screen).
  - Isolated keyboard input when search or Vault Change Password inputs are active so passwords can never leak into the terminal, and bound the coalescer subscription to a `child_token().drop_guard()` so locking stops terminal redraws cleanly without killing background shells.
- `docs/ROADMAP.md` & `docs/devlog/README.md`: marked `#15` complete and indexed this devlog entry.

## Decisions & Notes
- **Leading-edge + trailing-edge coalescing:** Sleeping unconditionally before the first frame would add 16 ms to every idle keystroke. Using `last_emit.elapsed() < 16ms` achieves both `< 10 ms` keystroke-to-render latency (verified in unit tests) and a hard 60 Hz redraw cap under sustained log floods, while parking on `Notify` for 0% CPU at rest.
- **Lock shortcut moved from `Ctrl+L` to `Ctrl+Shift+L`:** Preserves standard terminal `Ctrl+L` (clear screen) inside bash/PowerShell while keeping one-chord keyboard vault locking.
- **Bracketed paste injection defense:** `encode_paste` strips `\x1b[200~` and `\x1b[201~` before wrapping when `TermMode::BRACKETED_PASTE` is active.

## Verification
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`51/51` tests across `rift-app` 13, `rift-core` 1, `rift-crypto` 14, `rift-pty` 7, `rift-term` 9, `rift-vault` 7).
- `cargo test -p rift-term --release`: passed (`9/9` in `0.25s`, including 8,000-line flood coalescing & scrollback cap).
- `cargo build --release`: passed (`target/release/riftssh.exe` = **6.46 MiB**, budget `< 15 MiB`).
- Live `--release` launch verification (Windows 11 Pro, temp `RIFTSSH_VAULT_PATH`, 10s idle sample):
  - Idle RSS: **22.27 MiB** (`< 40 MiB` budget) | Private: **16.46 MiB**
  - Idle CPU: **0.073%** (`< 0.5%` budget)
  - OS threads: **14**
- Dependency license audit via `cargo metadata`: all newly active crates use MIT / Apache-2.0 / Zlib / Apache-2.0 WITH LLVM-exception, compliant with `deny.toml`.

## Next Steps
- Implement Phase 1 `#16`: Window Focus/Minimize Power Manager + basic sidebar and multi-tab bar.

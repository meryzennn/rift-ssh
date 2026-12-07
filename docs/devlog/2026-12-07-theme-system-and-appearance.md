# 2026-12-07 - Implement Theme System, `config.toml` & Appearance Settings (`#17`)

## Goal
Implement Phase 1 issue `#17` (final Phase 1 milestone task): build the unified TOML theme system (`docs/SPEC.md` §1.11, `docs/ARCHITECTURE.md` §10), bundle all 12 built-in themes via `include_str!`, support Light/Dark/System appearance mode persisted in plaintext `config.toml` (loaded before vault unlock), wire Appearance Settings (theme gallery with live preview swatches, font family/size/line height, cursor style & blink), and lock fixed safety colors outside themes with verified WCAG AA contrast.

## Changes Made
- `Cargo.toml` & `crates/rift-app/Cargo.toml`: added `toml = "0.8"` and enabled `serde` in `rift-app`.
- `crates/rift-app/themes/*.toml`: added all 12 bundled themes using Alacritty-compatible `[colors]` + `[meta]` + `[ui]` format:
  - `rift-dark.toml`, `rift-light.toml`, `dracula.toml`, `nord.toml`, `solarized-dark.toml`, `solarized-light.toml`, `gruvbox-dark.toml`, `gruvbox-light.toml`, `catppuccin-mocha.toml`, `catppuccin-latte.toml`, `tokyo-night.toml`, `kanagawa.toml`.
- `crates/rift-app/src/theme.rs`:
  - Strict TOML theme model & parser rejecting invalid `#RRGGBB` hex colors and unknown variants with `RiftError::Theme`, and deriving `UiPalette` from `[colors]` automatically when `[ui]` is omitted (so unmodified Alacritty themes load directly).
  - Reuses built-in `iced::Theme` variants (`Dracula`, `Nord`, `SolarizedDark/Light`, `GruvboxDark/Light`, `CatppuccinMocha/Latte`, `TokyoNight`, `KanagawaWave`) and uses `Theme::custom` for Rift Dark/Light and custom user themes.
  - Added `scan_custom_themes_dir` / `build_theme_catalog` reading only `[meta]` headers from `<config dir>/themes/*.toml` on demand (zero file watcher, 0% idle CPU).
  - Defined fixed `safety` constants (`PROD_BADGE`, `STAGING_BADGE`, `DEV_BADGE`, `LAB_BADGE`, `BROADCAST_BANNER`, `MITM_ALERT`) outside the theme system with exact WCAG 2.1 contrast ratio helper (`wcag_contrast_ratio`).
- `crates/rift-app/src/config.rs`:
  - Implemented plaintext `AppearanceConfig` (`theme_mode`, `dark_theme`, `light_theme`, `font_family`, `font_size`, `line_height`, `cursor_style`, `cursor_blink`) stored at `<config dir>/config.toml` (sibling of `vault.db`, overridable via `RIFTSSH_CONFIG_PATH`), with range clamping and bounded font-family interning.
- `crates/rift-app/src/views/appearance.rs`, `sidebar.rs`, `unlock.rs`, `widgets/terminal_view.rs`, `power.rs`, `app.rs`:
  - Loaded `config.toml` at boot prior to vault unlock so Setup & Lock screens reflect the active theme from frame 1.
  - Wired event-driven `iced::system::theme()` and `iced::system::theme_changes()` when `ThemeMode::System` is active (0% idle CPU).
  - Refactored Setup, Lock, Sidebar, Tab Bar, Search Bar, Vault Drawer, and Appearance Panel to consume live `UiPalette` dynamically; switching themes clears only the active visible tab's caches once without rebuilding the glyph atlas.
  - Built Appearance Settings gallery (4-column live swatch cards, Dark/Light/System mode, manual `Reload Custom Themes`, monospace/Nerd Font presets, size `-`/`+`, line height, Block/Beam/Underline cursor style, cursor blink toggle, and fixed WCAG AA safety badge preview).
- `docs/ROADMAP.md` & `docs/devlog/README.md`: marked `#17` complete (100% of Phase 1 tasks complete) and indexed this devlog entry.

## Decisions & Notes
- **WCAG AA safety badge calibration:** Calibrated all 6 fixed safety badge backgrounds into relative luminance `L ∈ [0.22, 0.24]` with deep ink foreground `#090d14`, guaranteeing both `>= 4.5:1` text contrast (`5.1–5.4:1`) AND `>= 3.0:1` badge-to-surface contrast (`3.25–4.74:1`) against every bundled dark (`Nord`, `Dracula`, `Rift Dark`, etc.) and light (`Catppuccin Latte`, `Solarized Light`, `Rift Light`, etc.) theme background.
- **Lazy gallery previews:** Bundled theme TOML strings are embedded via `include_str!` and only parsed when selected or when opening the Appearance gallery, keeping cold startup and idle memory minimal.

## Verification
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings).
- `cargo test --workspace`: passed (`61/61` tests across all 6 crates — 23 in `rift-app`, including all 12 bundled theme parse tests, invalid hex/variant rejection, Alacritty-only derivation, custom dir scan, `config.toml` round-trip, and WCAG AA contrast assertions across all 6 safety styles × 12 bundled themes).
- `cargo build --release`: passed (`target/release/riftssh.exe` = **6.87 MiB**, `< 15 MiB` budget).
- Live `--release` check (Windows 11 Pro, 10s idle sample):
  - Idle RSS: **22.48 MiB** (`< 40 MiB` budget) | Private: **16.70 MiB**
  - Idle CPU: **0.039%** (`< 0.5%` budget) | OS threads: **14**
  - Clean exit via `CloseMainWindow`: **PASS (exit code 0)**

## Next Steps
- Phase 1 is 100% complete! Split Phase 2 epic (`#18`: `rift-ssh` via `russh`, TOFU `known_hosts`, Host/Group CRUD, Key Manager, OS SSH Agent, Split Panes, Command Palette, `.cast` recorder, per-host theme override & `.itermcolors` import) into focused issues and begin Phase 2.

# 2026-12-07 - Theme System Specification

## Goal
Expand the one-line theme mention into a full Themes & Appearance spec, similar to what Termius users expect.

## Changes Made
- `docs/SPEC.md`: added section 1.11 Themes & Appearance (bundled themes, Light/Dark/System, per-host override, custom import, appearance settings, fixed safety colors); the Terminal Productivity bullet now points to it.
- `docs/ARCHITECTURE.md`: added section 10 Theme System (TOML format, storage & loading, CPU/RAM rendering rules), the `toml`/`plist` crate row, and a Config Dir row in the OS matrix.
- `docs/ROADMAP.md`: Phase 1 theme engine task + acceptance criterion; Phase 2 per-host override, import, and Command Palette task.
- `README.md`: Themes & Appearance feature highlight.

## Decisions & Notes
- One theme file covers both app UI and terminal colors; the terminal section reuses the Alacritty `[colors]` layout so existing Alacritty themes import without conversion.
- Theme selection lives in plaintext `config.toml`, not the vault, because the unlock screen must be themed before decryption. Themes hold no secrets.
- Bundled themes that `iced` already ships reuse its built-in `Theme` variants instead of duplicating palettes.
- Safety colors (environment badges, broadcast banner, MITM alert) are outside the theme system so warnings cannot be themed away.
- No file watcher on the themes folder; a manual reload keeps idle CPU at 0.

## Verification
- Docs only; no code exists yet. Cross-references (SPEC 1.11, ARCHITECTURE §10, `hosts.theme_override`) checked by reading.

## Next Steps
- Implement the Phase 1 theme task after the `rift-term` TerminalView renderer exists.

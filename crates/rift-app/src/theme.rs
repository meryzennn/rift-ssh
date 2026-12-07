use std::path::{Path, PathBuf};

use iced::{Color, Theme};
use rift_core::{Result, RiftError};
use rift_term::{Rgb, TerminalPalette};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeVariant {
    Dark,
    Light,
}

impl ThemeVariant {
    fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            other => Err(RiftError::Theme(format!(
                "unknown theme variant '{other}' (expected 'dark' or 'light')"
            ))),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPalette {
    pub bg_window: Color,
    pub bg_card: Color,
    pub bg_input: Color,
    pub border_subtle: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_text: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
}

#[derive(Debug, Clone)]
pub struct RiftTheme {
    pub name: String,
    pub variant: ThemeVariant,
    pub ui: UiPalette,
    pub terminal: TerminalPalette,
    pub iced_theme: Theme,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSummary {
    pub name: String,
    pub variant: ThemeVariant,
    pub source: ThemeSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeSource {
    Bundled(&'static str),
    CustomFile(PathBuf),
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePreview {
    pub bg: Color,
    pub fg: Color,
    pub accent: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
}

/// Fixed safety colors kept outside the theme system so warnings can never be themed away.
pub mod safety {
    use rift_term::Rgb;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SafetyStyle {
        pub label: &'static str,
        pub bg: Rgb,
        pub fg: Rgb,
    }

    pub const PROD_BADGE: SafetyStyle = SafetyStyle {
        label: "PROD",
        bg: Rgb::new(0xf0, 0x46, 0x54),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };
    pub const STAGING_BADGE: SafetyStyle = SafetyStyle {
        label: "STAGING",
        bg: Rgb::new(0xc2, 0x70, 0x00),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };
    pub const DEV_BADGE: SafetyStyle = SafetyStyle {
        label: "DEV",
        bg: Rgb::new(0x14, 0x96, 0x62),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };
    pub const LAB_BADGE: SafetyStyle = SafetyStyle {
        label: "LAB",
        bg: Rgb::new(0x14, 0x90, 0xb8),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };
    pub const BROADCAST_BANNER: SafetyStyle = SafetyStyle {
        label: "BROADCAST",
        bg: Rgb::new(0xd6, 0x5d, 0x0a),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };
    pub const MITM_ALERT: SafetyStyle = SafetyStyle {
        label: "MITM",
        bg: Rgb::new(0xee, 0x40, 0x4f),
        fg: Rgb::new(0x09, 0x0d, 0x14),
    };

    pub const ALL_SAFETY_STYLES: [SafetyStyle; 6] = [
        PROD_BADGE,
        STAGING_BADGE,
        DEV_BADGE,
        LAB_BADGE,
        BROADCAST_BANNER,
        MITM_ALERT,
    ];
}

const BUNDLED_THEMES: &[(&str, ThemeVariant, &str)] = &[
    (
        "Rift Dark",
        ThemeVariant::Dark,
        include_str!("../themes/rift-dark.toml"),
    ),
    (
        "Rift Light",
        ThemeVariant::Light,
        include_str!("../themes/rift-light.toml"),
    ),
    (
        "Dracula",
        ThemeVariant::Dark,
        include_str!("../themes/dracula.toml"),
    ),
    (
        "Nord",
        ThemeVariant::Dark,
        include_str!("../themes/nord.toml"),
    ),
    (
        "Solarized Dark",
        ThemeVariant::Dark,
        include_str!("../themes/solarized-dark.toml"),
    ),
    (
        "Solarized Light",
        ThemeVariant::Light,
        include_str!("../themes/solarized-light.toml"),
    ),
    (
        "Gruvbox Dark",
        ThemeVariant::Dark,
        include_str!("../themes/gruvbox-dark.toml"),
    ),
    (
        "Gruvbox Light",
        ThemeVariant::Light,
        include_str!("../themes/gruvbox-light.toml"),
    ),
    (
        "Catppuccin Mocha",
        ThemeVariant::Dark,
        include_str!("../themes/catppuccin-mocha.toml"),
    ),
    (
        "Catppuccin Latte",
        ThemeVariant::Light,
        include_str!("../themes/catppuccin-latte.toml"),
    ),
    (
        "Tokyo Night",
        ThemeVariant::Dark,
        include_str!("../themes/tokyo-night.toml"),
    ),
    (
        "Kanagawa",
        ThemeVariant::Dark,
        include_str!("../themes/kanagawa.toml"),
    ),
];

#[derive(Deserialize)]
struct RawMetaOnly {
    meta: RawMeta,
}

#[derive(Deserialize)]
struct RawThemeFile {
    meta: RawMeta,
    ui: Option<RawUi>,
    colors: RawColors,
}

#[derive(Deserialize)]
struct RawMeta {
    name: String,
    variant: String,
}

#[derive(Deserialize)]
struct RawUi {
    background: Option<String>,
    text: Option<String>,
    primary: Option<String>,
    success: Option<String>,
    warning: Option<String>,
    danger: Option<String>,
}

#[derive(Deserialize)]
struct RawColors {
    primary: RawPrimaryColors,
    cursor: Option<RawCursorColors>,
    selection: Option<RawSelectionColors>,
    normal: RawAnsiColors,
    bright: RawAnsiColors,
}

#[derive(Deserialize)]
struct RawPrimaryColors {
    background: String,
    foreground: String,
}

#[derive(Deserialize)]
struct RawCursorColors {
    cursor: String,
    #[allow(dead_code)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct RawSelectionColors {
    background: String,
    #[allow(dead_code)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct RawAnsiColors {
    black: String,
    red: String,
    green: String,
    yellow: String,
    blue: String,
    magenta: String,
    cyan: String,
    white: String,
}

pub fn bundled_theme_summaries() -> Vec<ThemeSummary> {
    BUNDLED_THEMES
        .iter()
        .map(|(name, variant, raw)| ThemeSummary {
            name: (*name).to_owned(),
            variant: *variant,
            source: ThemeSource::Bundled(raw),
        })
        .collect()
}

/// Scans `<config dir>/themes/*.toml`, parsing only `[meta]` headers (no file watcher).
pub fn scan_custom_themes_dir(dir: &Path) -> Vec<ThemeSummary> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(header) = toml::from_str::<RawMetaOnly>(&raw) else {
            continue;
        };
        let Ok(variant) = ThemeVariant::parse(&header.meta.variant) else {
            continue;
        };
        let name = header.meta.name.trim();
        if name.is_empty() {
            continue;
        }
        found.push(ThemeSummary {
            name: name.to_owned(),
            variant,
            source: ThemeSource::CustomFile(path),
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

pub fn build_theme_catalog(custom_dir: &Path) -> Vec<ThemeSummary> {
    let mut catalog = bundled_theme_summaries();
    for custom in scan_custom_themes_dir(custom_dir) {
        if let Some(existing) = catalog.iter_mut().find(|t| t.name == custom.name) {
            *existing = custom;
        } else {
            catalog.push(custom);
        }
    }
    catalog
}

pub fn load_theme_by_name(name: &str, catalog: &[ThemeSummary]) -> Result<RiftTheme> {
    let summary = catalog
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| RiftError::Theme(format!("theme '{name}' not found")))?;

    match &summary.source {
        ThemeSource::Bundled(raw) => parse_theme_toml(raw),
        ThemeSource::CustomFile(path) => {
            let content = std::fs::read_to_string(path).map_err(|e| {
                RiftError::Theme(format!("failed to read theme {}: {e}", path.display()))
            })?;
            parse_theme_toml(&content)
        }
    }
}

pub fn load_theme_or_default(name: &str, catalog: &[ThemeSummary]) -> RiftTheme {
    load_theme_by_name(name, catalog)
        .or_else(|_| parse_theme_toml(BUNDLED_THEMES[0].2))
        .unwrap_or_else(|_| fallback_rift_dark())
}

pub fn preview_for_summary(summary: &ThemeSummary) -> Option<ThemePreview> {
    let loaded = match &summary.source {
        ThemeSource::Bundled(raw) => parse_theme_toml(raw).ok()?,
        ThemeSource::CustomFile(path) => {
            let raw = std::fs::read_to_string(path).ok()?;
            parse_theme_toml(&raw).ok()?
        }
    };
    Some(ThemePreview {
        bg: loaded.ui.bg_window,
        fg: loaded.ui.text_primary,
        accent: loaded.ui.accent,
        red: rgb_to_color(loaded.terminal.ansi[1]),
        green: rgb_to_color(loaded.terminal.ansi[2]),
        yellow: rgb_to_color(loaded.terminal.ansi[3]),
    })
}

pub fn parse_theme_toml(toml_str: &str) -> Result<RiftTheme> {
    let raw: RawThemeFile =
        toml::from_str(toml_str).map_err(|e| RiftError::Theme(format!("invalid TOML: {e}")))?;

    let name = raw.meta.name.trim().to_owned();
    if name.is_empty() {
        return Err(RiftError::Theme("theme meta.name cannot be empty".into()));
    }
    let variant = ThemeVariant::parse(&raw.meta.variant)?;

    let term_bg = parse_hex_rgb(&raw.colors.primary.background)?;
    let term_fg = parse_hex_rgb(&raw.colors.primary.foreground)?;
    let cursor = match &raw.colors.cursor {
        Some(c) => parse_hex_rgb(&c.cursor)?,
        None => term_fg,
    };
    let selection_bg = match &raw.colors.selection {
        Some(s) => parse_hex_rgb(&s.background)?,
        None => blend_rgb(term_bg, term_fg, 0.22),
    };

    let ansi = [
        parse_hex_rgb(&raw.colors.normal.black)?,
        parse_hex_rgb(&raw.colors.normal.red)?,
        parse_hex_rgb(&raw.colors.normal.green)?,
        parse_hex_rgb(&raw.colors.normal.yellow)?,
        parse_hex_rgb(&raw.colors.normal.blue)?,
        parse_hex_rgb(&raw.colors.normal.magenta)?,
        parse_hex_rgb(&raw.colors.normal.cyan)?,
        parse_hex_rgb(&raw.colors.normal.white)?,
        parse_hex_rgb(&raw.colors.bright.black)?,
        parse_hex_rgb(&raw.colors.bright.red)?,
        parse_hex_rgb(&raw.colors.bright.green)?,
        parse_hex_rgb(&raw.colors.bright.yellow)?,
        parse_hex_rgb(&raw.colors.bright.blue)?,
        parse_hex_rgb(&raw.colors.bright.magenta)?,
        parse_hex_rgb(&raw.colors.bright.cyan)?,
        parse_hex_rgb(&raw.colors.bright.white)?,
    ];

    let search_match_bg = match variant {
        ThemeVariant::Dark => blend_rgb(term_bg, ansi[3], 0.35),
        ThemeVariant::Light => blend_rgb(term_bg, ansi[3], 0.30),
    };
    let search_active_bg = match variant {
        ThemeVariant::Dark => blend_rgb(term_bg, ansi[3], 0.70),
        ThemeVariant::Light => blend_rgb(term_bg, ansi[3], 0.58),
    };

    let terminal = TerminalPalette {
        background: term_bg,
        foreground: term_fg,
        cursor,
        selection_bg,
        search_match_bg,
        search_active_bg,
        ansi,
    };

    let ui_raw = raw.ui.as_ref();
    let ui_bg = optional_hex(ui_raw.and_then(|u| u.background.as_deref()), term_bg)?;
    let ui_text = optional_hex(ui_raw.and_then(|u| u.text.as_deref()), term_fg)?;
    let ui_primary = optional_hex(ui_raw.and_then(|u| u.primary.as_deref()), ansi[4])?;
    let ui_success = optional_hex(ui_raw.and_then(|u| u.success.as_deref()), ansi[2])?;
    let ui_warning = optional_hex(ui_raw.and_then(|u| u.warning.as_deref()), ansi[3])?;
    let ui_danger = optional_hex(ui_raw.and_then(|u| u.danger.as_deref()), ansi[1])?;

    let (bg_card, bg_input, border_subtle, accent_hover) = match variant {
        ThemeVariant::Dark => (
            blend_rgb(ui_bg, ui_text, 0.055),
            blend_rgb(ui_bg, Rgb::new(0, 0, 0), 0.18),
            blend_rgb(ui_bg, ui_text, 0.16),
            blend_rgb(ui_primary, Rgb::new(255, 255, 255), 0.16),
        ),
        ThemeVariant::Light => (
            blend_rgb(ui_bg, ui_text, 0.045),
            blend_rgb(ui_bg, Rgb::new(255, 255, 255), 0.45),
            blend_rgb(ui_bg, ui_text, 0.18),
            blend_rgb(ui_primary, Rgb::new(0, 0, 0), 0.14),
        ),
    };
    let text_muted = blend_rgb(ui_text, ui_bg, 0.36);
    let accent_text = if wcag_contrast_ratio(Rgb::new(255, 255, 255), ui_primary)
        >= wcag_contrast_ratio(Rgb::new(15, 20, 30), ui_primary)
    {
        Rgb::new(255, 255, 255)
    } else {
        Rgb::new(15, 20, 30)
    };

    let ui = UiPalette {
        bg_window: rgb_to_color(ui_bg),
        bg_card: rgb_to_color(bg_card),
        bg_input: rgb_to_color(bg_input),
        border_subtle: rgb_to_color(border_subtle),
        text_primary: rgb_to_color(ui_text),
        text_muted: rgb_to_color(text_muted),
        accent: rgb_to_color(ui_primary),
        accent_hover: rgb_to_color(accent_hover),
        accent_text: rgb_to_color(accent_text),
        success: rgb_to_color(ui_success),
        warning: rgb_to_color(ui_warning),
        danger: rgb_to_color(ui_danger),
    };

    let iced_theme = map_iced_theme(&name, &ui);

    Ok(RiftTheme {
        name,
        variant,
        ui,
        terminal,
        iced_theme,
    })
}

fn optional_hex(raw: Option<&str>, fallback: Rgb) -> Result<Rgb> {
    match raw {
        Some(hex) => parse_hex_rgb(hex),
        None => Ok(fallback),
    }
}

fn map_iced_theme(name: &str, ui: &UiPalette) -> Theme {
    match name {
        "Dracula" => Theme::Dracula,
        "Nord" => Theme::Nord,
        "Solarized Dark" => Theme::SolarizedDark,
        "Solarized Light" => Theme::SolarizedLight,
        "Gruvbox Dark" => Theme::GruvboxDark,
        "Gruvbox Light" => Theme::GruvboxLight,
        "Catppuccin Mocha" => Theme::CatppuccinMocha,
        "Catppuccin Latte" => Theme::CatppuccinLatte,
        "Tokyo Night" => Theme::TokyoNight,
        "Kanagawa" => Theme::KanagawaWave,
        other => Theme::custom(
            other.to_owned(),
            iced::theme::Palette {
                background: ui.bg_window,
                text: ui.text_primary,
                primary: ui.accent,
                success: ui.success,
                warning: ui.warning,
                danger: ui.danger,
            },
        ),
    }
}

pub fn parse_hex_rgb(hex: &str) -> Result<Rgb> {
    let trimmed = hex.trim();
    let Some(digits) = trimmed.strip_prefix('#') else {
        return Err(RiftError::Theme(format!(
            "invalid hex color '{trimmed}': must start with '#'"
        )));
    };
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RiftError::Theme(format!(
            "invalid hex color '{trimmed}': expected #RRGGBB"
        )));
    }
    let r = u8::from_str_radix(&digits[0..2], 16)
        .map_err(|_| RiftError::Theme(format!("invalid red channel in '{trimmed}'")))?;
    let g = u8::from_str_radix(&digits[2..4], 16)
        .map_err(|_| RiftError::Theme(format!("invalid green channel in '{trimmed}'")))?;
    let b = u8::from_str_radix(&digits[4..6], 16)
        .map_err(|_| RiftError::Theme(format!("invalid blue channel in '{trimmed}'")))?;
    Ok(Rgb::new(r, g, b))
}

/// Computes the WCAG 2.1 contrast ratio between two sRGB colors (`1.0` to `21.0`).
pub fn wcag_contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(rgb: Rgb) -> f64 {
    let r = linearize_channel(rgb.r);
    let g = linearize_channel(rgb.g);
    let b = linearize_channel(rgb.b);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn linearize_channel(channel: u8) -> f64 {
    let s = f64::from(channel) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn blend_rgb(base: Rgb, target: Rgb, factor: f32) -> Rgb {
    let t = factor.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 {
        ((f32::from(a) * (1.0 - t)) + (f32::from(b) * t))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(
        mix(base.r, target.r),
        mix(base.g, target.g),
        mix(base.b, target.b),
    )
}

fn rgb_to_color(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.r, rgb.g, rgb.b)
}

fn fallback_rift_dark() -> RiftTheme {
    let terminal = TerminalPalette::rift_dark();
    let ui = UiPalette {
        bg_window: Color::from_rgb8(0x13, 0x16, 0x1d),
        bg_card: Color::from_rgb8(0x1b, 0x1f, 0x2a),
        bg_input: Color::from_rgb8(0x10, 0x13, 0x1a),
        border_subtle: Color::from_rgb8(0x2d, 0x35, 0x47),
        text_primary: Color::from_rgb8(0xe6, 0xeb, 0xf5),
        text_muted: Color::from_rgb8(0x9a, 0xa6, 0xbd),
        accent: Color::from_rgb8(0x5b, 0x8e, 0xf4),
        accent_hover: Color::from_rgb8(0x6e, 0x9e, 0xfa),
        accent_text: Color::WHITE,
        success: Color::from_rgb8(0x3d, 0xd6, 0x8c),
        warning: Color::from_rgb8(0xf2, 0xb8, 0x4b),
        danger: Color::from_rgb8(0xf2, 0x6b, 0x7a),
    };
    RiftTheme {
        name: "Rift Dark".into(),
        variant: ThemeVariant::Dark,
        iced_theme: map_iced_theme("Rift Dark", &ui),
        ui,
        terminal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_theme_parses_cleanly_and_maps_builtin_iced_variants() {
        let summaries = bundled_theme_summaries();
        assert_eq!(summaries.len(), 12);

        for summary in &summaries {
            let parsed = load_theme_by_name(&summary.name, &summaries)
                .unwrap_or_else(|e| panic!("failed to parse bundled theme {}: {e}", summary.name));
            assert_eq!(parsed.name, summary.name);
            assert_eq!(parsed.variant, summary.variant);
            assert!(preview_for_summary(summary).is_some());
        }

        assert_eq!(
            load_theme_by_name("Dracula", &summaries)
                .unwrap()
                .iced_theme,
            Theme::Dracula
        );
        assert_eq!(
            load_theme_by_name("Nord", &summaries).unwrap().iced_theme,
            Theme::Nord
        );
        assert_eq!(
            load_theme_by_name("Solarized Dark", &summaries)
                .unwrap()
                .iced_theme,
            Theme::SolarizedDark
        );
        assert_eq!(
            load_theme_by_name("Solarized Light", &summaries)
                .unwrap()
                .iced_theme,
            Theme::SolarizedLight
        );
        assert_eq!(
            load_theme_by_name("Gruvbox Dark", &summaries)
                .unwrap()
                .iced_theme,
            Theme::GruvboxDark
        );
        assert_eq!(
            load_theme_by_name("Gruvbox Light", &summaries)
                .unwrap()
                .iced_theme,
            Theme::GruvboxLight
        );
        assert_eq!(
            load_theme_by_name("Catppuccin Mocha", &summaries)
                .unwrap()
                .iced_theme,
            Theme::CatppuccinMocha
        );
        assert_eq!(
            load_theme_by_name("Catppuccin Latte", &summaries)
                .unwrap()
                .iced_theme,
            Theme::CatppuccinLatte
        );
        assert_eq!(
            load_theme_by_name("Tokyo Night", &summaries)
                .unwrap()
                .iced_theme,
            Theme::TokyoNight
        );
        assert_eq!(
            load_theme_by_name("Kanagawa", &summaries)
                .unwrap()
                .iced_theme,
            Theme::KanagawaWave
        );

        let rift_dark = load_theme_by_name("Rift Dark", &summaries).unwrap();
        assert!(matches!(rift_dark.iced_theme, Theme::Custom(_)));
        let rift_light = load_theme_by_name("Rift Light", &summaries).unwrap();
        assert!(matches!(rift_light.iced_theme, Theme::Custom(_)));
    }

    #[test]
    fn parser_rejects_invalid_hex_and_unknown_variant_with_theme_error() {
        assert!(matches!(parse_hex_rgb("123456"), Err(RiftError::Theme(_))));
        assert!(matches!(parse_hex_rgb("#fff"), Err(RiftError::Theme(_))));
        assert!(matches!(parse_hex_rgb("#zzzzzz"), Err(RiftError::Theme(_))));
        assert_eq!(
            parse_hex_rgb("#1a2b3c").unwrap(),
            Rgb::new(0x1a, 0x2b, 0x3c)
        );

        let bad_variant = r##"
[meta]
name = "Bad"
variant = "neon"

[colors.primary]
background = "#111111"
foreground = "#eeeeee"

[colors.cursor]
cursor = "#ffffff"
text = "#000000"

[colors.selection]
background = "#333333"
text = "#eeeeee"

[colors.normal]
black = "#000000"
red = "#ff0000"
green = "#00ff00"
yellow = "#ffff00"
blue = "#0000ff"
magenta = "#ff00ff"
cyan = "#00ffff"
white = "#ffffff"

[colors.bright]
black = "#555555"
red = "#ff5555"
green = "#55ff55"
yellow = "#ffff55"
blue = "#5555ff"
magenta = "#ff55ff"
cyan = "#55ffff"
white = "#ffffff"
"##;
        assert!(matches!(
            parse_theme_toml(bad_variant),
            Err(RiftError::Theme(_))
        ));
    }

    #[test]
    fn parser_derives_ui_palette_from_alacritty_colors_when_ui_section_omitted() {
        let alacritty_only = r##"
[meta]
name = "Minimal Alacritty"
variant = "dark"

[colors.primary]
background = "#10141c"
foreground = "#d8dee9"

[colors.cursor]
cursor = "#88c0d0"
text = "#10141c"

[colors.selection]
background = "#2e3440"
text = "#eceff4"

[colors.normal]
black = "#1b202b"
red = "#bf616a"
green = "#a3be8c"
yellow = "#ebcb8b"
blue = "#81a1c1"
magenta = "#b48ead"
cyan = "#88c0d0"
white = "#e5e9f0"

[colors.bright]
black = "#4c566a"
red = "#d06f79"
green = "#b1d196"
yellow = "#f0d399"
blue = "#88c0d0"
magenta = "#c895bf"
cyan = "#8fbcbb"
white = "#eceff4"
"##;
        let parsed = parse_theme_toml(alacritty_only).unwrap();
        assert_eq!(parsed.name, "Minimal Alacritty");
        assert_eq!(parsed.terminal.background, Rgb::new(0x10, 0x14, 0x1c));
    }

    #[test]
    fn safety_colors_maintain_wcag_aa_contrast_on_every_bundled_theme() {
        let summaries = bundled_theme_summaries();
        assert_eq!(summaries.len(), 12);

        for summary in &summaries {
            let theme = load_theme_by_name(&summary.name, &summaries).unwrap();
            let theme_bg = theme.terminal.background;
            for style in safety::ALL_SAFETY_STYLES {
                let text_ratio = wcag_contrast_ratio(style.fg, style.bg);
                assert!(
                    text_ratio >= 4.5,
                    "safety {} text contrast {text_ratio:.2} < 4.5:1",
                    style.label
                );
                let surface_ratio = wcag_contrast_ratio(style.bg, theme_bg);
                assert!(
                    surface_ratio >= 3.0,
                    "safety {} badge contrast {surface_ratio:.2} < 3.0:1 against {} ({theme_bg:?})",
                    style.label,
                    theme.name
                );
            }
        }
    }

    #[test]
    fn scans_custom_themes_directory_and_loads_selected_theme() {
        let dir = std::env::temp_dir().join(format!("riftssh_themes_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let custom_toml = BUNDLED_THEMES[0]
            .2
            .replace("name = \"Rift Dark\"", "name = \"My Custom Ocean\"");
        std::fs::write(dir.join("ocean.toml"), custom_toml).unwrap();
        std::fs::write(dir.join("broken.toml"), "not valid toml [[[").unwrap();

        let catalog = build_theme_catalog(&dir);
        assert_eq!(catalog.len(), 13);
        let loaded = load_theme_by_name("My Custom Ocean", &catalog).unwrap();
        assert_eq!(loaded.name, "My Custom Ocean");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

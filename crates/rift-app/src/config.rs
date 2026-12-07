use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use iced::Font;
use rift_core::{Result, RiftError};
use serde::{Deserialize, Serialize};

pub const MIN_FONT_SIZE: f32 = 9.0;
pub const MAX_FONT_SIZE: f32 = 28.0;
pub const MIN_LINE_HEIGHT: f32 = 1.0;
pub const MAX_LINE_HEIGHT: f32 = 1.8;

pub const FONT_PRESETS: &[(&str, &str)] = &[
    ("System Monospace", "monospace"),
    ("Cascadia Mono", "Cascadia Mono"),
    ("Consolas", "Consolas"),
    ("JetBrainsMono Nerd Font", "JetBrainsMono Nerd Font"),
    ("FiraCode Nerd Font", "FiraCode Nerd Font"),
    ("MesloLGS NF", "MesloLGS NF"),
    ("DejaVu Sans Mono", "DejaVu Sans Mono"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStylePref {
    Block,
    Beam,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme_mode: ThemeMode,
    pub dark_theme: String,
    pub light_theme: String,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub cursor_style: CursorStylePref,
    pub cursor_blink: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            dark_theme: "Rift Dark".into(),
            light_theme: "Rift Light".into(),
            font_family: "monospace".into(),
            font_size: 14.0,
            line_height: 1.28,
            cursor_style: CursorStylePref::Block,
            cursor_blink: true,
        }
    }
}

impl AppearanceConfig {
    pub fn normalized(mut self) -> Self {
        if self.dark_theme.trim().is_empty() {
            self.dark_theme = "Rift Dark".into();
        }
        if self.light_theme.trim().is_empty() {
            self.light_theme = "Rift Light".into();
        }
        if self.font_family.trim().is_empty() {
            self.font_family = "monospace".into();
        }
        self.font_size = if self.font_size.is_finite() {
            self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
        } else {
            14.0
        };
        self.line_height = if self.line_height.is_finite() {
            self.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT)
        } else {
            1.28
        };
        self
    }

    pub fn active_theme_name(&self, system_is_light: bool) -> &str {
        match self.theme_mode {
            ThemeMode::Dark => &self.dark_theme,
            ThemeMode::Light => &self.light_theme,
            ThemeMode::System => {
                if system_is_light {
                    &self.light_theme
                } else {
                    &self.dark_theme
                }
            }
        }
    }

    pub fn resolve_font(&self) -> Font {
        let family = self.font_family.trim();
        if family.is_empty() || family.eq_ignore_ascii_case("monospace") {
            return Font::MONOSPACE;
        }
        for (_, preset_name) in FONT_PRESETS {
            if family.eq_ignore_ascii_case(preset_name) {
                return Font::with_name(preset_name);
            }
        }
        Font::with_name(intern_font_family(family))
    }
}

/// Bounded interning table for custom user font family names required by `iced::Font::with_name`.
fn intern_font_family(name: &str) -> &'static str {
    const MAX_INTERNED: usize = 32;
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

    let table = INTERNED.get_or_init(|| Mutex::new(HashSet::new()));
    let Ok(mut guard) = table.lock() else {
        return "monospace";
    };
    if let Some(&existing) = guard.get(name) {
        return existing;
    }
    if guard.len() >= MAX_INTERNED {
        return "monospace";
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    guard.insert(leaked);
    leaked
}

pub fn resolve_config_path(vault_path: &Path) -> PathBuf {
    if let Some(override_path) = std::env::var_os("RIFTSSH_CONFIG_PATH")
        && !override_path.is_empty()
    {
        return PathBuf::from(override_path);
    }
    vault_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("config.toml")
}

pub fn resolve_themes_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("themes")
}

pub fn load_config(path: &Path) -> AppearanceConfig {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppearanceConfig::default();
    };
    toml::from_str::<AppearanceConfig>(&raw)
        .map(AppearanceConfig::normalized)
        .unwrap_or_default()
}

pub fn save_config(path: &Path, config: &AppearanceConfig) -> Result<()> {
    let normalized = config.clone().normalized();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let content = toml::to_string_pretty(&normalized)
        .map_err(|e| RiftError::Theme(format!("failed to serialize config.toml: {e}")))?;
    std::fs::write(path, content)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_through_toml_and_clamps_bounds() {
        let dir = std::env::temp_dir().join(format!("riftssh_cfg_test_{}", std::process::id()));
        let path = dir.join("config.toml");

        let cfg = AppearanceConfig {
            theme_mode: ThemeMode::System,
            dark_theme: "Tokyo Night".into(),
            light_theme: "Catppuccin Latte".into(),
            font_family: "JetBrainsMono Nerd Font".into(),
            font_size: 99.0,
            line_height: 0.4,
            cursor_style: CursorStylePref::Beam,
            cursor_blink: false,
        };
        save_config(&path, &cfg).unwrap();
        let loaded = load_config(&path);

        assert_eq!(loaded.theme_mode, ThemeMode::System);
        assert_eq!(loaded.dark_theme, "Tokyo Night");
        assert_eq!(loaded.light_theme, "Catppuccin Latte");
        assert_eq!(loaded.font_family, "JetBrainsMono Nerd Font");
        assert!((MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&loaded.font_size));
        assert!((MIN_LINE_HEIGHT..=MAX_LINE_HEIGHT).contains(&loaded.line_height));
        assert_eq!(loaded.cursor_style, CursorStylePref::Beam);
        assert!(!loaded.cursor_blink);

        assert_eq!(loaded.active_theme_name(false), "Tokyo Night");
        assert_eq!(loaded.active_theme_name(true), "Catppuccin Latte");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iced::clipboard;
use iced::event::{self, Event, Status};
use iced::futures::SinkExt;
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::mouse;
use iced::widget::canvas::Cache;
use iced::widget::{button, column, container, operation, text};
use iced::{Alignment, Element, Length, Size, Subscription, Task, Theme, system, window};
use rift_pty::{PtyDimensions, PtySession, PtySpawnConfig, ShellProfile, detect_shells};
use rift_term::{
    DEFAULT_COALESCE_INTERVAL, DEFAULT_SCROLLBACK_LINES, KeyModifiers, SearchMatch, TerminalEngine,
    TerminalKey, encode_key, encode_paste,
};
use rift_vault::{SecretString, Vault, VaultMeta};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::config::{
    AppearanceConfig, CursorStylePref, ThemeMode, load_config, resolve_config_path,
    resolve_themes_dir, save_config,
};
use crate::power::{
    CURSOR_BLINK_INTERVAL, PowerManager, active_tab_after_close, next_tab_index, prev_tab_index,
};
use crate::theme::{
    RiftTheme, ThemePreview, ThemeSummary, ThemeVariant, build_theme_catalog,
    load_theme_or_default, preview_for_summary,
};
use crate::views::appearance::{AppearancePanelProps, GalleryEntry, appearance_panel};
use crate::views::unlock::{
    self, LockViewProps, SetupViewProps, TabSummary, UnlockedViewProps, confirm_input_id,
    current_password_input_id, password_input_id, search_input_id, secondary_button_style,
    validate_setup_passwords,
};
use crate::widgets::terminal_view::{CellMetrics, TerminalAction, TerminalView, map_iced_key};

const WATCHDOG_TICK_SECS: u64 = 15;
const SLEEP_JUMP_THRESHOLD_SECS: u64 = 35;
const SPINNER_TICK_MS: u64 = 120;
const MAX_TAB_TITLE_CHARS: usize = 24;

/// Tracks last mouse movement timestamp without dispatching Elm messages on hover (0% hover overhead).
static LAST_MOUSE_MOVE_EPOCH_SECS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoLockTimeout {
    FiveMinutes,
    FifteenMinutes,
    Never,
}

impl AutoLockTimeout {
    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::FiveMinutes => Some(Duration::from_secs(5 * 60)),
            Self::FifteenMinutes => Some(Duration::from_secs(15 * 60)),
            Self::Never => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockReason {
    Manual,
    IdleTimeout,
    OsSleepResume,
}

/// Event-driven idle and OS-sleep watchdog.
/// Uses 15-second low-frequency checks when active and disables polling completely
/// when both idle timeout (`Never`) and `lock_on_sleep` are turned off.
pub struct IdleWatchdog {
    pub timeout: AutoLockTimeout,
    pub lock_on_sleep: bool,
    last_activity: Instant,
    last_check_mono: Instant,
    last_check_wall: SystemTime,
}

impl IdleWatchdog {
    pub fn new(
        timeout: AutoLockTimeout,
        lock_on_sleep: bool,
        now_mono: Instant,
        now_wall: SystemTime,
    ) -> Self {
        Self {
            timeout,
            lock_on_sleep,
            last_activity: now_mono,
            last_check_mono: now_mono,
            last_check_wall: now_wall,
        }
    }

    pub fn should_poll(&self) -> bool {
        self.timeout.duration().is_some() || self.lock_on_sleep
    }

    pub fn record_activity(&mut self, now_mono: Instant) {
        if now_mono > self.last_activity {
            self.last_activity = now_mono;
        }
    }

    pub fn reset(&mut self, now_mono: Instant, now_wall: SystemTime) {
        self.last_activity = now_mono;
        self.last_check_mono = now_mono;
        self.last_check_wall = now_wall;
    }

    pub fn check(&mut self, now_mono: Instant, now_wall: SystemTime) -> Option<LockReason> {
        let mono_gap = now_mono.saturating_duration_since(self.last_check_mono);
        let wall_gap = now_wall
            .duration_since(self.last_check_wall)
            .unwrap_or(Duration::ZERO);
        self.last_check_mono = now_mono;
        self.last_check_wall = now_wall;

        let sleep_threshold = Duration::from_secs(SLEEP_JUMP_THRESHOLD_SECS);
        if self.lock_on_sleep && (wall_gap >= sleep_threshold || mono_gap >= sleep_threshold) {
            return Some(LockReason::OsSleepResume);
        }

        if let Some(limit) = self.timeout.duration()
            && now_mono.saturating_duration_since(self.last_activity) >= limit
        {
            return Some(LockReason::IdleTimeout);
        }

        None
    }
}

pub fn resolve_vault_path() -> PathBuf {
    resolve_vault_path_from(
        std::env::var_os("RIFTSSH_VAULT_PATH").map(PathBuf::from),
        std::env::var_os("APPDATA").map(PathBuf::from),
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from),
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
    )
}

pub fn resolve_vault_path_from(
    override_path: Option<PathBuf>,
    appdata: Option<PathBuf>,
    home: Option<PathBuf>,
    xdg_config: Option<PathBuf>,
) -> PathBuf {
    if let Some(path) = override_path
        && !path.as_os_str().is_empty()
    {
        return path;
    }

    let config_dir = if cfg!(target_os = "windows") {
        appdata
            .or_else(|| home.map(|h| h.join("AppData").join("Roaming")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RiftSSH")
    } else if cfg!(target_os = "macos") {
        home.unwrap_or_else(|| PathBuf::from("."))
            .join("Library")
            .join("Application Support")
            .join("RiftSSH")
    } else if let Some(xdg) = xdg_config.filter(|p| !p.as_os_str().is_empty()) {
        xdg.join("riftssh")
    } else {
        home.unwrap_or_else(|| PathBuf::from("."))
            .join(".config")
            .join("riftssh")
    };

    config_dir.join("vault.db")
}

#[derive(Clone)]
pub struct SpawnedTerminal {
    pub session_id: u64,
    pub replace_tab_id: Option<u64>,
    pub shell: ShellProfile,
    pub pty: Arc<PtySession>,
    pub engine: TerminalEngine,
    pub cancel: CancellationToken,
    pub cols: usize,
    pub rows: usize,
}

struct TerminalTab {
    session_id: u64,
    shell: ShellProfile,
    pty: Arc<PtySession>,
    engine: TerminalEngine,
    cancel: CancellationToken,
    grid_cache: Cache,
    cursor_cache: Cache,
    cols: usize,
    rows: usize,
    exited: bool,
}

impl TerminalTab {
    fn from_spawned(spawned: SpawnedTerminal) -> Self {
        Self {
            session_id: spawned.session_id,
            shell: spawned.shell,
            pty: spawned.pty,
            engine: spawned.engine,
            cancel: spawned.cancel,
            grid_cache: Cache::new(),
            cursor_cache: Cache::new(),
            cols: spawned.cols,
            rows: spawned.rows,
            exited: false,
        }
    }

    fn display_title(&self) -> String {
        let raw = self
            .engine
            .title()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| self.shell.label.clone());
        truncate_title(&raw, MAX_TAB_TITLE_CHARS)
    }

    fn clear_all_caches(&self) {
        self.grid_cache.clear();
        self.cursor_cache.clear();
    }

    fn resize_if_needed(&mut self, cols: usize, rows: usize) {
        if self.cols == cols && self.rows == rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let _ = self.engine.resize(cols, rows);
        let _ = self.pty.resize(PtyDimensions {
            cols: cols.min(usize::from(u16::MAX)) as u16,
            rows: rows.min(usize::from(u16::MAX)) as u16,
        });
        self.clear_all_caches();
    }

    fn sync_exit_state(&mut self) {
        if self.cancel.is_cancelled() {
            self.exited = true;
        }
    }

    fn shutdown(&self) {
        self.cancel.cancel();
        self.pty.close();
    }
}

impl Drop for TerminalTab {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn truncate_title(raw: &str, max_chars: usize) -> String {
    let mut chars = raw.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

struct TerminalStreamKey {
    session_id: u64,
    engine: TerminalEngine,
    cancel: CancellationToken,
}

impl Hash for TerminalStreamKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.session_id.hash(state);
    }
}

#[derive(Clone)]
pub enum Message {
    VaultOpened(Result<(Arc<Vault>, bool), String>),
    ShellsDetected(Vec<ShellProfile>),
    SystemThemeDetected(iced::theme::Mode),
    PasswordChanged(String),
    ConfirmChanged(String),
    ToggleShowPassword,
    FocusConfirm,
    SubmitSetup,
    SubmitUnlock,
    VaultUnlocked(Result<VaultMeta, String>),
    LockNow,
    SetAutoLock(AutoLockTimeout),
    ToggleLockOnSleep,
    ToggleSidebar,
    ToggleVaultPanel,
    ToggleAppearancePanel,
    SetThemeMode(ThemeMode),
    SelectTheme(String),
    ReloadCustomThemes,
    SetFontFamily(String),
    StepFontSize(f32),
    SetLineHeight(f32),
    SetCursorStyle(CursorStylePref),
    ToggleCursorBlink,
    ToggleChangePassword,
    CurrentPasswordChanged(String),
    NewPasswordChanged(String),
    ConfirmNewPasswordChanged(String),
    SubmitChangePassword,
    PasswordUpdated(Result<(), String>),
    OpenShellTab(String),
    NewDefaultTab,
    SwitchTab(usize),
    CloseTab(u64),
    RestartActiveTab,
    TerminalSpawned(Result<SpawnedTerminal, String>),
    TerminalRedraw(u64),
    TerminalExited(u64),
    TerminalAction(TerminalAction),
    UnlockedKeyEvent {
        key: Key,
        modifiers: Modifiers,
        text: Option<String>,
        captured: bool,
    },
    WindowFocused(bool),
    WindowResized(Size),
    CloseRequested(window::Id),
    CursorBlinkTick,
    CopySelection,
    PasteClipboard,
    ClipboardRead(Option<String>),
    ToggleSearch,
    OpenSearch,
    CloseSearch,
    SearchQueryChanged(String),
    ToggleSearchCase,
    ToggleSearchRegex,
    SearchNext,
    SearchPrev,
    SpinnerTick,
    WatchdogTick,
    UserActivity,
    FocusNext,
    FocusPrevious,
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VaultOpened(res) => write!(f, "VaultOpened(ok={})", res.is_ok()),
            Self::ShellsDetected(shells) => write!(f, "ShellsDetected(count={})", shells.len()),
            Self::SystemThemeDetected(mode) => write!(f, "SystemThemeDetected({mode:?})"),
            Self::PasswordChanged(_) => f.write_str("PasswordChanged([REDACTED])"),
            Self::ConfirmChanged(_) => f.write_str("ConfirmChanged([REDACTED])"),
            Self::ToggleShowPassword => f.write_str("ToggleShowPassword"),
            Self::FocusConfirm => f.write_str("FocusConfirm"),
            Self::SubmitSetup => f.write_str("SubmitSetup"),
            Self::SubmitUnlock => f.write_str("SubmitUnlock"),
            Self::VaultUnlocked(res) => write!(f, "VaultUnlocked(ok={})", res.is_ok()),
            Self::LockNow => f.write_str("LockNow"),
            Self::SetAutoLock(t) => write!(f, "SetAutoLock({t:?})"),
            Self::ToggleLockOnSleep => f.write_str("ToggleLockOnSleep"),
            Self::ToggleSidebar => f.write_str("ToggleSidebar"),
            Self::ToggleVaultPanel => f.write_str("ToggleVaultPanel"),
            Self::ToggleAppearancePanel => f.write_str("ToggleAppearancePanel"),
            Self::SetThemeMode(m) => write!(f, "SetThemeMode({m:?})"),
            Self::SelectTheme(name) => write!(f, "SelectTheme({name})"),
            Self::ReloadCustomThemes => f.write_str("ReloadCustomThemes"),
            Self::SetFontFamily(fam) => write!(f, "SetFontFamily({fam})"),
            Self::StepFontSize(delta) => write!(f, "StepFontSize({delta})"),
            Self::SetLineHeight(lh) => write!(f, "SetLineHeight({lh})"),
            Self::SetCursorStyle(style) => write!(f, "SetCursorStyle({style:?})"),
            Self::ToggleCursorBlink => f.write_str("ToggleCursorBlink"),
            Self::ToggleChangePassword => f.write_str("ToggleChangePassword"),
            Self::CurrentPasswordChanged(_) => f.write_str("CurrentPasswordChanged([REDACTED])"),
            Self::NewPasswordChanged(_) => f.write_str("NewPasswordChanged([REDACTED])"),
            Self::ConfirmNewPasswordChanged(_) => {
                f.write_str("ConfirmNewPasswordChanged([REDACTED])")
            }
            Self::SubmitChangePassword => f.write_str("SubmitChangePassword"),
            Self::PasswordUpdated(res) => write!(f, "PasswordUpdated(ok={})", res.is_ok()),
            Self::OpenShellTab(id) => write!(f, "OpenShellTab({id})"),
            Self::NewDefaultTab => f.write_str("NewDefaultTab"),
            Self::SwitchTab(idx) => write!(f, "SwitchTab({idx})"),
            Self::CloseTab(id) => write!(f, "CloseTab({id})"),
            Self::RestartActiveTab => f.write_str("RestartActiveTab"),
            Self::TerminalSpawned(res) => write!(f, "TerminalSpawned(ok={})", res.is_ok()),
            Self::TerminalRedraw(id) => write!(f, "TerminalRedraw({id})"),
            Self::TerminalExited(id) => write!(f, "TerminalExited({id})"),
            Self::TerminalAction(action) => write!(f, "TerminalAction({action:?})"),
            Self::UnlockedKeyEvent { .. } => f.write_str("UnlockedKeyEvent([REDACTED])"),
            Self::WindowFocused(focused) => write!(f, "WindowFocused({focused})"),
            Self::WindowResized(size) => write!(f, "WindowResized({size:?})"),
            Self::CloseRequested(id) => write!(f, "CloseRequested({id:?})"),
            Self::CursorBlinkTick => f.write_str("CursorBlinkTick"),
            Self::CopySelection => f.write_str("CopySelection"),
            Self::PasteClipboard => f.write_str("PasteClipboard"),
            Self::ClipboardRead(_) => f.write_str("ClipboardRead([REDACTED])"),
            Self::ToggleSearch => f.write_str("ToggleSearch"),
            Self::OpenSearch => f.write_str("OpenSearch"),
            Self::CloseSearch => f.write_str("CloseSearch"),
            Self::SearchQueryChanged(_) => f.write_str("SearchQueryChanged(...)"),
            Self::ToggleSearchCase => f.write_str("ToggleSearchCase"),
            Self::ToggleSearchRegex => f.write_str("ToggleSearchRegex"),
            Self::SearchNext => f.write_str("SearchNext"),
            Self::SearchPrev => f.write_str("SearchPrev"),
            Self::SpinnerTick => f.write_str("SpinnerTick"),
            Self::WatchdogTick => f.write_str("WatchdogTick"),
            Self::UserActivity => f.write_str("UserActivity"),
            Self::FocusNext => f.write_str("FocusNext"),
            Self::FocusPrevious => f.write_str("FocusPrevious"),
        }
    }
}

enum Screen {
    Opening,
    Setup,
    Locked { reason: Option<LockReason> },
    Unlocked { meta: VaultMeta },
}

pub struct RiftApp {
    vault_path: PathBuf,
    vault_path_display: String,
    config_path: PathBuf,
    themes_dir: PathBuf,
    themes_dir_display: String,
    config: AppearanceConfig,
    system_is_light: bool,
    theme_catalog: Vec<ThemeSummary>,
    gallery_previews: Vec<Option<ThemePreview>>,
    active_theme: RiftTheme,
    vault: Option<Arc<Vault>>,
    screen: Screen,
    password: Zeroizing<String>,
    confirm_password: Zeroizing<String>,
    show_password: bool,
    sidebar_open: bool,
    show_vault_panel: bool,
    show_appearance_panel: bool,
    show_change_password: bool,
    current_password: Zeroizing<String>,
    new_password: Zeroizing<String>,
    confirm_new_password: Zeroizing<String>,
    busy: bool,
    spinner_tick: usize,
    error: Option<String>,
    status_message: Option<String>,
    watchdog: IdleWatchdog,
    power: PowerManager,
    last_seen_mouse_epoch: u64,
    shells: Vec<ShellProfile>,
    next_session_id: u64,
    tabs: Vec<TerminalTab>,
    active_tab: Option<usize>,
    terminal_error: Option<String>,
    terminal_grid_hint: (usize, usize),
    metrics: CellMetrics,
    search_open: bool,
    search_query: String,
    search_case_sensitive: bool,
    search_regex: bool,
    search_matches: Vec<SearchMatch>,
    search_active_match: Option<usize>,
    search_error: Option<String>,
}

impl RiftApp {
    pub fn boot() -> (Self, Task<Message>) {
        let vault_path = resolve_vault_path();
        let vault_path_display = vault_path.display().to_string();
        let open_path = vault_path.clone();

        // Plaintext config.toml loads before vault decryption so Lock/Setup screens are themed.
        let config_path = resolve_config_path(&vault_path);
        let themes_dir = resolve_themes_dir(&config_path);
        let themes_dir_display = themes_dir.display().to_string();
        let config = load_config(&config_path);
        let theme_catalog = build_theme_catalog(&themes_dir);
        let active_theme = load_theme_or_default(config.active_theme_name(false), &theme_catalog);
        let metrics =
            CellMetrics::measure(config.resolve_font(), config.font_size, config.line_height);
        let cursor_blink = config.cursor_blink;

        let now_mono = Instant::now();
        let now_wall = SystemTime::now();

        let app = Self {
            vault_path,
            vault_path_display,
            config_path,
            themes_dir,
            themes_dir_display,
            config,
            system_is_light: false,
            theme_catalog,
            gallery_previews: Vec::new(),
            active_theme,
            vault: None,
            screen: Screen::Opening,
            password: Zeroizing::new(String::new()),
            confirm_password: Zeroizing::new(String::new()),
            show_password: false,
            sidebar_open: true,
            show_vault_panel: false,
            show_appearance_panel: false,
            show_change_password: false,
            current_password: Zeroizing::new(String::new()),
            new_password: Zeroizing::new(String::new()),
            confirm_new_password: Zeroizing::new(String::new()),
            busy: true,
            spinner_tick: 0,
            error: None,
            status_message: None,
            watchdog: IdleWatchdog::new(AutoLockTimeout::FiveMinutes, true, now_mono, now_wall),
            power: PowerManager::new(cursor_blink),
            last_seen_mouse_epoch: 0,
            shells: Vec::new(),
            next_session_id: 1,
            tabs: Vec::new(),
            active_tab: None,
            terminal_error: None,
            terminal_grid_hint: (
                usize::from(PtyDimensions::DEFAULT.cols),
                usize::from(PtyDimensions::DEFAULT.rows),
            ),
            metrics,
            search_open: false,
            search_query: String::new(),
            search_case_sensitive: false,
            search_regex: false,
            search_matches: Vec::new(),
            search_active_match: None,
            search_error: None,
        };

        let open_vault = Task::perform(
            async move {
                let vault = Vault::open(&open_path)
                    .await
                    .map_err(|err| err.to_string())?;
                let initialized = vault
                    .is_initialized()
                    .await
                    .map_err(|err| err.to_string())?;
                Ok((Arc::new(vault), initialized))
            },
            Message::VaultOpened,
        );

        let detect_shells_task = Task::perform(
            async {
                tokio::task::spawn_blocking(detect_shells)
                    .await
                    .unwrap_or_default()
            },
            Message::ShellsDetected,
        );

        let system_theme_task = system::theme().map(Message::SystemThemeDetected);

        (
            app,
            Task::batch([open_vault, detect_shells_task, system_theme_task]),
        )
    }

    pub fn title(&self) -> String {
        match &self.screen {
            Screen::Opening => "RiftSSH — Opening Vault".into(),
            Screen::Setup => "RiftSSH — Create Master Vault".into(),
            Screen::Locked { .. } => "RiftSSH — Locked".into(),
            Screen::Unlocked { .. } => {
                if let Some(tab) = self.active_tab_ref() {
                    return format!("RiftSSH — {}", tab.display_title());
                }
                "RiftSSH".into()
            }
        }
    }

    pub fn theme(&self) -> Theme {
        self.active_theme.iced_theme.clone()
    }

    fn apply_active_theme(&mut self) {
        let target_name = self.config.active_theme_name(self.system_is_light);
        if self.active_theme.name.eq_ignore_ascii_case(target_name) {
            return;
        }
        self.active_theme = load_theme_or_default(target_name, &self.theme_catalog);
        // Repaint ONLY the visible active tab once; hidden tabs pick up new colors on activation.
        if let Some(tab) = self.active_tab_ref() {
            tab.clear_all_caches();
        }
    }

    fn persist_config(&self) {
        if let Err(err) = save_config(&self.config_path, &self.config) {
            tracing::warn!(error = %err, path = %self.config_path.display(), "failed to save config.toml");
        }
    }

    fn rebuild_metrics(&mut self) {
        self.metrics = CellMetrics::measure(
            self.config.resolve_font(),
            self.config.font_size,
            self.config.line_height,
        );
        if let Some(tab) = self.active_tab_ref() {
            tab.clear_all_caches();
        }
    }

    fn ensure_gallery_previews(&mut self) {
        if self.gallery_previews.len() != self.theme_catalog.len() {
            self.gallery_previews = self.theme_catalog.iter().map(preview_for_summary).collect();
        }
    }

    fn active_tab_ref(&self) -> Option<&TerminalTab> {
        self.active_tab.and_then(|idx| self.tabs.get(idx))
    }

    fn active_tab_mut(&mut self) -> Option<&mut TerminalTab> {
        self.active_tab.and_then(|idx| self.tabs.get_mut(idx))
    }

    fn is_terminal_focused(&self) -> bool {
        matches!(self.screen, Screen::Unlocked { .. })
            && self.power.is_window_focused()
            && !self.power.is_window_minimized()
            && !self.search_open
            && !(self.show_vault_panel && self.show_change_password)
            && self.active_tab_ref().is_some()
    }

    fn clear_auth_inputs(&mut self) {
        self.password = Zeroizing::new(String::new());
        self.confirm_password = Zeroizing::new(String::new());
    }

    fn clear_change_password_inputs(&mut self) {
        self.current_password = Zeroizing::new(String::new());
        self.new_password = Zeroizing::new(String::new());
        self.confirm_new_password = Zeroizing::new(String::new());
    }

    fn lock_vault(&mut self, reason: LockReason) -> Task<Message> {
        if let Some(vault) = &self.vault {
            vault.lock();
        }
        self.clear_auth_inputs();
        self.clear_change_password_inputs();
        self.show_password = false;
        self.show_vault_panel = false;
        self.show_appearance_panel = false;
        self.show_change_password = false;
        self.search_open = false;
        self.busy = false;
        self.error = None;
        self.status_message = None;
        self.screen = Screen::Locked {
            reason: Some(reason),
        };
        operation::focus(password_input_id())
    }

    fn default_shell(&self) -> Option<ShellProfile> {
        self.shells
            .iter()
            .find(|s| s.is_default)
            .or_else(|| self.shells.first())
            .cloned()
    }

    fn spawn_tab_task(
        &mut self,
        shell: ShellProfile,
        replace_tab_id: Option<u64>,
    ) -> Task<Message> {
        self.terminal_error = None;
        let session_id = self.next_session_id;
        self.next_session_id = self.next_session_id.wrapping_add(1);
        let (cols, rows) = self.terminal_grid_hint;

        Task::perform(
            async move { spawn_local_terminal(session_id, replace_tab_id, shell, cols, rows) },
            Message::TerminalSpawned,
        )
    }

    fn activate_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.active_tab = Some(index);
        self.power.reset_cursor_blink();
        let (hint_cols, hint_rows) = self.terminal_grid_hint;
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.sync_exit_state();
            tab.resize_if_needed(hint_cols, hint_rows);
            tab.engine.mark_dirty();
            tab.clear_all_caches();
        }
        if self.search_open {
            self.recompute_search();
        } else {
            self.search_matches.clear();
            self.search_active_match = None;
        }
    }

    fn close_tab_by_id(&mut self, tab_id: u64) {
        let Some(pos) = self.tabs.iter().position(|t| t.session_id == tab_id) else {
            return;
        };
        let removed = self.tabs.remove(pos);
        drop(removed);
        self.active_tab = active_tab_after_close(self.active_tab, pos, self.tabs.len());
        if let Some(new_idx) = self.active_tab {
            self.activate_tab(new_idx);
        } else {
            self.search_open = false;
            self.search_matches.clear();
            self.search_active_match = None;
        }
    }

    fn refresh_active_tab_after_resume(&mut self) {
        let (hint_cols, hint_rows) = self.terminal_grid_hint;
        if let Some(tab) = self.active_tab_mut() {
            tab.sync_exit_state();
            tab.resize_if_needed(hint_cols, hint_rows);
            tab.engine.mark_dirty();
            tab.clear_all_caches();
        }
    }

    fn recompute_search(&mut self) {
        self.search_error = None;
        self.search_matches.clear();
        self.search_active_match = None;

        let Some(active_idx) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.get(active_idx) else {
            return;
        };
        if self.search_query.is_empty() {
            tab.grid_cache.clear();
            return;
        }
        let result = tab.engine.search_scrollback(
            &self.search_query,
            self.search_case_sensitive,
            self.search_regex,
        );
        match result {
            Ok(matches) => {
                if !matches.is_empty() {
                    let idx = matches.len() - 1;
                    tab.engine.scroll_to_line(matches[idx].start.line);
                    self.search_active_match = Some(idx);
                }
                self.search_matches = matches;
            }
            Err(err) => {
                self.search_error = Some(err.to_string());
            }
        }
        if let Some(tab) = self.tabs.get(active_idx) {
            tab.clear_all_caches();
        }
    }

    fn step_search(&mut self, forward: bool) {
        if self.search_matches.is_empty() {
            return;
        }
        let len = self.search_matches.len();
        let next = match self.search_active_match {
            Some(idx) if forward => (idx + 1) % len,
            Some(idx) => (idx + len - 1) % len,
            None => 0,
        };
        self.search_active_match = Some(next);
        let target_line = self.search_matches[next].start.line;
        if let Some(tab) = self.active_tab_ref() {
            tab.engine.scroll_to_line(target_line);
            tab.clear_all_caches();
        }
    }

    fn send_bytes_to_active_tab(&mut self, bytes: Vec<u8>) {
        self.power.reset_cursor_blink();
        if let Some(tab) = self.active_tab_ref()
            && !tab.exited
        {
            tab.engine.scroll_to_bottom();
            tab.cursor_cache.clear();
            let _ = tab.pty.try_write(bytes);
        }
    }

    fn handle_terminal_action(&mut self, action: TerminalAction) -> Task<Message> {
        self.watchdog.record_activity(Instant::now());
        match action {
            TerminalAction::Resize { cols, rows } => {
                self.terminal_grid_hint = (cols, rows);
                if let Some(tab) = self.active_tab_mut() {
                    tab.resize_if_needed(cols, rows);
                }
                Task::none()
            }
            TerminalAction::SelectionStart { col, row, side, ty } => {
                if let Some(tab) = self.active_tab_ref() {
                    let pt = tab.engine.viewport_to_point(col, row);
                    tab.engine.start_selection(pt, side, ty);
                    tab.grid_cache.clear();
                }
                Task::none()
            }
            TerminalAction::SelectionUpdate { col, row, side } => {
                if let Some(tab) = self.active_tab_ref() {
                    let pt = tab.engine.viewport_to_point(col, row);
                    tab.engine.update_selection(pt, side);
                    tab.grid_cache.clear();
                }
                Task::none()
            }
            TerminalAction::SelectionFinish { dragged } => {
                if !dragged && let Some(tab) = self.active_tab_ref() {
                    tab.engine.clear_selection();
                    tab.grid_cache.clear();
                }
                Task::none()
            }
            TerminalAction::ScrollLines(delta) => {
                if let Some(tab) = self.active_tab_ref() {
                    tab.engine.scroll(delta);
                    tab.clear_all_caches();
                }
                Task::none()
            }
            TerminalAction::RightClickCopyOrPaste => {
                if let Some(tab) = self.active_tab_ref()
                    && let Some(selected) = tab.engine.selection_to_string()
                    && !selected.is_empty()
                {
                    tab.engine.clear_selection();
                    tab.grid_cache.clear();
                    return clipboard::write(selected);
                }
                clipboard::read().map(Message::ClipboardRead)
            }
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::VaultOpened(Ok((vault, initialized))) => {
                tracing::info!(initialized, path = %self.vault_path.display(), "vault opened");
                self.vault = Some(vault);
                self.busy = false;
                self.error = None;
                self.screen = if initialized {
                    Screen::Locked { reason: None }
                } else {
                    Screen::Setup
                };
                operation::focus(password_input_id())
            }
            Message::VaultOpened(Err(err)) => {
                self.busy = false;
                self.error = Some(format!("Failed to open vault: {err}"));
                Task::none()
            }
            Message::ShellsDetected(shells) => {
                self.shells = shells;
                if matches!(self.screen, Screen::Unlocked { .. })
                    && self.tabs.is_empty()
                    && let Some(shell) = self.default_shell()
                {
                    return self.spawn_tab_task(shell, None);
                }
                Task::none()
            }
            Message::SystemThemeDetected(mode) => {
                self.system_is_light = matches!(mode, iced::theme::Mode::Light);
                if self.config.theme_mode == ThemeMode::System {
                    self.apply_active_theme();
                }
                Task::none()
            }
            Message::PasswordChanged(val) => {
                self.password = Zeroizing::new(val);
                self.error = None;
                Task::none()
            }
            Message::ConfirmChanged(val) => {
                self.confirm_password = Zeroizing::new(val);
                self.error = None;
                Task::none()
            }
            Message::ToggleShowPassword => {
                self.show_password = !self.show_password;
                Task::none()
            }
            Message::FocusConfirm => operation::focus(confirm_input_id()),
            Message::SubmitSetup => {
                if self.busy {
                    return Task::none();
                }
                if let Err(msg) =
                    validate_setup_passwords(self.password.as_str(), self.confirm_password.as_str())
                {
                    self.error = Some(msg.to_string());
                    return operation::focus(password_input_id());
                }
                let Some(vault) = self.vault.clone() else {
                    return Task::none();
                };
                let password = SecretString::new(std::mem::take(&mut *self.password));
                self.clear_auth_inputs();
                self.busy = true;
                self.spinner_tick = 0;
                self.error = None;

                Task::perform(
                    async move {
                        vault
                            .create_vault(password)
                            .await
                            .map_err(|err| err.to_string())
                    },
                    Message::VaultUnlocked,
                )
            }
            Message::SubmitUnlock => {
                if self.busy {
                    return Task::none();
                }
                if self.password.is_empty() {
                    self.error = Some("Enter your master password.".into());
                    return operation::focus(password_input_id());
                }
                let Some(vault) = self.vault.clone() else {
                    return Task::none();
                };
                let password = SecretString::new(std::mem::take(&mut *self.password));
                self.clear_auth_inputs();
                self.busy = true;
                self.spinner_tick = 0;
                self.error = None;

                Task::perform(
                    async move {
                        vault.unlock(password).await.map_err(|err| match err {
                            rift_vault::RiftError::Crypto(_) => {
                                "Incorrect master password.".to_string()
                            }
                            other => other.to_string(),
                        })
                    },
                    Message::VaultUnlocked,
                )
            }
            Message::VaultUnlocked(Ok(meta)) => {
                self.busy = false;
                self.error = None;
                self.status_message = None;
                self.show_password = false;
                self.watchdog.reset(Instant::now(), SystemTime::now());
                self.power.reset_cursor_blink();
                self.last_seen_mouse_epoch = LAST_MOUSE_MOVE_EPOCH_SECS.load(Ordering::Relaxed);
                self.screen = Screen::Unlocked { meta };

                if !self.tabs.is_empty() {
                    self.refresh_active_tab_after_resume();
                    return Task::none();
                }
                if let Some(shell) = self.default_shell() {
                    return self.spawn_tab_task(shell, None);
                }
                Task::none()
            }
            Message::VaultUnlocked(Err(err)) => {
                self.busy = false;
                self.error = Some(err);
                operation::focus(password_input_id())
            }
            Message::LockNow => {
                if matches!(self.screen, Screen::Unlocked { .. }) {
                    self.lock_vault(LockReason::Manual)
                } else {
                    Task::none()
                }
            }
            Message::SetAutoLock(timeout) => {
                self.watchdog.timeout = timeout;
                self.watchdog.reset(Instant::now(), SystemTime::now());
                Task::none()
            }
            Message::ToggleLockOnSleep => {
                self.watchdog.lock_on_sleep = !self.watchdog.lock_on_sleep;
                self.watchdog.reset(Instant::now(), SystemTime::now());
                Task::none()
            }
            Message::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                Task::none()
            }
            Message::ToggleVaultPanel => {
                self.show_vault_panel = !self.show_vault_panel;
                if self.show_vault_panel {
                    self.show_appearance_panel = false;
                } else {
                    self.show_change_password = false;
                    self.clear_change_password_inputs();
                }
                Task::none()
            }
            Message::ToggleAppearancePanel => {
                self.show_appearance_panel = !self.show_appearance_panel;
                if self.show_appearance_panel {
                    self.show_vault_panel = false;
                    self.show_change_password = false;
                    self.clear_change_password_inputs();
                    self.ensure_gallery_previews();
                }
                Task::none()
            }
            Message::SetThemeMode(mode) => {
                self.config.theme_mode = mode;
                self.apply_active_theme();
                self.persist_config();
                if mode == ThemeMode::System {
                    system::theme().map(Message::SystemThemeDetected)
                } else {
                    Task::none()
                }
            }
            Message::SelectTheme(name) => {
                if let Some(summary) = self
                    .theme_catalog
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(&name))
                {
                    match summary.variant {
                        ThemeVariant::Dark => {
                            self.config.dark_theme = summary.name.clone();
                            if self.config.theme_mode != ThemeMode::System || self.system_is_light {
                                self.config.theme_mode = ThemeMode::Dark;
                            }
                        }
                        ThemeVariant::Light => {
                            self.config.light_theme = summary.name.clone();
                            if self.config.theme_mode != ThemeMode::System || !self.system_is_light
                            {
                                self.config.theme_mode = ThemeMode::Light;
                            }
                        }
                    }
                    self.apply_active_theme();
                    self.persist_config();
                }
                Task::none()
            }
            Message::ReloadCustomThemes => {
                self.theme_catalog = build_theme_catalog(&self.themes_dir);
                self.gallery_previews.clear();
                self.ensure_gallery_previews();
                let current_name = self
                    .config
                    .active_theme_name(self.system_is_light)
                    .to_owned();
                self.active_theme = load_theme_or_default(&current_name, &self.theme_catalog);
                if let Some(tab) = self.active_tab_ref() {
                    tab.clear_all_caches();
                }
                Task::none()
            }
            Message::SetFontFamily(family) => {
                self.config.font_family = family;
                self.config = self.config.clone().normalized();
                self.rebuild_metrics();
                self.persist_config();
                Task::none()
            }
            Message::StepFontSize(delta) => {
                self.config.font_size += delta;
                self.config = self.config.clone().normalized();
                self.rebuild_metrics();
                self.persist_config();
                Task::none()
            }
            Message::SetLineHeight(lh) => {
                self.config.line_height = lh;
                self.config = self.config.clone().normalized();
                self.rebuild_metrics();
                self.persist_config();
                Task::none()
            }
            Message::SetCursorStyle(style) => {
                self.config.cursor_style = style;
                if let Some(tab) = self.active_tab_ref() {
                    tab.cursor_cache.clear();
                }
                self.persist_config();
                Task::none()
            }
            Message::ToggleCursorBlink => {
                self.config.cursor_blink = !self.config.cursor_blink;
                self.power
                    .set_cursor_blink_enabled(self.config.cursor_blink);
                if let Some(tab) = self.active_tab_ref() {
                    tab.cursor_cache.clear();
                }
                self.persist_config();
                Task::none()
            }
            Message::ToggleChangePassword => {
                self.show_change_password = !self.show_change_password;
                self.clear_change_password_inputs();
                self.error = None;
                self.status_message = None;
                if self.show_change_password {
                    operation::focus(current_password_input_id())
                } else {
                    Task::none()
                }
            }
            Message::CurrentPasswordChanged(val) => {
                self.current_password = Zeroizing::new(val);
                self.error = None;
                self.status_message = None;
                Task::none()
            }
            Message::NewPasswordChanged(val) => {
                self.new_password = Zeroizing::new(val);
                self.error = None;
                self.status_message = None;
                Task::none()
            }
            Message::ConfirmNewPasswordChanged(val) => {
                self.confirm_new_password = Zeroizing::new(val);
                self.error = None;
                self.status_message = None;
                Task::none()
            }
            Message::SubmitChangePassword => {
                if self.busy {
                    return Task::none();
                }
                if self.current_password.is_empty() {
                    self.error = Some("Enter your current master password.".into());
                    return Task::none();
                }
                if let Err(msg) = validate_setup_passwords(
                    self.new_password.as_str(),
                    self.confirm_new_password.as_str(),
                ) {
                    self.error = Some(msg.to_string());
                    return Task::none();
                }
                let Some(vault) = self.vault.clone() else {
                    return Task::none();
                };
                let current = SecretString::new(std::mem::take(&mut *self.current_password));
                let next = SecretString::new(std::mem::take(&mut *self.new_password));
                self.clear_change_password_inputs();
                self.busy = true;
                self.spinner_tick = 0;
                self.error = None;
                self.status_message = None;

                Task::perform(
                    async move {
                        vault
                            .change_master_password(current, next)
                            .await
                            .map_err(|err| match err {
                                rift_vault::RiftError::Crypto(_) => {
                                    "Current master password is incorrect.".to_string()
                                }
                                other => other.to_string(),
                            })
                    },
                    Message::PasswordUpdated,
                )
            }
            Message::PasswordUpdated(Ok(())) => {
                self.busy = false;
                self.show_change_password = false;
                self.status_message =
                    Some("Master password updated (DEK re-wrapped with fresh salt).".into());
                Task::none()
            }
            Message::PasswordUpdated(Err(err)) => {
                self.busy = false;
                self.error = Some(err);
                operation::focus(current_password_input_id())
            }
            Message::OpenShellTab(shell_id) => {
                if let Some(shell) = self.shells.iter().find(|s| s.id == shell_id).cloned() {
                    return self.spawn_tab_task(shell, None);
                }
                Task::none()
            }
            Message::NewDefaultTab => {
                if let Some(shell) = self.default_shell() {
                    return self.spawn_tab_task(shell, None);
                }
                Task::none()
            }
            Message::SwitchTab(idx) => {
                self.activate_tab(idx);
                Task::none()
            }
            Message::CloseTab(tab_id) => {
                self.close_tab_by_id(tab_id);
                Task::none()
            }
            Message::RestartActiveTab => {
                if let Some(tab) = self.active_tab_ref() {
                    let shell = tab.shell.clone();
                    let replace_id = Some(tab.session_id);
                    return self.spawn_tab_task(shell, replace_id);
                }
                if let Some(shell) = self.default_shell() {
                    return self.spawn_tab_task(shell, None);
                }
                Task::none()
            }
            Message::TerminalSpawned(Ok(spawned)) => {
                tracing::info!(
                    session_id = spawned.session_id,
                    shell = %spawned.shell.label,
                    cols = spawned.cols,
                    rows = spawned.rows,
                    "local terminal tab started"
                );
                let replace_id = spawned.replace_tab_id;
                let mut tab = TerminalTab::from_spawned(spawned);
                let (hint_cols, hint_rows) = self.terminal_grid_hint;
                tab.resize_if_needed(hint_cols, hint_rows);
                tab.engine.mark_dirty();
                tab.clear_all_caches();

                if let Some(old_id) = replace_id
                    && let Some(pos) = self.tabs.iter().position(|t| t.session_id == old_id)
                {
                    self.tabs[pos] = tab;
                    self.activate_tab(pos);
                } else {
                    self.tabs.push(tab);
                    self.activate_tab(self.tabs.len() - 1);
                }
                self.terminal_error = None;
                Task::none()
            }
            Message::TerminalSpawned(Err(err)) => {
                tracing::error!(error = %err, "failed to spawn local terminal tab");
                self.terminal_error = Some(err);
                Task::none()
            }
            Message::TerminalRedraw(session_id) => {
                if let Some(tab) = self.active_tab_ref()
                    && tab.session_id == session_id
                {
                    tab.clear_all_caches();
                }
                Task::none()
            }
            Message::TerminalExited(session_id) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.session_id == session_id) {
                    tab.exited = true;
                    tab.clear_all_caches();
                }
                Task::none()
            }
            Message::TerminalAction(action) => self.handle_terminal_action(action),
            Message::WindowFocused(focused) => {
                let resumed = self.power.on_focus_changed(focused);
                if resumed {
                    self.refresh_active_tab_after_resume();
                } else if let Some(tab) = self.active_tab_ref() {
                    tab.cursor_cache.clear();
                }
                Task::none()
            }
            Message::WindowResized(size) => {
                let resumed = self.power.on_window_resized(size.width, size.height);
                if resumed {
                    self.refresh_active_tab_after_resume();
                }
                Task::none()
            }
            Message::CloseRequested(id) => {
                self.active_tab = None;
                for tab in self.tabs.drain(..) {
                    tab.shutdown();
                }
                if let Some(vault) = &self.vault {
                    vault.lock();
                }
                self.clear_auth_inputs();
                self.clear_change_password_inputs();
                window::close(id).chain(iced::exit())
            }
            Message::CursorBlinkTick => {
                self.power.on_blink_tick();
                if let Some(tab) = self.active_tab_ref() {
                    tab.cursor_cache.clear();
                }
                Task::none()
            }
            Message::UnlockedKeyEvent {
                key,
                modifiers,
                text,
                captured,
            } => {
                self.watchdog.record_activity(Instant::now());
                let action = classify_unlocked_key(
                    &key,
                    modifiers,
                    text.as_deref(),
                    self.search_open,
                    self.show_vault_panel && self.show_change_password,
                    captured,
                );
                match action {
                    UnlockedKeyAction::Lock => self.lock_vault(LockReason::Manual),
                    UnlockedKeyAction::ToggleSidebar => {
                        self.sidebar_open = !self.sidebar_open;
                        Task::none()
                    }
                    UnlockedKeyAction::NewTab => self.update(Message::NewDefaultTab),
                    UnlockedKeyAction::CloseTab => {
                        if let Some(id) = self.active_tab_ref().map(|t| t.session_id) {
                            self.close_tab_by_id(id);
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::NextTab => {
                        if let Some(curr) = self.active_tab
                            && let Some(next) = next_tab_index(curr, self.tabs.len())
                        {
                            self.activate_tab(next);
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::PrevTab => {
                        if let Some(curr) = self.active_tab
                            && let Some(prev) = prev_tab_index(curr, self.tabs.len())
                        {
                            self.activate_tab(prev);
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::JumpToTab(idx) => {
                        if idx < self.tabs.len() {
                            self.activate_tab(idx);
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::OpenSearch => {
                        self.search_open = true;
                        if let Some(tab) = self.active_tab_ref() {
                            tab.cursor_cache.clear();
                        }
                        operation::focus(search_input_id())
                    }
                    UnlockedKeyAction::CloseSearch => self.update(Message::CloseSearch),
                    UnlockedKeyAction::CloseVaultPanel => {
                        self.show_vault_panel = false;
                        self.show_change_password = false;
                        self.clear_change_password_inputs();
                        if let Some(tab) = self.active_tab_ref() {
                            tab.cursor_cache.clear();
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::SearchPrev => {
                        self.step_search(false);
                        Task::none()
                    }
                    UnlockedKeyAction::Copy => self.update(Message::CopySelection),
                    UnlockedKeyAction::Paste => self.update(Message::PasteClipboard),
                    UnlockedKeyAction::Scroll(delta) => {
                        self.handle_terminal_action(TerminalAction::ScrollLines(delta))
                    }
                    UnlockedKeyAction::FocusNext => operation::focus_next(),
                    UnlockedKeyAction::FocusPrevious => operation::focus_previous(),
                    UnlockedKeyAction::SendKey(tk, km) => {
                        if let Some(tab) = self.active_tab_ref() {
                            let mode = tab.engine.mode();
                            if let Some(bytes) = encode_key(&tk, km, mode) {
                                self.send_bytes_to_active_tab(bytes);
                            }
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::None => Task::none(),
                }
            }
            Message::CopySelection => {
                if let Some(tab) = self.active_tab_ref()
                    && let Some(selected) = tab.engine.selection_to_string()
                    && !selected.is_empty()
                {
                    return clipboard::write(selected);
                }
                Task::none()
            }
            Message::PasteClipboard => clipboard::read().map(Message::ClipboardRead),
            Message::ClipboardRead(Some(text)) => {
                if let Some(tab) = self.active_tab_ref()
                    && !text.is_empty()
                {
                    let bytes = encode_paste(&text, tab.engine.mode());
                    self.send_bytes_to_active_tab(bytes);
                }
                Task::none()
            }
            Message::ClipboardRead(None) => Task::none(),
            Message::ToggleSearch => {
                if self.search_open {
                    self.update(Message::CloseSearch)
                } else {
                    self.update(Message::OpenSearch)
                }
            }
            Message::OpenSearch => {
                self.search_open = true;
                if let Some(tab) = self.active_tab_ref() {
                    tab.cursor_cache.clear();
                }
                operation::focus(search_input_id())
            }
            Message::CloseSearch => {
                self.search_open = false;
                self.search_matches.clear();
                self.search_active_match = None;
                self.search_error = None;
                if let Some(tab) = self.active_tab_ref() {
                    tab.clear_all_caches();
                }
                Task::none()
            }
            Message::SearchQueryChanged(query) => {
                self.search_query = query;
                self.recompute_search();
                Task::none()
            }
            Message::ToggleSearchCase => {
                self.search_case_sensitive = !self.search_case_sensitive;
                self.recompute_search();
                Task::none()
            }
            Message::ToggleSearchRegex => {
                self.search_regex = !self.search_regex;
                self.recompute_search();
                Task::none()
            }
            Message::SearchNext => {
                self.step_search(true);
                Task::none()
            }
            Message::SearchPrev => {
                self.step_search(false);
                Task::none()
            }
            Message::SpinnerTick => {
                self.spinner_tick = self.spinner_tick.wrapping_add(1);
                Task::none()
            }
            Message::UserActivity => {
                self.watchdog.record_activity(Instant::now());
                Task::none()
            }
            Message::WatchdogTick => {
                if !matches!(self.screen, Screen::Unlocked { .. }) {
                    return Task::none();
                }
                let now_mono = Instant::now();
                let now_wall = SystemTime::now();
                let mouse_epoch = LAST_MOUSE_MOVE_EPOCH_SECS.load(Ordering::Relaxed);
                if mouse_epoch != self.last_seen_mouse_epoch {
                    self.last_seen_mouse_epoch = mouse_epoch;
                    self.watchdog.record_activity(now_mono);
                }
                if let Some(reason) = self.watchdog.check(now_mono, now_wall) {
                    tracing::info!(?reason, "auto-locking vault");
                    return self.lock_vault(reason);
                }
                Task::none()
            }
            Message::FocusNext => operation::focus_next(),
            Message::FocusPrevious => operation::focus_previous(),
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![window::close_requests().map(Message::CloseRequested)];

        if self.config.theme_mode == ThemeMode::System {
            subs.push(system::theme_changes().map(Message::SystemThemeDetected));
        }

        if self.busy {
            subs.push(
                iced::time::every(Duration::from_millis(SPINNER_TICK_MS))
                    .map(|_| Message::SpinnerTick),
            );
        }

        match self.screen {
            Screen::Unlocked { .. } => {
                subs.push(event::listen_with(unlocked_event_filter));
                if self.watchdog.should_poll() {
                    subs.push(
                        iced::time::every(Duration::from_secs(WATCHDOG_TICK_SECS))
                            .map(|_| Message::WatchdogTick),
                    );
                }
                if let Some(tab) = self.active_tab_ref()
                    && !tab.exited
                    && self.power.should_schedule_terminal_redraws(true)
                {
                    subs.push(Subscription::run_with(
                        TerminalStreamKey {
                            session_id: tab.session_id,
                            engine: tab.engine.clone(),
                            cancel: tab.cancel.clone(),
                        },
                        terminal_redraw_stream,
                    ));

                    if self.power.should_blink_cursor(self.is_terminal_focused()) {
                        subs.push(
                            iced::time::every(CURSOR_BLINK_INTERVAL)
                                .map(|_| Message::CursorBlinkTick),
                        );
                    }
                }
            }
            Screen::Setup | Screen::Locked { .. } => {
                subs.push(event::listen_with(auth_event_filter));
            }
            Screen::Opening => {}
        }

        Subscription::batch(subs)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let ui = self.active_theme.ui;

        match &self.screen {
            Screen::Opening => unlock::opening_view(ui, self.spinner_tick, self.error.as_deref()),
            Screen::Setup => unlock::setup_view(SetupViewProps {
                ui,
                vault_path: &self.vault_path_display,
                password: self.password.as_str(),
                confirm: self.confirm_password.as_str(),
                show_password: self.show_password,
                busy: self.busy,
                spinner_tick: self.spinner_tick,
                error: self.error.as_deref(),
            }),
            Screen::Locked { reason } => unlock::lock_view(LockViewProps {
                ui,
                vault_path: &self.vault_path_display,
                password: self.password.as_str(),
                show_password: self.show_password,
                busy: self.busy,
                spinner_tick: self.spinner_tick,
                lock_reason: *reason,
                error: self.error.as_deref(),
            }),
            Screen::Unlocked { meta } => {
                let terminal_focused = self.is_terminal_focused();
                let cursor_visible = self.power.is_cursor_visible();

                let tab_summaries: Vec<TabSummary> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(idx, tab)| TabSummary {
                        id: tab.session_id,
                        title: tab.display_title(),
                        exited: tab.exited,
                        active: self.active_tab == Some(idx),
                    })
                    .collect();

                let appearance_el = if self.show_appearance_panel {
                    let entries: Vec<GalleryEntry<'_>> = self
                        .theme_catalog
                        .iter()
                        .enumerate()
                        .map(|(idx, summary)| GalleryEntry {
                            summary,
                            preview: self.gallery_previews.get(idx).copied().flatten(),
                        })
                        .collect();
                    Some(appearance_panel(AppearancePanelProps {
                        ui,
                        config: &self.config,
                        active_theme_name: &self.active_theme.name,
                        active_theme_variant: self.active_theme.variant.label(),
                        gallery: entries,
                        themes_dir_display: &self.themes_dir_display,
                    }))
                } else {
                    None
                };

                let terminal_el: Element<'_, Message> = if let Some(tab) = self.active_tab_ref() {
                    TerminalView {
                        engine: &tab.engine,
                        grid_cache: &tab.grid_cache,
                        cursor_cache: &tab.cursor_cache,
                        palette: &self.active_theme.terminal,
                        metrics: self.metrics,
                        focused: terminal_focused,
                        cursor_visible,
                        cursor_style: self.config.cursor_style,
                        search_matches: &self.search_matches,
                        active_match: self.search_active_match,
                    }
                    .show(Message::TerminalAction)
                } else {
                    container(
                        column![
                            text("No open terminal tabs").size(16).color(ui.text_muted),
                            button(text("Open Default Shell (Ctrl+Shift+T)").size(13))
                                .padding([8, 16])
                                .style(move |theme, status| {
                                    secondary_button_style(ui, theme, status)
                                })
                                .on_press(Message::NewDefaultTab),
                        ]
                        .spacing(12)
                        .align_x(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into()
                };

                unlock::unlocked_view(
                    UnlockedViewProps {
                        ui,
                        vault_id: &meta.vault_id,
                        vault_path: &self.vault_path_display,
                        auto_lock: self.watchdog.timeout,
                        lock_on_sleep: self.watchdog.lock_on_sleep,
                        sidebar_open: self.sidebar_open,
                        show_vault_panel: self.show_vault_panel,
                        show_appearance_panel: self.show_appearance_panel,
                        show_change_password: self.show_change_password,
                        current_password: self.current_password.as_str(),
                        new_password: self.new_password.as_str(),
                        confirm_new_password: self.confirm_new_password.as_str(),
                        busy: self.busy,
                        spinner_tick: self.spinner_tick,
                        status_message: self.status_message.as_deref(),
                        error: self.error.as_deref(),
                        shells: &self.shells,
                        tabs: tab_summaries,
                        search_open: self.search_open,
                        search_query: &self.search_query,
                        search_case_sensitive: self.search_case_sensitive,
                        search_regex: self.search_regex,
                        search_match_count: self.search_matches.len(),
                        search_active_match: self.search_active_match,
                        search_error: self.search_error.as_deref(),
                        active_tab_exited: self.active_tab_ref().is_some_and(|t| t.exited),
                        terminal_error: self.terminal_error.as_deref(),
                    },
                    appearance_el,
                    terminal_el,
                )
            }
        }
    }
}

fn spawn_local_terminal(
    session_id: u64,
    replace_tab_id: Option<u64>,
    shell: ShellProfile,
    cols: usize,
    rows: usize,
) -> Result<SpawnedTerminal, String> {
    let cols_u16 = cols.clamp(2, usize::from(u16::MAX)) as u16;
    let rows_u16 = rows.clamp(1, usize::from(u16::MAX)) as u16;
    let cancel = CancellationToken::new();
    let spawn_cfg = PtySpawnConfig::from_shell(
        &shell,
        PtyDimensions {
            cols: cols_u16,
            rows: rows_u16,
        },
    );

    let (pty, rx) = PtySession::spawn(spawn_cfg, cancel.clone()).map_err(|e| e.to_string())?;
    let pty = Arc::new(pty);
    let pty_for_dsr = Arc::clone(&pty);

    let engine = TerminalEngine::new(
        usize::from(cols_u16),
        usize::from(rows_u16),
        DEFAULT_SCROLLBACK_LINES,
        move |reply| {
            let _ = pty_for_dsr.try_write(reply);
        },
    )
    .map_err(|e| e.to_string())?;

    drop(engine.attach_byte_stream(rx, cancel.clone()));

    Ok(SpawnedTerminal {
        session_id,
        replace_tab_id,
        shell,
        pty,
        engine,
        cancel,
        cols: usize::from(cols_u16),
        rows: usize::from(rows_u16),
    })
}

fn terminal_redraw_stream(
    key: &TerminalStreamKey,
) -> impl iced::futures::Stream<Item = Message> + use<> {
    let session_id = key.session_id;
    let engine = key.engine.clone();
    let session_cancel = key.cancel.clone();

    iced::stream::channel(2, async move |mut output| {
        let sub_cancel = session_cancel.child_token();
        let _drop_guard = sub_cancel.clone().drop_guard();
        let mut rx = engine.spawn_coalescer(DEFAULT_COALESCE_INTERVAL, sub_cancel);
        while rx.recv().await.is_some() {
            if output
                .send(Message::TerminalRedraw(session_id))
                .await
                .is_err()
            {
                return;
            }
        }
        if session_cancel.is_cancelled() {
            let _ = output.send(Message::TerminalExited(session_id)).await;
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
enum UnlockedKeyAction {
    Lock,
    ToggleSidebar,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    JumpToTab(usize),
    OpenSearch,
    CloseSearch,
    CloseVaultPanel,
    SearchPrev,
    Copy,
    Paste,
    Scroll(i32),
    FocusNext,
    FocusPrevious,
    SendKey(TerminalKey, KeyModifiers),
    None,
}

fn classify_unlocked_key(
    key: &Key,
    modifiers: Modifiers,
    text: Option<&str>,
    search_open: bool,
    vault_input_open: bool,
    captured: bool,
) -> UnlockedKeyAction {
    if modifiers.command()
        && modifiers.shift()
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("l"))
    {
        return UnlockedKeyAction::Lock;
    }

    let is_sidebar_toggle = ((modifiers.control() && modifiers.shift())
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.shift()))
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("b"));
    if is_sidebar_toggle {
        return UnlockedKeyAction::ToggleSidebar;
    }

    let is_new_tab = ((modifiers.control() && modifiers.shift())
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.shift()))
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("t"));
    if is_new_tab {
        return UnlockedKeyAction::NewTab;
    }

    let is_close_tab = ((modifiers.control() && modifiers.shift())
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.shift()))
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("w"));
    if is_close_tab {
        return UnlockedKeyAction::CloseTab;
    }

    if modifiers.control() && *key == Key::Named(Named::Tab) {
        return if modifiers.shift() {
            UnlockedKeyAction::PrevTab
        } else {
            UnlockedKeyAction::NextTab
        };
    }

    if modifiers.control() && !modifiers.shift() && *key == Key::Named(Named::PageDown) {
        return UnlockedKeyAction::NextTab;
    }
    if modifiers.control() && !modifiers.shift() && *key == Key::Named(Named::PageUp) {
        return UnlockedKeyAction::PrevTab;
    }

    let jump_modifier = (modifiers.alt() && !modifiers.control())
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.control());
    if jump_modifier
        && let Key::Character(c) = key
        && let Some(digit) = c.chars().next().filter(|d| ('1'..='9').contains(d))
    {
        return UnlockedKeyAction::JumpToTab((digit as u8 - b'1') as usize);
    }

    if modifiers.command()
        && !modifiers.alt()
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("f"))
    {
        return UnlockedKeyAction::OpenSearch;
    }

    if *key == Key::Named(Named::Escape) {
        if search_open {
            return UnlockedKeyAction::CloseSearch;
        }
        if vault_input_open {
            return UnlockedKeyAction::CloseVaultPanel;
        }
    }

    if search_open && *key == Key::Named(Named::Enter) && modifiers.shift() {
        return UnlockedKeyAction::SearchPrev;
    }

    if search_open || vault_input_open || captured {
        if vault_input_open && !captured && *key == Key::Named(Named::Tab) {
            return if modifiers.shift() {
                UnlockedKeyAction::FocusPrevious
            } else {
                UnlockedKeyAction::FocusNext
            };
        }
        return UnlockedKeyAction::None;
    }

    let is_copy = (modifiers.control() && modifiers.shift()
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.shift()))
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("c"));
    if is_copy {
        return UnlockedKeyAction::Copy;
    }

    let is_paste = (modifiers.control() && modifiers.shift()
        || (cfg!(target_os = "macos") && modifiers.logo() && !modifiers.shift()))
        && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("v"));
    if is_paste {
        return UnlockedKeyAction::Paste;
    }

    if modifiers.shift() && *key == Key::Named(Named::PageUp) {
        return UnlockedKeyAction::Scroll(12);
    }
    if modifiers.shift() && *key == Key::Named(Named::PageDown) {
        return UnlockedKeyAction::Scroll(-12);
    }

    if let Some((tk, km)) = map_iced_key(key, modifiers, text) {
        return UnlockedKeyAction::SendKey(tk, km);
    }

    UnlockedKeyAction::None
}

fn auth_event_filter(event: Event, status: Status, _id: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::Focused) => return Some(Message::WindowFocused(true)),
        Event::Window(window::Event::Unfocused) => return Some(Message::WindowFocused(false)),
        Event::Window(window::Event::Resized(size)) => return Some(Message::WindowResized(size)),
        _ => {}
    }
    if status == Status::Captured {
        return None;
    }
    if let Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(Named::Tab),
        modifiers,
        ..
    }) = event
    {
        return Some(if modifiers.shift() {
            Message::FocusPrevious
        } else {
            Message::FocusNext
        });
    }
    None
}

fn unlocked_event_filter(event: Event, status: Status, _id: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::Focused) => Some(Message::WindowFocused(true)),
        Event::Window(window::Event::Unfocused) => Some(Message::WindowFocused(false)),
        Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            ..
        }) => Some(Message::UnlockedKeyEvent {
            key,
            modifiers,
            text: text.map(|s| s.to_string()),
            captured: status == Status::Captured,
        }),
        Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. }) => {
            Some(Message::UserActivity)
        }
        Event::Mouse(mouse::Event::CursorMoved { .. }) => {
            if let Ok(d) = SystemTime::now().duration_since(UNIX_EPOCH) {
                LAST_MOUSE_MOVE_EPOCH_SECS.store(d.as_secs(), Ordering::Relaxed);
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_lock_timeouts_map_to_expected_durations() {
        assert_eq!(
            AutoLockTimeout::FiveMinutes.duration(),
            Some(Duration::from_secs(5 * 60))
        );
        assert_eq!(
            AutoLockTimeout::FifteenMinutes.duration(),
            Some(Duration::from_secs(15 * 60))
        );
        assert_eq!(AutoLockTimeout::Never.duration(), None);
    }

    #[test]
    fn idle_watchdog_triggers_on_idle_timeout_and_resets_on_activity() {
        let t0 = Instant::now();
        let w0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut wd = IdleWatchdog::new(AutoLockTimeout::FiveMinutes, true, t0, w0);
        assert!(wd.should_poll());

        for secs in (15..=285).step_by(15) {
            assert_eq!(
                wd.check(
                    t0 + Duration::from_secs(secs),
                    w0 + Duration::from_secs(secs),
                ),
                None
            );
        }

        wd.record_activity(t0 + Duration::from_secs(290));
        assert_eq!(
            wd.check(t0 + Duration::from_secs(300), w0 + Duration::from_secs(300)),
            None
        );

        let mut cursor = 300_u64;
        let mut reason = None;
        while cursor <= 600 {
            cursor += 15;
            reason = wd.check(
                t0 + Duration::from_secs(cursor),
                w0 + Duration::from_secs(cursor),
            );
            if reason.is_some() {
                break;
            }
        }
        assert_eq!(reason, Some(LockReason::IdleTimeout));
    }

    #[test]
    fn idle_watchdog_detects_os_sleep_even_when_idle_timeout_is_never() {
        let t0 = Instant::now();
        let w0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut wd = IdleWatchdog::new(AutoLockTimeout::Never, true, t0, w0);
        assert!(wd.should_poll());

        let reason = wd.check(t0 + Duration::from_secs(15), w0 + Duration::from_secs(90));
        assert_eq!(reason, Some(LockReason::OsSleepResume));
    }

    #[test]
    fn idle_watchdog_disables_polling_when_never_and_sleep_lock_off() {
        let t0 = Instant::now();
        let w0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let wd = IdleWatchdog::new(AutoLockTimeout::Never, false, t0, w0);
        assert!(!wd.should_poll());
    }

    #[test]
    fn resolves_vault_path_with_override_and_platform_defaults() {
        let custom = PathBuf::from("custom/vault.db");
        assert_eq!(
            resolve_vault_path_from(Some(custom.clone()), None, None, None),
            custom
        );

        let fallback = resolve_vault_path_from(
            None,
            Some(PathBuf::from("C:/Users/Test/AppData/Roaming")),
            Some(PathBuf::from("/home/test")),
            Some(PathBuf::from("/xdg")),
        );
        assert_eq!(
            fallback.file_name().and_then(|n| n.to_str()),
            Some("vault.db")
        );
    }

    #[test]
    fn message_debug_redacts_password_inputs() {
        for msg in [
            Message::PasswordChanged("super-secret-password".into()),
            Message::ConfirmChanged("super-secret-password".into()),
            Message::CurrentPasswordChanged("super-secret-password".into()),
            Message::NewPasswordChanged("super-secret-password".into()),
            Message::ConfirmNewPasswordChanged("super-secret-password".into()),
            Message::ClipboardRead(Some("secret-clipboard".into())),
        ] {
            let formatted = format!("{msg:?}");
            assert!(!formatted.contains("super-secret-password"));
            assert!(!formatted.contains("secret-clipboard"));
            assert!(formatted.contains("[REDACTED]"));
        }
    }

    #[test]
    fn key_classifier_routes_tabs_sidebar_shortcuts_and_isolates_vault_inputs() {
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("t".into()),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::NewTab
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("w".into()),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::CloseTab
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Named(Named::Tab),
                Modifiers::CTRL,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::NextTab
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Named(Named::Tab),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::PrevTab
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("3".into()),
                Modifiers::ALT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::JumpToTab(2)
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("b".into()),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::ToggleSidebar
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("b".into()),
                Modifiers::CTRL,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::SendKey(
                TerminalKey::Char("b".into()),
                KeyModifiers {
                    ctrl: true,
                    ..KeyModifiers::default()
                }
            )
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("f".into()),
                Modifiers::COMMAND,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::OpenSearch
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("l".into()),
                Modifiers::COMMAND | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::Lock
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("l".into()),
                Modifiers::CTRL,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::SendKey(
                TerminalKey::Char("l".into()),
                KeyModifiers {
                    ctrl: true,
                    ..KeyModifiers::default()
                }
            )
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("s".into()),
                Modifiers::empty(),
                Some("s"),
                false,
                true,
                false,
            ),
            UnlockedKeyAction::None
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Named(Named::Escape),
                Modifiers::empty(),
                None,
                true,
                false,
                false,
            ),
            UnlockedKeyAction::CloseSearch
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Named(Named::Escape),
                Modifiers::empty(),
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::SendKey(TerminalKey::Escape, KeyModifiers::default())
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("c".into()),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::Copy
        );
        assert_eq!(
            classify_unlocked_key(
                &Key::Character("v".into()),
                Modifiers::CTRL | Modifiers::SHIFT,
                None,
                false,
                false,
                false,
            ),
            UnlockedKeyAction::Paste
        );
    }

    #[test]
    fn truncates_long_tab_titles_cleanly() {
        assert_eq!(truncate_title("PowerShell 7", 24), "PowerShell 7");
        assert_eq!(
            truncate_title("user@very-long-production-hostname:/var/log/nginx", 16),
            "user@very-long-p…"
        );
    }
}

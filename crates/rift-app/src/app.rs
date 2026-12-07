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
use iced::widget::{container, operation, text};
use iced::{Alignment, Element, Length, Subscription, Task, Theme, window};
use rift_pty::{PtyDimensions, PtySession, PtySpawnConfig, ShellProfile, detect_shells};
use rift_term::{
    DEFAULT_COALESCE_INTERVAL, DEFAULT_SCROLLBACK_LINES, KeyModifiers, SearchMatch, TerminalEngine,
    TerminalKey, TerminalPalette, encode_key, encode_paste,
};
use rift_vault::{SecretString, Vault, VaultMeta};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::views::unlock::{
    self, LockViewProps, SetupViewProps, UnlockedViewProps, confirm_input_id,
    current_password_input_id, password_input_id, search_input_id, validate_setup_passwords,
};
use crate::widgets::terminal_view::{CellMetrics, TerminalAction, TerminalView, map_iced_key};

const WATCHDOG_TICK_SECS: u64 = 15;
const SLEEP_JUMP_THRESHOLD_SECS: u64 = 35;
const SPINNER_TICK_MS: u64 = 120;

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
    pub shell: ShellProfile,
    pub pty: Arc<PtySession>,
    pub engine: TerminalEngine,
    pub cancel: CancellationToken,
    pub cols: usize,
    pub rows: usize,
}

struct LocalTerminal {
    session_id: u64,
    shell: ShellProfile,
    pty: Arc<PtySession>,
    engine: TerminalEngine,
    cancel: CancellationToken,
    cache: Cache,
    cols: usize,
    rows: usize,
    exited: bool,
}

impl LocalTerminal {
    fn from_spawned(spawned: SpawnedTerminal) -> Self {
        Self {
            session_id: spawned.session_id,
            shell: spawned.shell,
            pty: spawned.pty,
            engine: spawned.engine,
            cancel: spawned.cancel,
            cache: Cache::new(),
            cols: spawned.cols,
            rows: spawned.rows,
            exited: false,
        }
    }

    fn shutdown(&self) {
        self.cancel.cancel();
        self.pty.close();
    }
}

impl Drop for LocalTerminal {
    fn drop(&mut self) {
        self.shutdown();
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
    ToggleVaultPanel,
    ToggleChangePassword,
    CurrentPasswordChanged(String),
    NewPasswordChanged(String),
    ConfirmNewPasswordChanged(String),
    SubmitChangePassword,
    PasswordUpdated(Result<(), String>),
    SelectShell(String),
    RestartTerminal,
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
            Self::ToggleVaultPanel => f.write_str("ToggleVaultPanel"),
            Self::ToggleChangePassword => f.write_str("ToggleChangePassword"),
            Self::CurrentPasswordChanged(_) => f.write_str("CurrentPasswordChanged([REDACTED])"),
            Self::NewPasswordChanged(_) => f.write_str("NewPasswordChanged([REDACTED])"),
            Self::ConfirmNewPasswordChanged(_) => {
                f.write_str("ConfirmNewPasswordChanged([REDACTED])")
            }
            Self::SubmitChangePassword => f.write_str("SubmitChangePassword"),
            Self::PasswordUpdated(res) => write!(f, "PasswordUpdated(ok={})", res.is_ok()),
            Self::SelectShell(id) => write!(f, "SelectShell({id})"),
            Self::RestartTerminal => f.write_str("RestartTerminal"),
            Self::TerminalSpawned(res) => write!(f, "TerminalSpawned(ok={})", res.is_ok()),
            Self::TerminalRedraw(id) => write!(f, "TerminalRedraw({id})"),
            Self::TerminalExited(id) => write!(f, "TerminalExited({id})"),
            Self::TerminalAction(action) => write!(f, "TerminalAction({action:?})"),
            Self::UnlockedKeyEvent { .. } => f.write_str("UnlockedKeyEvent([REDACTED])"),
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
    vault: Option<Arc<Vault>>,
    screen: Screen,
    password: Zeroizing<String>,
    confirm_password: Zeroizing<String>,
    show_password: bool,
    show_vault_panel: bool,
    show_change_password: bool,
    current_password: Zeroizing<String>,
    new_password: Zeroizing<String>,
    confirm_new_password: Zeroizing<String>,
    busy: bool,
    spinner_tick: usize,
    error: Option<String>,
    status_message: Option<String>,
    watchdog: IdleWatchdog,
    last_seen_mouse_epoch: u64,
    shells: Vec<ShellProfile>,
    active_shell_id: Option<String>,
    next_session_id: u64,
    terminal: Option<LocalTerminal>,
    terminal_error: Option<String>,
    terminal_grid_hint: (usize, usize),
    metrics: CellMetrics,
    palette: TerminalPalette,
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

        let now_mono = Instant::now();
        let now_wall = SystemTime::now();

        let app = Self {
            vault_path,
            vault_path_display,
            vault: None,
            screen: Screen::Opening,
            password: Zeroizing::new(String::new()),
            confirm_password: Zeroizing::new(String::new()),
            show_password: false,
            show_vault_panel: false,
            show_change_password: false,
            current_password: Zeroizing::new(String::new()),
            new_password: Zeroizing::new(String::new()),
            confirm_new_password: Zeroizing::new(String::new()),
            busy: true,
            spinner_tick: 0,
            error: None,
            status_message: None,
            watchdog: IdleWatchdog::new(AutoLockTimeout::FiveMinutes, true, now_mono, now_wall),
            last_seen_mouse_epoch: 0,
            shells: Vec::new(),
            active_shell_id: None,
            next_session_id: 1,
            terminal: None,
            terminal_error: None,
            terminal_grid_hint: (
                usize::from(PtyDimensions::DEFAULT.cols),
                usize::from(PtyDimensions::DEFAULT.rows),
            ),
            metrics: CellMetrics::default_monospace(),
            palette: TerminalPalette::rift_dark(),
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

        (app, Task::batch([open_vault, detect_shells_task]))
    }

    pub fn title(&self) -> String {
        match &self.screen {
            Screen::Opening => "RiftSSH — Opening Vault".into(),
            Screen::Setup => "RiftSSH — Create Master Vault".into(),
            Screen::Locked { .. } => "RiftSSH — Locked".into(),
            Screen::Unlocked { .. } => {
                if let Some(term) = &self.terminal {
                    if let Some(title) = term.engine.title() {
                        return format!("RiftSSH — {title}");
                    }
                    return format!("RiftSSH — {}", term.shell.label);
                }
                "RiftSSH".into()
            }
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::Dark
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

    fn preferred_shell(&self) -> Option<ShellProfile> {
        if let Some(active_id) = &self.active_shell_id
            && let Some(found) = self.shells.iter().find(|s| &s.id == active_id)
        {
            return Some(found.clone());
        }
        self.shells
            .iter()
            .find(|s| s.is_default)
            .or_else(|| self.shells.first())
            .cloned()
    }

    fn spawn_shell_task(&mut self, shell: ShellProfile) -> Task<Message> {
        if let Some(old) = self.terminal.take() {
            old.shutdown();
        }
        self.terminal_error = None;
        self.active_shell_id = Some(shell.id.clone());
        self.search_matches.clear();
        self.search_active_match = None;
        self.search_error = None;

        let session_id = self.next_session_id;
        self.next_session_id = self.next_session_id.wrapping_add(1);
        let (cols, rows) = self.terminal_grid_hint;

        Task::perform(
            async move { spawn_local_terminal(session_id, shell, cols, rows) },
            Message::TerminalSpawned,
        )
    }

    fn recompute_search(&mut self) {
        self.search_error = None;
        self.search_matches.clear();
        self.search_active_match = None;

        let Some(term) = &self.terminal else {
            return;
        };
        if self.search_query.is_empty() {
            term.cache.clear();
            return;
        }
        match term.engine.search_scrollback(
            &self.search_query,
            self.search_case_sensitive,
            self.search_regex,
        ) {
            Ok(matches) => {
                if !matches.is_empty() {
                    let idx = matches.len() - 1;
                    term.engine.scroll_to_line(matches[idx].start.line);
                    self.search_active_match = Some(idx);
                }
                self.search_matches = matches;
            }
            Err(err) => {
                self.search_error = Some(err.to_string());
            }
        }
        term.cache.clear();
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
        if let Some(term) = &self.terminal {
            term.engine
                .scroll_to_line(self.search_matches[next].start.line);
            term.cache.clear();
        }
    }

    fn send_bytes_to_terminal(&self, bytes: Vec<u8>) {
        if let Some(term) = &self.terminal
            && !term.exited
        {
            term.engine.scroll_to_bottom();
            let _ = term.pty.try_write(bytes);
        }
    }

    fn handle_terminal_action(&mut self, action: TerminalAction) -> Task<Message> {
        self.watchdog.record_activity(Instant::now());
        match action {
            TerminalAction::Resize { cols, rows } => {
                self.terminal_grid_hint = (cols, rows);
                if let Some(term) = &mut self.terminal
                    && (term.cols != cols || term.rows != rows)
                {
                    term.cols = cols;
                    term.rows = rows;
                    let _ = term.engine.resize(cols, rows);
                    let _ = term.pty.resize(PtyDimensions {
                        cols: cols.min(usize::from(u16::MAX)) as u16,
                        rows: rows.min(usize::from(u16::MAX)) as u16,
                    });
                    term.cache.clear();
                }
                Task::none()
            }
            TerminalAction::SelectionStart { col, row, side, ty } => {
                if let Some(term) = &self.terminal {
                    let pt = term.engine.viewport_to_point(col, row);
                    term.engine.start_selection(pt, side, ty);
                    term.cache.clear();
                }
                Task::none()
            }
            TerminalAction::SelectionUpdate { col, row, side } => {
                if let Some(term) = &self.terminal {
                    let pt = term.engine.viewport_to_point(col, row);
                    term.engine.update_selection(pt, side);
                    term.cache.clear();
                }
                Task::none()
            }
            TerminalAction::SelectionFinish { dragged } => {
                if !dragged && let Some(term) = &self.terminal {
                    term.engine.clear_selection();
                    term.cache.clear();
                }
                Task::none()
            }
            TerminalAction::ScrollLines(delta) => {
                if let Some(term) = &self.terminal {
                    term.engine.scroll(delta);
                    term.cache.clear();
                }
                Task::none()
            }
            TerminalAction::RightClickCopyOrPaste => {
                if let Some(term) = &self.terminal
                    && let Some(selected) = term.engine.selection_to_string()
                    && !selected.is_empty()
                {
                    term.engine.clear_selection();
                    term.cache.clear();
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
                    && self.terminal.is_none()
                    && let Some(shell) = self.preferred_shell()
                {
                    return self.spawn_shell_task(shell);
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
                self.last_seen_mouse_epoch = LAST_MOUSE_MOVE_EPOCH_SECS.load(Ordering::Relaxed);
                self.screen = Screen::Unlocked { meta };

                if let Some(term) = &self.terminal {
                    term.engine.mark_dirty();
                    term.cache.clear();
                    return Task::none();
                }
                if let Some(shell) = self.preferred_shell() {
                    return self.spawn_shell_task(shell);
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
            Message::ToggleVaultPanel => {
                self.show_vault_panel = !self.show_vault_panel;
                if !self.show_vault_panel {
                    self.show_change_password = false;
                    self.clear_change_password_inputs();
                }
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
            Message::SelectShell(shell_id) => {
                if let Some(shell) = self.shells.iter().find(|s| s.id == shell_id).cloned() {
                    return self.spawn_shell_task(shell);
                }
                Task::none()
            }
            Message::RestartTerminal => {
                if let Some(shell) = self.preferred_shell() {
                    return self.spawn_shell_task(shell);
                }
                Task::none()
            }
            Message::TerminalSpawned(Ok(spawned)) => {
                tracing::info!(
                    session_id = spawned.session_id,
                    shell = %spawned.shell.label,
                    cols = spawned.cols,
                    rows = spawned.rows,
                    "local terminal session started"
                );
                let mut local = LocalTerminal::from_spawned(spawned);
                let (hint_cols, hint_rows) = self.terminal_grid_hint;
                if local.cols != hint_cols || local.rows != hint_rows {
                    local.cols = hint_cols;
                    local.rows = hint_rows;
                    let _ = local.engine.resize(hint_cols, hint_rows);
                    let _ = local.pty.resize(PtyDimensions {
                        cols: hint_cols.min(usize::from(u16::MAX)) as u16,
                        rows: hint_rows.min(usize::from(u16::MAX)) as u16,
                    });
                }
                local.engine.mark_dirty();
                local.cache.clear();
                self.terminal = Some(local);
                self.terminal_error = None;
                Task::none()
            }
            Message::TerminalSpawned(Err(err)) => {
                tracing::error!(error = %err, "failed to spawn local terminal");
                self.terminal_error = Some(err);
                Task::none()
            }
            Message::TerminalRedraw(session_id) => {
                if let Some(term) = &self.terminal
                    && term.session_id == session_id
                {
                    term.cache.clear();
                }
                Task::none()
            }
            Message::TerminalExited(session_id) => {
                if let Some(term) = &mut self.terminal
                    && term.session_id == session_id
                {
                    term.exited = true;
                    term.cache.clear();
                }
                Task::none()
            }
            Message::TerminalAction(action) => self.handle_terminal_action(action),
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
                    UnlockedKeyAction::OpenSearch => {
                        self.search_open = true;
                        operation::focus(search_input_id())
                    }
                    UnlockedKeyAction::CloseSearch => {
                        self.search_open = false;
                        self.search_matches.clear();
                        self.search_active_match = None;
                        self.search_error = None;
                        if let Some(term) = &self.terminal {
                            term.cache.clear();
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::CloseVaultPanel => {
                        self.show_vault_panel = false;
                        self.show_change_password = false;
                        self.clear_change_password_inputs();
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
                        if let Some(term) = &self.terminal {
                            let mode = term.engine.mode();
                            if let Some(bytes) = encode_key(&tk, km, mode) {
                                self.send_bytes_to_terminal(bytes);
                            }
                        }
                        Task::none()
                    }
                    UnlockedKeyAction::None => Task::none(),
                }
            }
            Message::CopySelection => {
                if let Some(term) = &self.terminal
                    && let Some(selected) = term.engine.selection_to_string()
                    && !selected.is_empty()
                {
                    return clipboard::write(selected);
                }
                Task::none()
            }
            Message::PasteClipboard => clipboard::read().map(Message::ClipboardRead),
            Message::ClipboardRead(Some(text)) => {
                if let Some(term) = &self.terminal
                    && !text.is_empty()
                {
                    let bytes = encode_paste(&text, term.engine.mode());
                    self.send_bytes_to_terminal(bytes);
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
                operation::focus(search_input_id())
            }
            Message::CloseSearch => {
                self.search_open = false;
                self.search_matches.clear();
                self.search_active_match = None;
                self.search_error = None;
                if let Some(term) = &self.terminal {
                    term.cache.clear();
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
        let mut subs = Vec::new();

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
                if let Some(term) = &self.terminal
                    && !term.exited
                {
                    subs.push(Subscription::run_with(
                        TerminalStreamKey {
                            session_id: term.session_id,
                            engine: term.engine.clone(),
                            cancel: term.cancel.clone(),
                        },
                        terminal_redraw_stream,
                    ));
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
        match &self.screen {
            Screen::Opening => unlock::opening_view(self.spinner_tick, self.error.as_deref()),
            Screen::Setup => unlock::setup_view(SetupViewProps {
                vault_path: &self.vault_path_display,
                password: self.password.as_str(),
                confirm: self.confirm_password.as_str(),
                show_password: self.show_password,
                busy: self.busy,
                spinner_tick: self.spinner_tick,
                error: self.error.as_deref(),
            }),
            Screen::Locked { reason } => unlock::lock_view(LockViewProps {
                vault_path: &self.vault_path_display,
                password: self.password.as_str(),
                show_password: self.show_password,
                busy: self.busy,
                spinner_tick: self.spinner_tick,
                lock_reason: *reason,
                error: self.error.as_deref(),
            }),
            Screen::Unlocked { meta } => {
                let terminal_focused =
                    !self.search_open && !(self.show_vault_panel && self.show_change_password);
                let terminal_el: Element<'_, Message> = if let Some(term) = &self.terminal {
                    TerminalView {
                        engine: &term.engine,
                        cache: &term.cache,
                        palette: &self.palette,
                        metrics: self.metrics,
                        focused: terminal_focused,
                        search_matches: &self.search_matches,
                        active_match: self.search_active_match,
                    }
                    .show(Message::TerminalAction)
                } else {
                    container(text("Starting local shell...").size(13))
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .into()
                };

                unlock::unlocked_view(
                    UnlockedViewProps {
                        vault_id: &meta.vault_id,
                        vault_path: &self.vault_path_display,
                        auto_lock: self.watchdog.timeout,
                        lock_on_sleep: self.watchdog.lock_on_sleep,
                        show_vault_panel: self.show_vault_panel,
                        show_change_password: self.show_change_password,
                        current_password: self.current_password.as_str(),
                        new_password: self.new_password.as_str(),
                        confirm_new_password: self.confirm_new_password.as_str(),
                        busy: self.busy,
                        spinner_tick: self.spinner_tick,
                        status_message: self.status_message.as_deref(),
                        error: self.error.as_deref(),
                        shells: &self.shells,
                        active_shell_id: self.active_shell_id.as_deref(),
                        search_open: self.search_open,
                        search_query: &self.search_query,
                        search_case_sensitive: self.search_case_sensitive,
                        search_regex: self.search_regex,
                        search_match_count: self.search_matches.len(),
                        search_active_match: self.search_active_match,
                        search_error: self.search_error.as_deref(),
                        terminal_exited: self.terminal.as_ref().is_some_and(|t| t.exited),
                        terminal_error: self.terminal_error.as_deref(),
                    },
                    terminal_el,
                )
            }
        }
    }
}

fn spawn_local_terminal(
    session_id: u64,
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
    fn key_classifier_routes_terminal_shortcuts_and_isolates_vault_inputs() {
        // Ctrl+F opens search.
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

        // Ctrl+Shift+L locks vault, while Ctrl+L passes to terminal (clear screen).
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

        // Password input open MUST block forwarding keys to terminal!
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

        // Escape closes search when open, or forwards to terminal otherwise.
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

        // Ctrl+Shift+C copies selection, Ctrl+Shift+V pastes clipboard.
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
}

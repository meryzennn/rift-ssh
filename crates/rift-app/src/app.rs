use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iced::event::{self, Event, Status};
use iced::keyboard::{self, Key, key::Named};
use iced::mouse;
use iced::widget::operation;
use iced::{Element, Subscription, Task, Theme, window};
use rift_vault::{SecretString, Vault, VaultMeta};
use zeroize::Zeroizing;

use crate::views::unlock::{
    self, LockViewProps, SetupViewProps, UnlockedViewProps, confirm_input_id,
    current_password_input_id, password_input_id, validate_setup_passwords,
};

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
pub enum Message {
    VaultOpened(Result<(Arc<Vault>, bool), String>),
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
    ToggleChangePassword,
    CurrentPasswordChanged(String),
    NewPasswordChanged(String),
    ConfirmNewPasswordChanged(String),
    SubmitChangePassword,
    PasswordUpdated(Result<(), String>),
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
            Self::ToggleChangePassword => f.write_str("ToggleChangePassword"),
            Self::CurrentPasswordChanged(_) => f.write_str("CurrentPasswordChanged([REDACTED])"),
            Self::NewPasswordChanged(_) => f.write_str("NewPasswordChanged([REDACTED])"),
            Self::ConfirmNewPasswordChanged(_) => {
                f.write_str("ConfirmNewPasswordChanged([REDACTED])")
            }
            Self::SubmitChangePassword => f.write_str("SubmitChangePassword"),
            Self::PasswordUpdated(res) => write!(f, "PasswordUpdated(ok={})", res.is_ok()),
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
        };

        let task = Task::perform(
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

        (app, task)
    }

    pub fn title(&self) -> String {
        match &self.screen {
            Screen::Opening => "RiftSSH — Opening Vault".into(),
            Screen::Setup => "RiftSSH — Create Master Vault".into(),
            Screen::Locked { .. } => "RiftSSH — Locked".into(),
            Screen::Unlocked { .. } => "RiftSSH".into(),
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
        self.show_change_password = false;
        self.busy = false;
        self.error = None;
        self.status_message = None;
        self.screen = Screen::Locked {
            reason: Some(reason),
        };
        operation::focus(password_input_id())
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
            Screen::Unlocked { meta } => unlock::unlocked_view(UnlockedViewProps {
                vault_id: &meta.vault_id,
                vault_path: &self.vault_path_display,
                auto_lock: self.watchdog.timeout,
                lock_on_sleep: self.watchdog.lock_on_sleep,
                show_change_password: self.show_change_password,
                current_password: self.current_password.as_str(),
                new_password: self.new_password.as_str(),
                confirm_new_password: self.confirm_new_password.as_str(),
                busy: self.busy,
                spinner_tick: self.spinner_tick,
                status_message: self.status_message.as_deref(),
                error: self.error.as_deref(),
            }),
        }
    }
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
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            if modifiers.command()
                && matches!(&key, Key::Character(c) if c.eq_ignore_ascii_case("l"))
            {
                return Some(Message::LockNow);
            }
            if status != Status::Captured && key == Key::Named(Named::Tab) {
                return Some(if modifiers.shift() {
                    Message::FocusPrevious
                } else {
                    Message::FocusNext
                });
            }
            Some(Message::UserActivity)
        }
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

        // Advance in normal 15s ticks up to 4m45s without locking.
        for secs in (15..=285).step_by(15) {
            assert_eq!(
                wd.check(
                    t0 + Duration::from_secs(secs),
                    w0 + Duration::from_secs(secs),
                ),
                None
            );
        }

        // User activity at 4m50s resets the 5m idle deadline.
        wd.record_activity(t0 + Duration::from_secs(290));
        assert_eq!(
            wd.check(t0 + Duration::from_secs(300), w0 + Duration::from_secs(300)),
            None
        );

        // 5m after last activity (in normal 15s increments -> no sleep jump) triggers IdleTimeout.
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

        // Wall-clock jumps forward by 90s across OS suspend while monotonic tick resumed.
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
        ] {
            let formatted = format!("{msg:?}");
            assert!(!formatted.contains("super-secret-password"));
            assert!(formatted.contains("[REDACTED]"));
        }
    }
}

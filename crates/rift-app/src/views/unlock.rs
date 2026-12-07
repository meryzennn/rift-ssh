use iced::alignment::Horizontal;
use iced::widget::{
    Column, Id, Row, Space, button, column, container, row, rule, text, text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};
use rift_pty::ShellProfile;

use crate::app::{AutoLockTimeout, LockReason, Message};
use crate::theme::UiPalette;
use crate::views::sidebar::{SidebarProps, sidebar_view};

const SPINNER_FRAMES: [&str; 4] = ["|", "/", "-", "\\"];

pub fn password_input_id() -> Id {
    Id::new("vault-password-input")
}

pub fn confirm_input_id() -> Id {
    Id::new("vault-confirm-input")
}

pub fn current_password_input_id() -> Id {
    Id::new("vault-current-password-input")
}

pub fn search_input_id() -> Id {
    Id::new("terminal-search-input")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordStrength {
    Empty,
    Weak,
    Fair,
    Good,
    Strong,
}

impl PasswordStrength {
    pub fn evaluate(password: &str) -> Self {
        let len = password.chars().count();
        if len == 0 {
            return Self::Empty;
        }
        if len < 8 {
            return Self::Weak;
        }

        let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
        let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
        let has_digit = password.chars().any(|c| c.is_ascii_digit());
        let has_symbol = password.chars().any(|c| !c.is_alphanumeric());
        let classes = usize::from(has_lower)
            + usize::from(has_upper)
            + usize::from(has_digit)
            + usize::from(has_symbol);

        if len >= 16 && classes >= 3 {
            Self::Strong
        } else if (len >= 10 && classes >= 2) || len >= 16 {
            Self::Good
        } else {
            Self::Fair
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Empty => "Enter a master password (12+ characters recommended)",
            Self::Weak => "Weak — use at least 8 characters (12+ recommended)",
            Self::Fair => "Fair — mix uppercase, numbers, or symbols",
            Self::Good => "Good — strong passphrase",
            Self::Strong => "Strong — excellent master passphrase",
        }
    }

    pub fn color(self, ui: UiPalette) -> Color {
        match self {
            Self::Empty => ui.text_muted,
            Self::Weak => ui.danger,
            Self::Fair => ui.warning,
            Self::Good => ui.accent,
            Self::Strong => ui.success,
        }
    }
}

pub fn validate_setup_passwords(password: &str, confirm: &str) -> Result<(), &'static str> {
    if password.is_empty() {
        return Err("Master password cannot be empty.");
    }
    if password != confirm {
        return Err("Master passwords do not match.");
    }
    Ok(())
}

pub fn opening_view<'a>(
    ui: UiPalette,
    spinner_tick: usize,
    error: Option<&'a str>,
) -> Element<'a, Message> {
    let spinner = SPINNER_FRAMES[spinner_tick % SPINNER_FRAMES.len()];
    let mut content: Column<'a, Message> = column![
        text("RiftSSH").size(26).color(ui.text_primary),
        text(format!("{spinner} Opening local vault..."))
            .size(14)
            .color(ui.text_muted),
    ]
    .spacing(12)
    .align_x(Horizontal::Center);

    if let Some(err) = error {
        content = content.push(error_banner(ui, err));
    }

    centered_card(ui, content.into())
}

pub struct SetupViewProps<'a> {
    pub ui: UiPalette,
    pub vault_path: &'a str,
    pub password: &'a str,
    pub confirm: &'a str,
    pub show_password: bool,
    pub busy: bool,
    pub spinner_tick: usize,
    pub error: Option<&'a str>,
}

pub fn setup_view<'a>(props: SetupViewProps<'a>) -> Element<'a, Message> {
    let ui = props.ui;
    let strength = PasswordStrength::evaluate(props.password);
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let mut pass_field = text_input("Master password", props.password)
        .id(password_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(move |theme, status| input_style(ui, theme, status));
    let mut confirm_field = text_input("Confirm master password", props.confirm)
        .id(confirm_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(move |theme, status| input_style(ui, theme, status));

    if !props.busy {
        pass_field = pass_field
            .on_input(Message::PasswordChanged)
            .on_submit(Message::FocusConfirm);
        confirm_field = confirm_field
            .on_input(Message::ConfirmChanged)
            .on_submit(Message::SubmitSetup);
    }

    let submit_label = if props.busy {
        format!("{spinner} Deriving key (Argon2id)...")
    } else {
        "Create Master Vault".to_string()
    };

    let mut submit_btn = button(
        text(submit_label)
            .size(14)
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(11)
    .style(move |theme, status| primary_button_style(ui, theme, status));
    if !props.busy {
        submit_btn = submit_btn.on_press(Message::SubmitSetup);
    }

    let toggle_btn = button(
        text(if props.show_password { "Hide" } else { "Show" })
            .size(12)
            .color(ui.text_muted),
    )
    .padding([6, 10])
    .style(move |theme, status| secondary_button_style(ui, theme, status))
    .on_press(Message::ToggleShowPassword);

    let mut card_col: Column<'a, Message> = column![
        row![
            column![
                text("Create Master Vault").size(24).color(ui.text_primary),
                text("Encrypts passwords, SSH keys, notes, and snippet bodies with Argon2id + XChaCha20-Poly1305.")
                    .size(13)
                    .color(ui.text_muted),
            ]
            .spacing(4)
            .width(Length::Fill),
            toggle_btn,
        ]
        .align_y(Alignment::Start)
        .spacing(12),
        Space::new().height(4),
        text("Master Password").size(12).color(ui.text_muted),
        pass_field,
        text(strength.label()).size(12).color(strength.color(ui)),
        Space::new().height(2),
        text("Confirm Master Password").size(12).color(ui.text_muted),
        confirm_field,
    ]
    .spacing(8);

    if let Some(err) = props.error {
        card_col = card_col.push(error_banner(ui, err));
    }

    card_col = card_col.push(Space::new().height(6)).push(submit_btn).push(
        text(format!("Vault file: {}", props.vault_path))
            .size(11)
            .color(ui.text_muted),
    );

    centered_card(ui, card_col.into())
}

pub struct LockViewProps<'a> {
    pub ui: UiPalette,
    pub vault_path: &'a str,
    pub password: &'a str,
    pub show_password: bool,
    pub busy: bool,
    pub spinner_tick: usize,
    pub lock_reason: Option<LockReason>,
    pub error: Option<&'a str>,
}

pub fn lock_view<'a>(props: LockViewProps<'a>) -> Element<'a, Message> {
    let ui = props.ui;
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let mut pass_field = text_input("Enter master password", props.password)
        .id(password_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(move |theme, status| input_style(ui, theme, status));
    if !props.busy {
        pass_field = pass_field
            .on_input(Message::PasswordChanged)
            .on_submit(Message::SubmitUnlock);
    }

    let submit_label = if props.busy {
        format!("{spinner} Unlocking vault (Argon2id)...")
    } else {
        "Unlock Vault".to_string()
    };

    let mut submit_btn = button(
        text(submit_label)
            .size(14)
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(11)
    .style(move |theme, status| primary_button_style(ui, theme, status));
    if !props.busy {
        submit_btn = submit_btn.on_press(Message::SubmitUnlock);
    }

    let toggle_btn = button(
        text(if props.show_password { "Hide" } else { "Show" })
            .size(12)
            .color(ui.text_muted),
    )
    .padding([6, 10])
    .style(move |theme, status| secondary_button_style(ui, theme, status))
    .on_press(Message::ToggleShowPassword);

    let mut card_col: Column<'a, Message> = column![
        row![
            column![
                text("Unlock RiftSSH").size(24).color(ui.text_primary),
                text("Vault secrets are encrypted at rest. Press Enter to unlock.")
                    .size(13)
                    .color(ui.text_muted),
            ]
            .spacing(4)
            .width(Length::Fill),
            toggle_btn,
        ]
        .align_y(Alignment::Start)
        .spacing(12),
    ]
    .spacing(10);

    if let Some(reason) = props.lock_reason {
        let notice = match reason {
            LockReason::Manual => "Vault locked. Master key wiped from memory.",
            LockReason::IdleTimeout => "Vault auto-locked due to inactivity.",
            LockReason::OsSleepResume => "Vault auto-locked after system sleep/resume.",
        };
        card_col = card_col.push(info_banner(ui, notice));
    }

    card_col = card_col
        .push(text("Master Password").size(12).color(ui.text_muted))
        .push(pass_field);

    if let Some(err) = props.error {
        card_col = card_col.push(error_banner(ui, err));
    }

    card_col = card_col.push(Space::new().height(4)).push(submit_btn).push(
        text(format!("Vault file: {}", props.vault_path))
            .size(11)
            .color(ui.text_muted),
    );

    centered_card(ui, card_col.into())
}

pub struct TabSummary {
    pub id: u64,
    pub title: String,
    pub exited: bool,
    pub active: bool,
}

pub struct UnlockedViewProps<'a> {
    pub ui: UiPalette,
    pub vault_id: &'a str,
    pub vault_path: &'a str,
    pub auto_lock: AutoLockTimeout,
    pub lock_on_sleep: bool,
    pub sidebar_open: bool,
    pub show_vault_panel: bool,
    pub show_appearance_panel: bool,
    pub show_change_password: bool,
    pub current_password: &'a str,
    pub new_password: &'a str,
    pub confirm_new_password: &'a str,
    pub busy: bool,
    pub spinner_tick: usize,
    pub status_message: Option<&'a str>,
    pub error: Option<&'a str>,
    pub shells: &'a [ShellProfile],
    pub tabs: Vec<TabSummary>,
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_case_sensitive: bool,
    pub search_regex: bool,
    pub search_match_count: usize,
    pub search_active_match: Option<usize>,
    pub search_error: Option<&'a str>,
    pub active_tab_exited: bool,
    pub terminal_error: Option<&'a str>,
}

pub fn unlocked_view<'a>(
    props: UnlockedViewProps<'a>,
    appearance_element: Option<Element<'a, Message>>,
    terminal_element: Element<'a, Message>,
) -> Element<'a, Message> {
    let ui = props.ui;
    let short_id: String = props.vault_id.chars().take(12).collect();
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let mut tab_strip: Row<'a, Message> = Row::new().spacing(4).align_y(Alignment::Center);

    if !props.sidebar_open {
        tab_strip = tab_strip.push(
            button(text("»").size(13).color(ui.text_primary))
                .padding([5, 9])
                .style(move |theme, status| secondary_button_style(ui, theme, status))
                .on_press(Message::ToggleSidebar),
        );
    }

    for (idx, tab) in props.tabs.iter().enumerate() {
        let is_active = tab.active;
        let tab_id = tab.id;
        let label = if tab.exited {
            format!("{} (exited)", tab.title)
        } else {
            tab.title.clone()
        };

        let select_btn = button(text(label).size(12).color(if is_active {
            ui.text_primary
        } else {
            ui.text_muted
        }))
        .padding([5, 10])
        .style(move |theme, status| tab_button_style(ui, theme, status, is_active))
        .on_press(Message::SwitchTab(idx));

        let close_btn = button(text("×").size(12).color(ui.text_muted))
            .padding([5, 7])
            .style(move |theme, status| tab_close_style(ui, theme, status))
            .on_press(Message::CloseTab(tab_id));

        tab_strip = tab_strip.push(
            container(row![select_btn, close_btn].align_y(Alignment::Center)).style(move |_| {
                container::Style {
                    background: Some(Background::Color(if is_active {
                        ui.bg_window
                    } else {
                        ui.bg_input
                    })),
                    border: Border {
                        color: if is_active {
                            ui.accent
                        } else {
                            ui.border_subtle
                        },
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..container::Style::default()
                }
            }),
        );
    }

    tab_strip = tab_strip.push(
        button(text("+").size(13).color(ui.text_primary))
            .padding([5, 10])
            .style(move |theme, status| secondary_button_style(ui, theme, status))
            .on_press(Message::NewDefaultTab),
    );

    let search_open = props.search_open;
    let appearance_open = props.show_appearance_panel;
    let vault_open = props.show_vault_panel;

    let tab_bar = container(
        row![
            tab_strip,
            Space::new().width(Length::Fill),
            button(text("Find").size(12))
                .padding([5, 10])
                .style(move |theme, status| {
                    if search_open {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::ToggleSearch),
            button(text("Themes").size(12))
                .padding([5, 10])
                .style(move |theme, status| {
                    if appearance_open {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::ToggleAppearancePanel),
            button(text("Vault").size(12))
                .padding([5, 10])
                .style(move |theme, status| {
                    if vault_open {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::ToggleVaultPanel),
            button(text("Lock").size(12).color(ui.text_primary))
                .padding([5, 10])
                .style(move |theme, status| secondary_button_style(ui, theme, status))
                .on_press(Message::LockNow),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([6, 10])
    .style(move |_| container::Style {
        background: Some(Background::Color(ui.bg_card)),
        ..container::Style::default()
    });

    let mut main_col: Column<'a, Message> = column![tab_bar, rule::horizontal(1)];

    if let Some(panel) = appearance_element {
        main_col = main_col.push(panel).push(rule::horizontal(1));
    }

    if props.show_vault_panel {
        let timeout_btn = |label: &'static str, value: AutoLockTimeout| {
            let active = props.auto_lock == value;
            button(text(label).size(12))
                .padding([6, 12])
                .style(move |theme, status| {
                    if active {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::SetAutoLock(value))
        };

        let lock_on_sleep = props.lock_on_sleep;
        let sleep_btn = button(
            text(if lock_on_sleep {
                "Lock on OS sleep: ON"
            } else {
                "Lock on OS sleep: OFF"
            })
            .size(12),
        )
        .padding([6, 12])
        .style(move |theme, status| {
            if lock_on_sleep {
                primary_button_style(ui, theme, status)
            } else {
                secondary_button_style(ui, theme, status)
            }
        })
        .on_press(Message::ToggleLockOnSleep);

        let mut security_col: Column<'a, Message> = column![
            row![
                text(format!("Vault {short_id}...  |  {}", props.vault_path))
                    .size(12)
                    .color(ui.text_muted)
                    .width(Length::Fill),
                text("Lock shortcut: Ctrl+Shift+L")
                    .size(11)
                    .color(ui.text_muted),
            ]
            .align_y(Alignment::Center),
            row![
                text("Idle auto-lock:").size(12).color(ui.text_muted),
                timeout_btn("5 min", AutoLockTimeout::FiveMinutes),
                timeout_btn("15 min", AutoLockTimeout::FifteenMinutes),
                timeout_btn("Never", AutoLockTimeout::Never),
                Space::new().width(8),
                sleep_btn,
                Space::new().width(8),
                button(
                    text(if props.show_change_password {
                        "Hide Change Password"
                    } else {
                        "Change Master Password"
                    })
                    .size(12)
                )
                .padding([6, 12])
                .style(move |theme, status| secondary_button_style(ui, theme, status))
                .on_press(Message::ToggleChangePassword),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);

        if props.show_change_password {
            let strength = PasswordStrength::evaluate(props.new_password);
            let mut cur_input = text_input("Current master password", props.current_password)
                .id(current_password_input_id())
                .secure(true)
                .padding(8)
                .style(move |theme, status| input_style(ui, theme, status));
            let mut new_input = text_input("New master password", props.new_password)
                .secure(true)
                .padding(8)
                .style(move |theme, status| input_style(ui, theme, status));
            let mut conf_input =
                text_input("Confirm new master password", props.confirm_new_password)
                    .secure(true)
                    .padding(8)
                    .style(move |theme, status| input_style(ui, theme, status));

            if !props.busy {
                cur_input = cur_input.on_input(Message::CurrentPasswordChanged);
                new_input = new_input.on_input(Message::NewPasswordChanged);
                conf_input = conf_input
                    .on_input(Message::ConfirmNewPasswordChanged)
                    .on_submit(Message::SubmitChangePassword);
            }

            let save_label = if props.busy {
                format!("{spinner} Re-wrapping DEK (Argon2id)...")
            } else {
                "Update Master Password".to_string()
            };
            let mut save_btn = button(text(save_label).size(12))
                .padding([7, 14])
                .style(move |theme, status| primary_button_style(ui, theme, status));
            if !props.busy {
                save_btn = save_btn.on_press(Message::SubmitChangePassword);
            }

            security_col = security_col.push(
                container(
                    column![
                        cur_input,
                        new_input,
                        text(strength.label()).size(12).color(strength.color(ui)),
                        conf_input,
                        save_btn,
                    ]
                    .spacing(8)
                    .max_width(420),
                )
                .padding(12)
                .style(move |_| container::Style {
                    background: Some(Background::Color(ui.bg_window)),
                    border: Border {
                        color: ui.border_subtle,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..container::Style::default()
                }),
            );
        }

        if let Some(msg) = props.status_message {
            security_col = security_col.push(success_banner(ui, msg));
        }
        if let Some(err) = props.error {
            security_col = security_col.push(error_banner(ui, err));
        }

        main_col = main_col
            .push(
                container(security_col)
                    .width(Length::Fill)
                    .padding([12, 16])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(ui.bg_card)),
                        ..container::Style::default()
                    }),
            )
            .push(rule::horizontal(1));
    }

    if props.search_open {
        let count_text = if let Some(err) = props.search_error {
            text(err).size(12).color(ui.danger)
        } else if props.search_query.is_empty() {
            text("Type to search scrollback")
                .size(12)
                .color(ui.text_muted)
        } else if props.search_match_count == 0 {
            text("No matches").size(12).color(ui.warning)
        } else {
            let current = props.search_active_match.map_or(1, |i| i + 1);
            text(format!("{current} / {}", props.search_match_count))
                .size(12)
                .color(ui.text_muted)
        };

        let case_sensitive = props.search_case_sensitive;
        let use_regex = props.search_regex;

        let search_bar = container(
            row![
                text_input("Search scrollback...", props.search_query)
                    .id(search_input_id())
                    .padding([6, 10])
                    .size(13)
                    .width(Length::Fixed(280.0))
                    .style(move |theme, status| input_style(ui, theme, status))
                    .on_input(Message::SearchQueryChanged)
                    .on_submit(Message::SearchNext),
                count_text,
                button(text("Aa").size(12))
                    .padding([5, 8])
                    .style(move |theme, status| {
                        if case_sensitive {
                            primary_button_style(ui, theme, status)
                        } else {
                            secondary_button_style(ui, theme, status)
                        }
                    })
                    .on_press(Message::ToggleSearchCase),
                button(text(".*").size(12))
                    .padding([5, 8])
                    .style(move |theme, status| {
                        if use_regex {
                            primary_button_style(ui, theme, status)
                        } else {
                            secondary_button_style(ui, theme, status)
                        }
                    })
                    .on_press(Message::ToggleSearchRegex),
                button(text("Prev").size(12))
                    .padding([5, 9])
                    .style(move |theme, status| secondary_button_style(ui, theme, status))
                    .on_press(Message::SearchPrev),
                button(text("Next").size(12))
                    .padding([5, 9])
                    .style(move |theme, status| secondary_button_style(ui, theme, status))
                    .on_press(Message::SearchNext),
                Space::new().width(Length::Fill),
                button(text("Close (Esc)").size(12))
                    .padding([5, 9])
                    .style(move |theme, status| secondary_button_style(ui, theme, status))
                    .on_press(Message::CloseSearch),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([7, 12])
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_card)),
            ..container::Style::default()
        });

        main_col = main_col.push(search_bar).push(rule::horizontal(1));
    }

    if let Some(err) = props.terminal_error {
        main_col = main_col.push(
            container(
                row![
                    text(format!("Terminal error: {err}"))
                        .size(12)
                        .color(ui.danger)
                        .width(Length::Fill),
                    button(text("Retry").size(12))
                        .padding([5, 10])
                        .style(move |theme, status| primary_button_style(ui, theme, status))
                        .on_press(Message::RestartActiveTab),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(move |_| container::Style {
                background: Some(Background::Color(ui.bg_input)),
                ..container::Style::default()
            }),
        );
    } else if props.active_tab_exited {
        main_col = main_col.push(
            container(
                row![
                    text("Local shell session exited.")
                        .size(12)
                        .color(ui.warning)
                        .width(Length::Fill),
                    button(text("Restart Shell").size(12))
                        .padding([5, 10])
                        .style(move |theme, status| primary_button_style(ui, theme, status))
                        .on_press(Message::RestartActiveTab),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(move |_| container::Style {
                background: Some(Background::Color(ui.bg_input)),
                ..container::Style::default()
            }),
        );
    }

    main_col = main_col.push(terminal_element);

    let main_pane = container(main_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_window)),
            ..container::Style::default()
        });

    if props.sidebar_open {
        row![
            sidebar_view(SidebarProps {
                ui,
                shells: props.shells,
                open_tab_count: props.tabs.len(),
                show_vault_panel: props.show_vault_panel,
                show_appearance_panel: props.show_appearance_panel,
            }),
            rule::vertical(1),
            main_pane,
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        main_pane.into()
    }
}

fn centered_card<'a>(ui: UiPalette, content: Element<'a, Message>) -> Element<'a, Message> {
    let card = container(content)
        .max_width(440)
        .width(Length::Fill)
        .padding(24)
        .style(move |_| card_style(ui));

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(24)
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_window)),
            ..container::Style::default()
        })
        .into()
}

fn error_banner<'a>(ui: UiPalette, msg: &'a str) -> Element<'a, Message> {
    banner(ui, msg, ui.danger)
}

fn info_banner<'a>(ui: UiPalette, msg: &'a str) -> Element<'a, Message> {
    banner(ui, msg, ui.warning)
}

fn success_banner<'a>(ui: UiPalette, msg: &'a str) -> Element<'a, Message> {
    banner(ui, msg, ui.success)
}

fn banner<'a>(ui: UiPalette, msg: &'a str, border_color: Color) -> Element<'a, Message> {
    container(text(msg).size(12).color(ui.text_primary))
        .width(Length::Fill)
        .padding([8, 12])
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_input)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn card_style(ui: UiPalette) -> container::Style {
    container::Style {
        background: Some(Background::Color(ui.bg_card)),
        border: Border {
            color: ui.border_subtle,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..container::Style::default()
    }
}

fn input_style(ui: UiPalette, _theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => ui.accent,
        text_input::Status::Hovered => ui.text_muted,
        _ => ui.border_subtle,
    };
    text_input::Style {
        background: Background::Color(ui.bg_input),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: ui.text_muted,
        placeholder: ui.text_muted,
        value: ui.text_primary,
        selection: ui.accent,
    }
}

pub(crate) fn primary_button_style(
    ui: UiPalette,
    _theme: &Theme,
    status: button::Status,
) -> button::Style {
    let bg = match status {
        button::Status::Hovered => ui.accent_hover,
        button::Status::Disabled => ui.border_subtle,
        _ => ui.accent,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ui.accent_text,
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

pub(crate) fn secondary_button_style(
    ui: UiPalette,
    _theme: &Theme,
    status: button::Status,
) -> button::Style {
    let bg = match status {
        button::Status::Hovered => ui.border_subtle,
        _ => ui.bg_input,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ui.text_primary,
        border: Border {
            color: ui.border_subtle,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..button::Style::default()
    }
}

fn tab_button_style(
    ui: UiPalette,
    _theme: &Theme,
    status: button::Status,
    active: bool,
) -> button::Style {
    let bg = match status {
        button::Status::Hovered if !active => ui.border_subtle,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: if active {
            ui.text_primary
        } else {
            ui.text_muted
        },
        border: Border::default(),
        ..button::Style::default()
    }
}

fn tab_close_style(ui: UiPalette, _theme: &Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Hovered => (ui.border_subtle, ui.danger),
        _ => (Color::TRANSPARENT, ui.text_muted),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            radius: 4.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_password_strength_tiers() {
        assert_eq!(PasswordStrength::evaluate(""), PasswordStrength::Empty);
        assert_eq!(PasswordStrength::evaluate("123456"), PasswordStrength::Weak);
        assert_eq!(
            PasswordStrength::evaluate("simplepass"),
            PasswordStrength::Fair
        );
        assert_eq!(
            PasswordStrength::evaluate("GoodPass1234"),
            PasswordStrength::Good
        );
        assert_eq!(
            PasswordStrength::evaluate("Correct-Horse-42!Battery"),
            PasswordStrength::Strong
        );
    }

    #[test]
    fn validates_setup_password_and_confirmation() {
        assert!(validate_setup_passwords("", "").is_err());
        assert!(validate_setup_passwords("secret123", "different").is_err());
        assert_eq!(validate_setup_passwords("secret123", "secret123"), Ok(()));
    }
}

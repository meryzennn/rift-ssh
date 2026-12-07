use iced::alignment::Horizontal;
use iced::widget::{Column, Id, Space, button, column, container, row, rule, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use crate::app::{AutoLockTimeout, LockReason, Message};

pub const BG_WINDOW: Color = Color::from_rgb(0.075, 0.086, 0.114);
const BG_CARD: Color = Color::from_rgb(0.106, 0.122, 0.165);
const BG_INPUT: Color = Color::from_rgb(0.063, 0.075, 0.102);
const BORDER_SUBTLE: Color = Color::from_rgb(0.176, 0.208, 0.278);
const TEXT_PRIMARY: Color = Color::from_rgb(0.902, 0.922, 0.961);
const TEXT_MUTED: Color = Color::from_rgb(0.604, 0.651, 0.741);
const ACCENT: Color = Color::from_rgb(0.357, 0.557, 0.957);
const ACCENT_HOVER: Color = Color::from_rgb(0.431, 0.620, 0.980);
const SUCCESS: Color = Color::from_rgb(0.239, 0.839, 0.549);
const WARNING: Color = Color::from_rgb(0.949, 0.722, 0.294);
const DANGER: Color = Color::from_rgb(0.949, 0.420, 0.478);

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

    pub fn color(self) -> Color {
        match self {
            Self::Empty => TEXT_MUTED,
            Self::Weak => DANGER,
            Self::Fair => WARNING,
            Self::Good => ACCENT,
            Self::Strong => SUCCESS,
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

pub fn opening_view<'a>(spinner_tick: usize, error: Option<&'a str>) -> Element<'a, Message> {
    let spinner = SPINNER_FRAMES[spinner_tick % SPINNER_FRAMES.len()];
    let mut content: Column<'a, Message> = column![
        text("RiftSSH").size(26).color(TEXT_PRIMARY),
        text(format!("{spinner} Opening local vault..."))
            .size(14)
            .color(TEXT_MUTED),
    ]
    .spacing(12)
    .align_x(Horizontal::Center);

    if let Some(err) = error {
        content = content.push(error_banner(err));
    }

    centered_card(content.into())
}

pub struct SetupViewProps<'a> {
    pub vault_path: &'a str,
    pub password: &'a str,
    pub confirm: &'a str,
    pub show_password: bool,
    pub busy: bool,
    pub spinner_tick: usize,
    pub error: Option<&'a str>,
}

pub fn setup_view<'a>(props: SetupViewProps<'a>) -> Element<'a, Message> {
    let strength = PasswordStrength::evaluate(props.password);
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let mut pass_field = text_input("Master password", props.password)
        .id(password_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(input_style);
    let mut confirm_field = text_input("Confirm master password", props.confirm)
        .id(confirm_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(input_style);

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
    .style(primary_button_style);
    if !props.busy {
        submit_btn = submit_btn.on_press(Message::SubmitSetup);
    }

    let toggle_btn = button(
        text(if props.show_password { "Hide" } else { "Show" })
            .size(12)
            .color(TEXT_MUTED),
    )
    .padding([6, 10])
    .style(secondary_button_style)
    .on_press(Message::ToggleShowPassword);

    let mut card_col: Column<'a, Message> = column![
        row![
            column![
                text("Create Master Vault").size(24).color(TEXT_PRIMARY),
                text("Encrypts passwords, SSH keys, notes, and snippet bodies with Argon2id + XChaCha20-Poly1305.")
                    .size(13)
                    .color(TEXT_MUTED),
            ]
            .spacing(4)
            .width(Length::Fill),
            toggle_btn,
        ]
        .align_y(Alignment::Start)
        .spacing(12),
        Space::new().height(4),
        text("Master Password").size(12).color(TEXT_MUTED),
        pass_field,
        text(strength.label()).size(12).color(strength.color()),
        Space::new().height(2),
        text("Confirm Master Password").size(12).color(TEXT_MUTED),
        confirm_field,
    ]
    .spacing(8);

    if let Some(err) = props.error {
        card_col = card_col.push(error_banner(err));
    }

    card_col = card_col.push(Space::new().height(6)).push(submit_btn).push(
        text(format!("Vault file: {}", props.vault_path))
            .size(11)
            .color(TEXT_MUTED),
    );

    centered_card(card_col.into())
}

pub struct LockViewProps<'a> {
    pub vault_path: &'a str,
    pub password: &'a str,
    pub show_password: bool,
    pub busy: bool,
    pub spinner_tick: usize,
    pub lock_reason: Option<LockReason>,
    pub error: Option<&'a str>,
}

pub fn lock_view<'a>(props: LockViewProps<'a>) -> Element<'a, Message> {
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let mut pass_field = text_input("Enter master password", props.password)
        .id(password_input_id())
        .secure(!props.show_password)
        .padding(10)
        .style(input_style);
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
    .style(primary_button_style);
    if !props.busy {
        submit_btn = submit_btn.on_press(Message::SubmitUnlock);
    }

    let toggle_btn = button(
        text(if props.show_password { "Hide" } else { "Show" })
            .size(12)
            .color(TEXT_MUTED),
    )
    .padding([6, 10])
    .style(secondary_button_style)
    .on_press(Message::ToggleShowPassword);

    let mut card_col: Column<'a, Message> = column![
        row![
            column![
                text("Unlock RiftSSH").size(24).color(TEXT_PRIMARY),
                text("Vault secrets are encrypted at rest. Press Enter to unlock.")
                    .size(13)
                    .color(TEXT_MUTED),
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
        card_col = card_col.push(info_banner(notice));
    }

    card_col = card_col
        .push(text("Master Password").size(12).color(TEXT_MUTED))
        .push(pass_field);

    if let Some(err) = props.error {
        card_col = card_col.push(error_banner(err));
    }

    card_col = card_col.push(Space::new().height(4)).push(submit_btn).push(
        text(format!("Vault file: {}", props.vault_path))
            .size(11)
            .color(TEXT_MUTED),
    );

    centered_card(card_col.into())
}

pub struct UnlockedViewProps<'a> {
    pub vault_id: &'a str,
    pub vault_path: &'a str,
    pub auto_lock: AutoLockTimeout,
    pub lock_on_sleep: bool,
    pub show_change_password: bool,
    pub current_password: &'a str,
    pub new_password: &'a str,
    pub confirm_new_password: &'a str,
    pub busy: bool,
    pub spinner_tick: usize,
    pub status_message: Option<&'a str>,
    pub error: Option<&'a str>,
}

pub fn unlocked_view<'a>(props: UnlockedViewProps<'a>) -> Element<'a, Message> {
    let short_id: String = props.vault_id.chars().take(12).collect();
    let spinner = SPINNER_FRAMES[props.spinner_tick % SPINNER_FRAMES.len()];

    let header = row![
        column![
            row![
                text("RiftSSH").size(22).color(TEXT_PRIMARY),
                container(text("UNLOCKED").size(11).color(BG_WINDOW))
                    .padding([3, 8])
                    .style(|_| container::Style {
                        background: Some(Background::Color(SUCCESS)),
                        border: Border {
                            radius: 4.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(format!("Vault {short_id}...  |  {}", props.vault_path))
                .size(12)
                .color(TEXT_MUTED),
        ]
        .spacing(4)
        .width(Length::Fill),
        button(text("Lock Now (Ctrl+L)").size(13).color(TEXT_PRIMARY))
            .padding([8, 14])
            .style(secondary_button_style)
            .on_press(Message::LockNow),
    ]
    .align_y(Alignment::Center)
    .spacing(12);

    let timeout_btn = |label: &'static str, value: AutoLockTimeout| {
        let active = props.auto_lock == value;
        button(text(label).size(13))
            .padding([7, 14])
            .style(move |theme, status| {
                if active {
                    primary_button_style(theme, status)
                } else {
                    secondary_button_style(theme, status)
                }
            })
            .on_press(Message::SetAutoLock(value))
    };

    let sleep_btn = button(
        text(if props.lock_on_sleep {
            "Lock on OS sleep: ON"
        } else {
            "Lock on OS sleep: OFF"
        })
        .size(13),
    )
    .padding([7, 14])
    .style(move |theme, status| {
        if props.lock_on_sleep {
            primary_button_style(theme, status)
        } else {
            secondary_button_style(theme, status)
        }
    })
    .on_press(Message::ToggleLockOnSleep);

    let mut security_col: Column<'a, Message> = column![
        text("Vault Security & Auto-Lock")
            .size(16)
            .color(TEXT_PRIMARY),
        row![
            text("Idle auto-lock:").size(13).color(TEXT_MUTED),
            timeout_btn("5 min", AutoLockTimeout::FiveMinutes),
            timeout_btn("15 min", AutoLockTimeout::FifteenMinutes),
            timeout_btn("Never", AutoLockTimeout::Never),
            Space::new().width(12),
            sleep_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            button(
                text(if props.show_change_password {
                    "Hide Change Password"
                } else {
                    "Change Master Password"
                })
                .size(13)
            )
            .padding([7, 14])
            .style(secondary_button_style)
            .on_press(Message::ToggleChangePassword),
        ],
    ]
    .spacing(12);

    if props.show_change_password {
        let strength = PasswordStrength::evaluate(props.new_password);
        let mut cur_input = text_input("Current master password", props.current_password)
            .id(current_password_input_id())
            .secure(true)
            .padding(9)
            .style(input_style);
        let mut new_input = text_input("New master password", props.new_password)
            .secure(true)
            .padding(9)
            .style(input_style);
        let mut conf_input = text_input("Confirm new master password", props.confirm_new_password)
            .secure(true)
            .padding(9)
            .style(input_style);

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
        let mut save_btn = button(text(save_label).size(13))
            .padding([8, 16])
            .style(primary_button_style);
        if !props.busy {
            save_btn = save_btn.on_press(Message::SubmitChangePassword);
        }

        security_col = security_col.push(
            container(
                column![
                    cur_input,
                    new_input,
                    text(strength.label()).size(12).color(strength.color()),
                    conf_input,
                    save_btn,
                ]
                .spacing(8)
                .max_width(420),
            )
            .padding(14)
            .style(|_| container::Style {
                background: Some(Background::Color(BG_WINDOW)),
                border: Border {
                    color: BORDER_SUBTLE,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..container::Style::default()
            }),
        );
    }

    if let Some(msg) = props.status_message {
        security_col = security_col.push(success_banner(msg));
    }
    if let Some(err) = props.error {
        security_col = security_col.push(error_banner(err));
    }

    let security_card = container(security_col)
        .width(Length::Fill)
        .padding(18)
        .style(card_style);

    let next_card = container(
        column![
            text("Workspace Ready").size(16).color(TEXT_PRIMARY),
            text("Vault is unlocked in memory. Local PTY terminal (#14/#15), tab bar & sidebar (#16), and themes (#17) will attach directly here in the remaining Phase 1 tasks.")
                .size(13)
                .color(TEXT_MUTED),
        ]
        .spacing(6),
    )
    .width(Length::Fill)
    .padding(18)
    .style(card_style);

    let body = column![header, rule::horizontal(1), security_card, next_card]
        .spacing(16)
        .max_width(860);

    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(28)
        .align_x(Horizontal::Center)
        .style(|_| container::Style {
            background: Some(Background::Color(BG_WINDOW)),
            ..container::Style::default()
        })
        .into()
}

fn centered_card<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    let card = container(content)
        .max_width(440)
        .width(Length::Fill)
        .padding(24)
        .style(card_style);

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(24)
        .style(|_| container::Style {
            background: Some(Background::Color(BG_WINDOW)),
            ..container::Style::default()
        })
        .into()
}

fn error_banner<'a>(msg: &'a str) -> Element<'a, Message> {
    banner(msg, DANGER)
}

fn info_banner<'a>(msg: &'a str) -> Element<'a, Message> {
    banner(msg, WARNING)
}

fn success_banner<'a>(msg: &'a str) -> Element<'a, Message> {
    banner(msg, SUCCESS)
}

fn banner<'a>(msg: &'a str, border_color: Color) -> Element<'a, Message> {
    container(text(msg).size(12).color(TEXT_PRIMARY))
        .width(Length::Fill)
        .padding([8, 12])
        .style(move |_| container::Style {
            background: Some(Background::Color(BG_INPUT)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..container::Style::default()
    }
}

fn input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => ACCENT,
        text_input::Status::Hovered => Color::from_rgb(0.275, 0.325, 0.431),
        _ => BORDER_SUBTLE,
    };
    text_input::Style {
        background: Background::Color(BG_INPUT),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: TEXT_MUTED,
        placeholder: TEXT_MUTED,
        value: TEXT_PRIMARY,
        selection: ACCENT,
    }
}

fn primary_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => ACCENT_HOVER,
        button::Status::Disabled => BORDER_SUBTLE,
        _ => ACCENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::WHITE,
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

fn secondary_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.157, 0.184, 0.247),
        _ => BG_INPUT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 6.0.into(),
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

use iced::widget::{Column, Space, button, column, container, row, rule, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};
use rift_pty::ShellProfile;

use crate::app::Message;
use crate::theme::UiPalette;
use crate::views::unlock::{primary_button_style, secondary_button_style};

pub struct SidebarProps<'a> {
    pub ui: UiPalette,
    pub shells: &'a [ShellProfile],
    pub open_tab_count: usize,
    pub show_vault_panel: bool,
    pub show_appearance_panel: bool,
}

pub fn sidebar_view<'a>(props: SidebarProps<'a>) -> Element<'a, Message> {
    let ui = props.ui;

    let header = row![
        text("RiftSSH").size(16).color(ui.text_primary),
        container(text("UNLOCKED").size(9.5).color(ui.bg_window))
            .padding([2, 6])
            .style(move |_| container::Style {
                background: Some(Background::Color(ui.success)),
                border: Border {
                    radius: 4.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
        Space::new().width(Length::Fill),
        button(text("«").size(13).color(ui.text_muted))
            .padding([3, 7])
            .style(move |theme, status| secondary_button_style(ui, theme, status))
            .on_press(Message::ToggleSidebar),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut shell_list: Column<'a, Message> = Column::new().spacing(4);
    for shell in props.shells {
        let id = shell.id.clone();
        let mut label_row = row![text(&shell.label).size(12.5).color(ui.text_primary)]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill);

        if shell.is_default {
            label_row = label_row
                .push(Space::new().width(Length::Fill))
                .push(text("default").size(10).color(ui.accent));
        }

        shell_list = shell_list.push(
            button(label_row)
                .width(Length::Fill)
                .padding([7, 10])
                .style(move |theme, status| sidebar_item_style(ui, theme, status))
                .on_press(Message::OpenShellTab(id)),
        );
    }

    if props.shells.is_empty() {
        shell_list = shell_list.push(text("Detecting OS shells...").size(12).color(ui.text_muted));
    }

    let shortcuts = column![
        text("SHORTCUTS").size(10).color(ui.text_muted),
        text("Ctrl+Shift+T  New tab").size(11).color(ui.text_muted),
        text("Ctrl+Shift+W  Close tab")
            .size(11)
            .color(ui.text_muted),
        text("Ctrl+Tab      Switch tab")
            .size(11)
            .color(ui.text_muted),
        text("Ctrl+Shift+B  Sidebar").size(11).color(ui.text_muted),
        text("Ctrl+F        Search").size(11).color(ui.text_muted),
    ]
    .spacing(3);

    let appearance_active = props.show_appearance_panel;
    let vault_active = props.show_vault_panel;

    let footer = column![
        rule::horizontal(1),
        button(
            text(if appearance_active {
                "Hide Appearance"
            } else {
                "Themes & Appearance"
            })
            .size(11.5)
        )
        .width(Length::Fill)
        .padding([6, 8])
        .style(move |theme, status| {
            if appearance_active {
                primary_button_style(ui, theme, status)
            } else {
                secondary_button_style(ui, theme, status)
            }
        })
        .on_press(Message::ToggleAppearancePanel),
        row![
            button(text(if vault_active { "Hide Vault" } else { "Vault" }).size(11.5))
                .width(Length::Fill)
                .padding([6, 8])
                .style(move |theme, status| {
                    if vault_active {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::ToggleVaultPanel),
            button(text("Lock").size(11.5))
                .padding([6, 10])
                .style(move |theme, status| secondary_button_style(ui, theme, status))
                .on_press(Message::LockNow),
        ]
        .spacing(6),
        shortcuts,
    ]
    .spacing(7);

    let content = column![
        header,
        rule::horizontal(1),
        row![
            text("LOCAL SHELLS").size(10.5).color(ui.text_muted),
            Space::new().width(Length::Fill),
            text(format!("{} open", props.open_tab_count))
                .size(10.5)
                .color(ui.text_muted),
        ]
        .align_y(Alignment::Center),
        scrollable(shell_list).height(Length::Fill),
        footer,
    ]
    .spacing(10)
    .height(Length::Fill);

    container(content)
        .width(Length::Fixed(218.0))
        .height(Length::Fill)
        .padding([10, 10])
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_card)),
            border: Border {
                color: ui.border_subtle,
                width: 0.0,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn sidebar_item_style(ui: UiPalette, _theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => ui.border_subtle,
        button::Status::Pressed => ui.bg_input,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ui.text_primary,
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

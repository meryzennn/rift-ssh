use iced::widget::{Column, Space, button, column, container, row, rule, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};
use rift_pty::ShellProfile;

use crate::app::Message;
use crate::views::unlock::{
    ACCENT, BG_CARD, BG_INPUT, BG_WINDOW, BORDER_SUBTLE, SUCCESS, TEXT_MUTED, TEXT_PRIMARY,
    secondary_button_style,
};

pub struct SidebarProps<'a> {
    pub shells: &'a [ShellProfile],
    pub open_tab_count: usize,
    pub show_vault_panel: bool,
}

pub fn sidebar_view<'a>(props: SidebarProps<'a>) -> Element<'a, Message> {
    let header = row![
        text("RiftSSH").size(16).color(TEXT_PRIMARY),
        container(text("UNLOCKED").size(9.5).color(BG_WINDOW))
            .padding([2, 6])
            .style(|_| container::Style {
                background: Some(Background::Color(SUCCESS)),
                border: Border {
                    radius: 4.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
        Space::new().width(Length::Fill),
        button(text("«").size(13).color(TEXT_MUTED))
            .padding([3, 7])
            .style(secondary_button_style)
            .on_press(Message::ToggleSidebar),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut shell_list: Column<'a, Message> = Column::new().spacing(4);
    for shell in props.shells {
        let id = shell.id.clone();
        let mut label_row = row![text(&shell.label).size(12.5).color(TEXT_PRIMARY)]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill);

        if shell.is_default {
            label_row = label_row
                .push(Space::new().width(Length::Fill))
                .push(text("default").size(10).color(ACCENT));
        }

        shell_list = shell_list.push(
            button(label_row)
                .width(Length::Fill)
                .padding([7, 10])
                .style(sidebar_item_style)
                .on_press(Message::OpenShellTab(id)),
        );
    }

    if props.shells.is_empty() {
        shell_list = shell_list.push(text("Detecting OS shells...").size(12).color(TEXT_MUTED));
    }

    let shortcuts = column![
        text("SHORTCUTS").size(10).color(TEXT_MUTED),
        text("Ctrl+Shift+T  New tab").size(11).color(TEXT_MUTED),
        text("Ctrl+Shift+W  Close tab").size(11).color(TEXT_MUTED),
        text("Ctrl+Tab      Switch tab").size(11).color(TEXT_MUTED),
        text("Ctrl+Shift+B  Sidebar").size(11).color(TEXT_MUTED),
        text("Ctrl+F        Search").size(11).color(TEXT_MUTED),
    ]
    .spacing(3);

    let footer = column![
        rule::horizontal(1),
        row![
            button(
                text(if props.show_vault_panel {
                    "Hide Vault"
                } else {
                    "Vault Settings"
                })
                .size(11.5)
            )
            .width(Length::Fill)
            .padding([6, 8])
            .style(secondary_button_style)
            .on_press(Message::ToggleVaultPanel),
            button(text("Lock").size(11.5))
                .padding([6, 10])
                .style(secondary_button_style)
                .on_press(Message::LockNow),
        ]
        .spacing(6),
        shortcuts,
    ]
    .spacing(8);

    let content = column![
        header,
        rule::horizontal(1),
        row![
            text("LOCAL SHELLS").size(10.5).color(TEXT_MUTED),
            Space::new().width(Length::Fill),
            text(format!("{} open", props.open_tab_count))
                .size(10.5)
                .color(TEXT_MUTED),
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
        .style(|_| container::Style {
            background: Some(Background::Color(BG_CARD)),
            border: Border {
                color: BORDER_SUBTLE,
                width: 0.0,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn sidebar_item_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.157, 0.184, 0.247),
        button::Status::Pressed => BG_INPUT,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

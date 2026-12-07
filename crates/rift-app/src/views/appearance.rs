use iced::widget::{Column, Row, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length};
use rift_term::Rgb;

use crate::app::Message;
use crate::config::{AppearanceConfig, CursorStylePref, FONT_PRESETS, ThemeMode};
use crate::theme::{ThemePreview, ThemeSummary, UiPalette, safety};
use crate::views::unlock::{primary_button_style, secondary_button_style};

const LINE_HEIGHT_PRESETS: [f32; 5] = [1.10, 1.20, 1.28, 1.40, 1.50];

pub struct GalleryEntry<'a> {
    pub summary: &'a ThemeSummary,
    pub preview: Option<ThemePreview>,
}

pub struct AppearancePanelProps<'a> {
    pub ui: UiPalette,
    pub config: &'a AppearanceConfig,
    pub active_theme_name: &'a str,
    pub active_theme_variant: &'static str,
    pub gallery: Vec<GalleryEntry<'a>>,
    pub themes_dir_display: &'a str,
}

pub fn appearance_panel<'a>(props: AppearancePanelProps<'a>) -> Element<'a, Message> {
    let ui = props.ui;

    let mode_btn = |label: &'static str, mode: ThemeMode| {
        let active = props.config.theme_mode == mode;
        button(text(label).size(12))
            .padding([5, 11])
            .style(move |theme, status| {
                if active {
                    primary_button_style(ui, theme, status)
                } else {
                    secondary_button_style(ui, theme, status)
                }
            })
            .on_press(Message::SetThemeMode(mode))
    };

    let header = row![
        text(format!(
            "Appearance ({} · {})",
            props.active_theme_name, props.active_theme_variant
        ))
        .size(14)
        .color(ui.text_primary),
        Space::new().width(10),
        text("Mode:").size(12).color(ui.text_muted),
        mode_btn("Dark", ThemeMode::Dark),
        mode_btn("Light", ThemeMode::Light),
        mode_btn("System", ThemeMode::System),
        Space::new().width(Length::Fill),
        button(text("Reload Custom Themes").size(11.5))
            .padding([5, 10])
            .style(move |theme, status| secondary_button_style(ui, theme, status))
            .on_press(Message::ReloadCustomThemes),
        button(text("Done").size(11.5))
            .padding([5, 10])
            .style(move |theme, status| primary_button_style(ui, theme, status))
            .on_press(Message::ToggleAppearancePanel),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    // Theme gallery grid (4 columns per row with live swatch previews).
    let mut gallery_col: Column<'a, Message> = Column::new().spacing(6);
    for chunk in props.gallery.chunks(4) {
        let mut grid_row: Row<'a, Message> = Row::new().spacing(6);
        for entry in chunk {
            let is_active = entry
                .summary
                .name
                .eq_ignore_ascii_case(props.active_theme_name);
            let name = entry.summary.name.clone();
            let variant_tag = entry.summary.variant.label();

            let swatch_bar: Element<'a, Message> = if let Some(p) = entry.preview {
                row![
                    swatch(p.bg),
                    swatch(p.fg),
                    swatch(p.accent),
                    swatch(p.red),
                    swatch(p.green),
                    swatch(p.yellow),
                ]
                .spacing(3)
                .into()
            } else {
                Space::new().height(10).into()
            };

            let card_bg = entry.preview.map_or(ui.bg_input, |p| p.bg);
            let card_fg = entry.preview.map_or(ui.text_primary, |p| p.fg);
            let card_border = if is_active {
                ui.accent
            } else {
                ui.border_subtle
            };

            let card = button(
                column![
                    row![
                        text(&entry.summary.name)
                            .size(11.5)
                            .color(card_fg)
                            .width(Length::Fill),
                        text(variant_tag).size(9.5).color(card_fg),
                    ]
                    .align_y(Alignment::Center),
                    swatch_bar,
                ]
                .spacing(5),
            )
            .width(Length::FillPortion(1))
            .padding([7, 9])
            .style(move |_theme, status| {
                let border_w = if is_active || matches!(status, button::Status::Hovered) {
                    1.5
                } else {
                    1.0
                };
                button::Style {
                    background: Some(Background::Color(card_bg)),
                    text_color: card_fg,
                    border: Border {
                        color: card_border,
                        width: border_w,
                        radius: 6.0.into(),
                    },
                    ..button::Style::default()
                }
            })
            .on_press(Message::SelectTheme(name));

            grid_row = grid_row.push(card);
        }
        // Pad incomplete final row so cards keep uniform width.
        for _ in chunk.len()..4 {
            grid_row = grid_row.push(Space::new().width(Length::FillPortion(1)));
        }
        gallery_col = gallery_col.push(grid_row);
    }

    // Font family presets.
    let mut font_row: Row<'a, Message> = Row::new().spacing(5).align_y(Alignment::Center);
    font_row = font_row.push(text("Font:").size(12).color(ui.text_muted));
    for (label, family) in FONT_PRESETS {
        let active = props.config.font_family.eq_ignore_ascii_case(family);
        let fam_owned = (*family).to_owned();
        font_row = font_row.push(
            button(text(*label).size(11))
                .padding([4, 8])
                .style(move |theme, status| {
                    if active {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::SetFontFamily(fam_owned)),
        );
    }

    // Size, line height, cursor style, cursor blink.
    let mut lh_row: Row<'a, Message> = Row::new().spacing(4).align_y(Alignment::Center);
    lh_row = lh_row.push(text("Line height:").size(12).color(ui.text_muted));
    for lh in LINE_HEIGHT_PRESETS {
        let active = (props.config.line_height - lh).abs() < 0.02;
        lh_row = lh_row.push(
            button(text(format!("{lh:.2}")).size(11))
                .padding([4, 7])
                .style(move |theme, status| {
                    if active {
                        primary_button_style(ui, theme, status)
                    } else {
                        secondary_button_style(ui, theme, status)
                    }
                })
                .on_press(Message::SetLineHeight(lh)),
        );
    }

    let cursor_btn = |label: &'static str, style_pref: CursorStylePref| {
        let active = props.config.cursor_style == style_pref;
        button(text(label).size(11))
            .padding([4, 8])
            .style(move |theme, status| {
                if active {
                    primary_button_style(ui, theme, status)
                } else {
                    secondary_button_style(ui, theme, status)
                }
            })
            .on_press(Message::SetCursorStyle(style_pref))
    };

    let controls_row = row![
        text("Size:").size(12).color(ui.text_muted),
        button(text("-").size(12))
            .padding([4, 9])
            .style(move |theme, status| secondary_button_style(ui, theme, status))
            .on_press(Message::StepFontSize(-1.0)),
        text(format!("{:.0} px", props.config.font_size))
            .size(12)
            .color(ui.text_primary),
        button(text("+").size(12))
            .padding([4, 9])
            .style(move |theme, status| secondary_button_style(ui, theme, status))
            .on_press(Message::StepFontSize(1.0)),
        Space::new().width(10),
        lh_row,
        Space::new().width(10),
        text("Cursor:").size(12).color(ui.text_muted),
        cursor_btn("Block", CursorStylePref::Block),
        cursor_btn("Beam", CursorStylePref::Beam),
        cursor_btn("Underline", CursorStylePref::Underline),
        button(
            text(if props.config.cursor_blink {
                "Blink: ON"
            } else {
                "Blink: OFF"
            })
            .size(11)
        )
        .padding([4, 8])
        .style(move |theme, status| {
            if props.config.cursor_blink {
                primary_button_style(ui, theme, status)
            } else {
                secondary_button_style(ui, theme, status)
            }
        })
        .on_press(Message::ToggleCursorBlink),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut safety_strip: Row<'a, Message> = Row::new().spacing(6).align_y(Alignment::Center).push(
        text("Fixed safety badges (WCAG AA):")
            .size(11)
            .color(ui.text_muted),
    );
    for style in safety::ALL_SAFETY_STYLES {
        safety_strip = safety_strip.push(safety_pill(style));
    }
    let safety_strip = safety_strip.push(Space::new().width(Length::Fill)).push(
        text(format!("Custom TOML dir: {}", props.themes_dir_display))
            .size(10.5)
            .color(ui.text_muted),
    );

    let panel = column![
        header,
        scrollable(gallery_col).height(Length::Fixed(158.0)),
        scrollable(font_row).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::hidden(),
        )),
        controls_row,
        safety_strip,
    ]
    .spacing(8);

    container(panel)
        .width(Length::Fill)
        .padding([10, 14])
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.bg_card)),
            ..container::Style::default()
        })
        .into()
}

fn swatch<'a>(color: Color) -> Element<'a, Message> {
    container(Space::new().width(14).height(8))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: 2.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn safety_pill<'a>(style: safety::SafetyStyle) -> Element<'a, Message> {
    let bg = rgb_to_color(style.bg);
    let fg = rgb_to_color(style.fg);
    container(text(style.label).size(10).color(fg))
        .padding([2, 7])
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                radius: 4.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn rgb_to_color(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.r, rgb.g, rgb.b)
}

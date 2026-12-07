use iced::advanced::graphics::text::Paragraph as GraphicsParagraph;
use iced::advanced::mouse::Click;
use iced::advanced::text::{self, Paragraph as _};
use iced::alignment::Vertical;
use iced::font::{Style as FontStyle, Weight as FontWeight};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::mouse::{self, Cursor, ScrollDelta};
use iced::widget::canvas::{self, Cache, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Element, Event, Font, Length, Point, Rectangle, Renderer, Size, Theme, window};
use rift_term::{
    KeyModifiers, Point as GridPoint, Rgb, SearchMatch, SelectionType, Side, TermMode,
    TerminalEngine, TerminalKey, TerminalPalette, ansi, cell,
};

use crate::config::CursorStylePref;

const CANVAS_PADDING: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    pub font: Font,
    pub font_size: f32,
    pub line_height: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub padding: f32,
}

impl CellMetrics {
    pub fn measure(font: Font, font_size: f32, line_height: f32) -> Self {
        let paragraph = GraphicsParagraph::with_text(iced::advanced::Text {
            content: "MMMMMMMMMM",
            bounds: Size::INFINITE,
            size: iced::Pixels(font_size),
            line_height: text::LineHeight::Relative(line_height),
            font,
            align_x: text::Alignment::Left,
            align_y: Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        });
        let bounds = paragraph.min_bounds();
        let measured_w = bounds.width / 10.0;
        let cell_width = if measured_w.is_finite() && measured_w >= 4.0 {
            measured_w
        } else {
            (font_size * 0.6).max(6.0)
        };
        let cell_height = if bounds.height.is_finite() && bounds.height >= font_size {
            bounds.height.ceil()
        } else {
            (font_size * line_height).ceil()
        };

        Self {
            font,
            font_size,
            line_height,
            cell_width,
            cell_height,
            padding: CANVAS_PADDING,
        }
    }

    pub fn grid_dimensions(&self, size: Size) -> (usize, usize) {
        let usable_w = (size.width - self.padding * 2.0).max(self.cell_width);
        let usable_h = (size.height - self.padding * 2.0).max(self.cell_height);
        let cols = (usable_w / self.cell_width).floor().max(2.0) as usize;
        let rows = (usable_h / self.cell_height).floor().max(1.0) as usize;
        (cols, rows)
    }

    pub fn pixel_to_cell(&self, pos: Point) -> (usize, usize, Side) {
        let rel_x = (pos.x - self.padding).max(0.0);
        let rel_y = (pos.y - self.padding).max(0.0);
        let col_f = rel_x / self.cell_width;
        let col = col_f.floor() as usize;
        let row = (rel_y / self.cell_height).floor() as usize;
        let side = if col_f.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (col, row, side)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalAction {
    Resize {
        cols: usize,
        rows: usize,
    },
    SelectionStart {
        col: usize,
        row: usize,
        side: Side,
        ty: SelectionType,
    },
    SelectionUpdate {
        col: usize,
        row: usize,
        side: Side,
    },
    SelectionFinish {
        dragged: bool,
    },
    ScrollLines(i32),
    RightClickCopyOrPaste,
}

#[derive(Default)]
pub struct TerminalCanvasState {
    last_grid: Option<(usize, usize)>,
    selecting: bool,
    dragged: bool,
    last_click: Option<Click>,
}

pub struct TerminalView<'a> {
    pub engine: &'a TerminalEngine,
    pub grid_cache: &'a Cache,
    pub cursor_cache: &'a Cache,
    pub palette: &'a TerminalPalette,
    pub metrics: CellMetrics,
    pub focused: bool,
    pub cursor_visible: bool,
    pub cursor_style: CursorStylePref,
    pub search_matches: &'a [SearchMatch],
    pub active_match: Option<usize>,
}

struct TerminalProgram<'a, Message, F> {
    view: TerminalView<'a>,
    on_action: F,
    _marker: std::marker::PhantomData<Message>,
}

impl<'a, Message, F> TerminalProgram<'a, Message, F>
where
    F: Fn(TerminalAction) -> Message,
{
    fn new(view: TerminalView<'a>, on_action: F) -> Self {
        Self {
            view,
            on_action,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<'a, Message, F> canvas::Program<Message> for TerminalProgram<'a, Message, F>
where
    F: Fn(TerminalAction) -> Message,
{
    type State = TerminalCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<canvas::Action<Message>> {
        if matches!(
            event,
            Event::Window(window::Event::Resized(_) | window::Event::RedrawRequested(_))
        ) {
            let grid = self.view.metrics.grid_dimensions(bounds.size());
            if state.last_grid != Some(grid) {
                state.last_grid = Some(grid);
                return Some(canvas::Action::publish((self.on_action)(
                    TerminalAction::Resize {
                        cols: grid.0,
                        rows: grid.1,
                    },
                )));
            }
        }

        let Event::Mouse(mouse_event) = event else {
            return None;
        };

        match mouse_event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor.position_in(bounds)?;
                let click = Click::new(pos, mouse::Button::Left, state.last_click);
                let ty = match click.kind() {
                    iced::advanced::mouse::click::Kind::Single => SelectionType::Simple,
                    iced::advanced::mouse::click::Kind::Double => SelectionType::Semantic,
                    iced::advanced::mouse::click::Kind::Triple => SelectionType::Lines,
                };
                state.last_click = Some(click);
                state.selecting = true;
                state.dragged = ty != SelectionType::Simple;
                let (col, row, side) = self.view.metrics.pixel_to_cell(pos);
                Some(
                    canvas::Action::publish((self.on_action)(TerminalAction::SelectionStart {
                        col,
                        row,
                        side,
                        ty,
                    }))
                    .and_capture(),
                )
            }
            mouse::Event::CursorMoved { .. } => {
                if !state.selecting {
                    // Zero hover overhead when not dragging a selection.
                    return None;
                }
                let pos = cursor.position_in(bounds)?;
                state.dragged = true;
                let (col, row, side) = self.view.metrics.pixel_to_cell(pos);
                Some(
                    canvas::Action::publish((self.on_action)(TerminalAction::SelectionUpdate {
                        col,
                        row,
                        side,
                    }))
                    .and_capture(),
                )
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                if !state.selecting {
                    return None;
                }
                state.selecting = false;
                let dragged = state.dragged;
                state.dragged = false;
                Some(canvas::Action::publish((self.on_action)(
                    TerminalAction::SelectionFinish { dragged },
                )))
            }
            mouse::Event::ButtonPressed(mouse::Button::Right) => {
                cursor.position_in(bounds)?;
                Some(
                    canvas::Action::publish((self.on_action)(
                        TerminalAction::RightClickCopyOrPaste,
                    ))
                    .and_capture(),
                )
            }
            mouse::Event::WheelScrolled { delta } => {
                cursor.position_in(bounds)?;
                let lines = match delta {
                    ScrollDelta::Lines { y, .. } => {
                        if *y > 0.0 {
                            3
                        } else if *y < 0.0 {
                            -3
                        } else {
                            0
                        }
                    }
                    ScrollDelta::Pixels { y, .. } => {
                        let step = (*y / self.view.metrics.cell_height).round() as i32;
                        if step == 0 && y.abs() > 0.5 {
                            if *y > 0.0 { 1 } else { -1 }
                        } else {
                            step
                        }
                    }
                };
                if lines == 0 {
                    None
                } else {
                    Some(
                        canvas::Action::publish((self.on_action)(TerminalAction::ScrollLines(
                            lines,
                        )))
                        .and_capture(),
                    )
                }
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let grid_geom = self.view.grid_cache.draw(renderer, bounds.size(), |frame| {
            draw_terminal_grid(frame, bounds.size(), &self.view);
        });
        let cursor_geom = self
            .view
            .cursor_cache
            .draw(renderer, bounds.size(), |frame| {
                draw_terminal_cursor(frame, &self.view);
            });
        vec![grid_geom, cursor_geom]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a> TerminalView<'a> {
    pub fn show<Message: 'a>(
        self,
        on_action: impl Fn(TerminalAction) -> Message + 'a,
    ) -> Element<'a, Message> {
        Canvas::new(TerminalProgram::new(self, on_action))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn draw_terminal_grid(frame: &mut Frame, size: Size, view: &TerminalView<'_>) {
    let bg_default = rgb_to_color(view.palette.background);
    frame.fill_rectangle(Point::ORIGIN, size, bg_default);

    let metrics = view.metrics;
    let palette = view.palette;
    let pad = metrics.padding;

    view.engine.with_term(|term| {
        let content = term.renderable_content();
        let display_offset = content.display_offset as i32;
        let selection = content.selection;

        // Reusable text run buffer to batch contiguous same-style runs per line.
        let mut run_text = String::with_capacity(160);
        let mut run_line = i32::MIN;
        let mut run_start_col: usize = 0;
        let mut run_col_len: usize = 0;
        let mut run_fg = Color::WHITE;
        let mut run_bold = false;
        let mut run_italic = false;

        // Batched contiguous background spans per line.
        let mut bg_line = i32::MIN;
        let mut bg_start_col: usize = 0;
        let mut bg_col_len: usize = 0;
        let mut bg_color = bg_default;

        let flush_bg =
            |frame: &mut Frame, line: i32, start_col: usize, col_len: &mut usize, color: Color| {
                if *col_len == 0 {
                    return;
                }
                let x = pad + start_col as f32 * metrics.cell_width;
                let y = pad + (line + display_offset) as f32 * metrics.cell_height;
                frame.fill_rectangle(
                    Point::new(x, y),
                    Size::new(*col_len as f32 * metrics.cell_width, metrics.cell_height),
                    color,
                );
                *col_len = 0;
            };

        let flush_text = |frame: &mut Frame,
                          text_buf: &mut String,
                          line: i32,
                          start_col: usize,
                          col_len: &mut usize,
                          fg: Color,
                          bold: bool,
                          italic: bool| {
            if text_buf.is_empty() {
                *col_len = 0;
                return;
            }
            let x = pad + start_col as f32 * metrics.cell_width;
            let y = pad + (line + display_offset) as f32 * metrics.cell_height;
            let font = Font {
                weight: if bold {
                    FontWeight::Bold
                } else {
                    FontWeight::Normal
                },
                style: if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                ..metrics.font
            };
            frame.fill_text(Text {
                content: std::mem::take(text_buf),
                position: Point::new(x, y),
                color: fg,
                size: iced::Pixels(metrics.font_size),
                line_height: text::LineHeight::Relative(metrics.line_height),
                font,
                shaping: text::Shaping::Advanced,
                ..Text::default()
            });
            *col_len = 0;
        };

        for indexed in content.display_iter {
            let point = indexed.point;
            let line = point.line.0;
            let col = point.column.0;
            let flags = indexed.cell.flags;

            let mut fg_rgb = palette.resolve(indexed.cell.fg, true);
            let mut bg_rgb = palette.resolve(indexed.cell.bg, false);
            if flags.contains(cell::Flags::INVERSE) {
                std::mem::swap(&mut fg_rgb, &mut bg_rgb);
            }
            if flags.contains(cell::Flags::DIM) {
                fg_rgb = fg_rgb.dim();
            }

            // Override background for selection and search matches.
            let is_selected = selection.is_some_and(|range| range.contains(point));
            let cell_bg = if is_selected {
                rgb_to_color(palette.selection_bg)
            } else if let Some(match_rgb) =
                match_highlight_color(point, view.search_matches, view.active_match, palette)
            {
                rgb_to_color(match_rgb)
            } else {
                rgb_to_color(bg_rgb)
            };

            if cell_bg != bg_default {
                if bg_col_len > 0
                    && line == bg_line
                    && cell_bg == bg_color
                    && col == bg_start_col + bg_col_len
                {
                    bg_col_len += 1;
                } else {
                    flush_bg(frame, bg_line, bg_start_col, &mut bg_col_len, bg_color);
                    bg_line = line;
                    bg_start_col = col;
                    bg_col_len = 1;
                    bg_color = cell_bg;
                }
            } else if bg_col_len > 0 {
                flush_bg(frame, bg_line, bg_start_col, &mut bg_col_len, bg_color);
            }

            if flags.contains(cell::Flags::WIDE_CHAR_SPACER)
                || flags.contains(cell::Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }

            let fg = rgb_to_color(fg_rgb);
            let bold = flags.contains(cell::Flags::BOLD);
            let italic = flags.contains(cell::Flags::ITALIC);
            let is_wide = flags.contains(cell::Flags::WIDE_CHAR);
            let cell_span = if is_wide { 2 } else { 1 };

            if flags.contains(cell::Flags::UNDERLINE) {
                let x = pad + col as f32 * metrics.cell_width;
                let y = pad + (line + display_offset + 1) as f32 * metrics.cell_height - 2.0;
                frame.fill_rectangle(
                    Point::new(x, y),
                    Size::new(cell_span as f32 * metrics.cell_width, 1.0),
                    fg,
                );
            }
            if flags.contains(cell::Flags::STRIKEOUT) {
                let x = pad + col as f32 * metrics.cell_width;
                let y = pad
                    + (line + display_offset) as f32 * metrics.cell_height
                    + metrics.cell_height * 0.5;
                frame.fill_rectangle(
                    Point::new(x, y),
                    Size::new(cell_span as f32 * metrics.cell_width, 1.0),
                    fg,
                );
            }

            if flags.contains(cell::Flags::HIDDEN) {
                continue;
            }

            if is_wide {
                flush_text(
                    frame,
                    &mut run_text,
                    run_line,
                    run_start_col,
                    &mut run_col_len,
                    run_fg,
                    run_bold,
                    run_italic,
                );
                run_text.push(indexed.cell.c);
                run_line = line;
                run_start_col = col;
                run_col_len = 2;
                run_fg = fg;
                run_bold = bold;
                run_italic = italic;
                flush_text(
                    frame,
                    &mut run_text,
                    run_line,
                    run_start_col,
                    &mut run_col_len,
                    run_fg,
                    run_bold,
                    run_italic,
                );
                continue;
            }

            let same_run = !run_text.is_empty()
                && line == run_line
                && fg == run_fg
                && bold == run_bold
                && italic == run_italic
                && col == run_start_col + run_col_len;

            if indexed.cell.c == ' ' {
                if same_run {
                    run_text.push(' ');
                    run_col_len += 1;
                }
                continue;
            }

            if !same_run {
                flush_text(
                    frame,
                    &mut run_text,
                    run_line,
                    run_start_col,
                    &mut run_col_len,
                    run_fg,
                    run_bold,
                    run_italic,
                );
                run_line = line;
                run_start_col = col;
                run_col_len = 0;
                run_fg = fg;
                run_bold = bold;
                run_italic = italic;
            }
            run_text.push(indexed.cell.c);
            run_col_len += 1;
        }

        flush_bg(frame, bg_line, bg_start_col, &mut bg_col_len, bg_color);
        flush_text(
            frame,
            &mut run_text,
            run_line,
            run_start_col,
            &mut run_col_len,
            run_fg,
            run_bold,
            run_italic,
        );

        // Scrollback offset indicator pill when viewing history.
        if display_offset > 0 {
            let label = format!("↑ {display_offset}");
            let badge_w = (label.len() as f32 * 8.0 + 18.0).max(56.0);
            let badge_h = 22.0;
            let bx = (size.width - badge_w - 12.0).max(0.0);
            let by = 8.0;
            frame.fill_rectangle(
                Point::new(bx, by),
                Size::new(badge_w, badge_h),
                Color::from_rgba8(0x2d, 0x45, 0x73, 0.9),
            );
            frame.fill_text(Text {
                content: label,
                position: Point::new(bx + badge_w * 0.5, by + badge_h * 0.5),
                color: Color::WHITE,
                size: iced::Pixels(11.5),
                font: Font::MONOSPACE,
                align_x: text::Alignment::Center,
                align_y: Vertical::Center,
                ..Text::default()
            });
        }
    });
}

fn draw_terminal_cursor(frame: &mut Frame, view: &TerminalView<'_>) {
    if !view.cursor_visible && view.focused {
        return;
    }

    let metrics = view.metrics;
    let palette = view.palette;
    let pad = metrics.padding;

    view.engine.with_term(|term| {
        let content = term.renderable_content();
        let display_offset = content.display_offset as i32;
        if !content.mode.contains(TermMode::SHOW_CURSOR) || display_offset != 0 {
            return;
        }

        let cursor = content.cursor;
        let cx = pad + cursor.point.column.0 as f32 * metrics.cell_width;
        let cy = pad + (cursor.point.line.0 + display_offset) as f32 * metrics.cell_height;
        let cursor_color = Color {
            a: if view.focused { 0.78 } else { 0.55 },
            ..rgb_to_color(palette.cursor)
        };

        if !view.focused || cursor.shape == ansi::CursorShape::HollowBlock {
            frame.stroke(
                &Path::rectangle(
                    Point::new(cx + 0.5, cy + 0.5),
                    Size::new(metrics.cell_width - 1.0, metrics.cell_height - 1.0),
                ),
                Stroke::default().with_color(cursor_color).with_width(1.2),
            );
        } else {
            let effective_shape = match cursor.shape {
                ansi::CursorShape::Hidden => ansi::CursorShape::Hidden,
                ansi::CursorShape::Beam => ansi::CursorShape::Beam,
                ansi::CursorShape::Underline => ansi::CursorShape::Underline,
                ansi::CursorShape::Block | ansi::CursorShape::HollowBlock => {
                    match view.cursor_style {
                        CursorStylePref::Block => ansi::CursorShape::Block,
                        CursorStylePref::Beam => ansi::CursorShape::Beam,
                        CursorStylePref::Underline => ansi::CursorShape::Underline,
                    }
                }
            };
            match effective_shape {
                ansi::CursorShape::Beam => {
                    frame.fill_rectangle(
                        Point::new(cx, cy),
                        Size::new(2.0, metrics.cell_height),
                        cursor_color,
                    );
                }
                ansi::CursorShape::Underline => {
                    frame.fill_rectangle(
                        Point::new(cx, cy + metrics.cell_height - 2.0),
                        Size::new(metrics.cell_width, 2.0),
                        cursor_color,
                    );
                }
                ansi::CursorShape::Block | ansi::CursorShape::HollowBlock => {
                    frame.fill_rectangle(
                        Point::new(cx, cy),
                        Size::new(metrics.cell_width, metrics.cell_height),
                        cursor_color,
                    );
                }
                ansi::CursorShape::Hidden => {}
            }
        }
    });
}

fn match_highlight_color(
    point: GridPoint,
    matches: &[SearchMatch],
    active_match: Option<usize>,
    palette: &TerminalPalette,
) -> Option<Rgb> {
    if matches.is_empty() {
        return None;
    }
    if let Some(active_idx) = active_match
        && let Some(m) = matches.get(active_idx)
        && m.contains(point)
    {
        return Some(palette.search_active_bg);
    }
    if matches.iter().any(|m| m.contains(point)) {
        return Some(palette.search_match_bg);
    }
    None
}

pub fn rgb_to_color(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.r, rgb.g, rgb.b)
}

/// Converts an `iced` keyboard event into a `rift-term` `TerminalKey` and `KeyModifiers`.
pub fn map_iced_key(
    key: &Key,
    modifiers: Modifiers,
    text: Option<&str>,
) -> Option<(TerminalKey, KeyModifiers)> {
    let km = KeyModifiers {
        shift: modifiers.shift(),
        ctrl: modifiers.control(),
        alt: modifiers.alt(),
    };

    let tk = match key {
        Key::Named(named) => match named {
            Named::Enter => TerminalKey::Enter,
            Named::Backspace => TerminalKey::Backspace,
            Named::Tab => TerminalKey::Tab,
            Named::Escape => TerminalKey::Escape,
            Named::Space => TerminalKey::Space,
            Named::Insert => TerminalKey::Insert,
            Named::Delete => TerminalKey::Delete,
            Named::Home => TerminalKey::Home,
            Named::End => TerminalKey::End,
            Named::PageUp => TerminalKey::PageUp,
            Named::PageDown => TerminalKey::PageDown,
            Named::ArrowUp => TerminalKey::ArrowUp,
            Named::ArrowDown => TerminalKey::ArrowDown,
            Named::ArrowLeft => TerminalKey::ArrowLeft,
            Named::ArrowRight => TerminalKey::ArrowRight,
            Named::F1 => TerminalKey::F(1),
            Named::F2 => TerminalKey::F(2),
            Named::F3 => TerminalKey::F(3),
            Named::F4 => TerminalKey::F(4),
            Named::F5 => TerminalKey::F(5),
            Named::F6 => TerminalKey::F(6),
            Named::F7 => TerminalKey::F(7),
            Named::F8 => TerminalKey::F(8),
            Named::F9 => TerminalKey::F(9),
            Named::F10 => TerminalKey::F(10),
            Named::F11 => TerminalKey::F(11),
            Named::F12 => TerminalKey::F(12),
            _ => return None,
        },
        Key::Character(ch) => {
            if km.ctrl || km.alt {
                TerminalKey::Char(ch.to_string())
            } else if let Some(t) = text.filter(|s| !s.is_empty()) {
                TerminalKey::Char(t.to_owned())
            } else {
                TerminalKey::Char(ch.to_string())
            }
        }
        Key::Unidentified => {
            let t = text.filter(|s| !s.is_empty())?;
            TerminalKey::Char(t.to_owned())
        }
    };

    Some((tk, km))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_metrics_computes_grid_dimensions_and_pixel_mapping() {
        let metrics = CellMetrics {
            font: Font::MONOSPACE,
            font_size: 14.0,
            line_height: 1.28,
            cell_width: 8.0,
            cell_height: 18.0,
            padding: 8.0,
        };

        assert_eq!(metrics.grid_dimensions(Size::new(816.0, 556.0)), (100, 30));
        assert_eq!(metrics.grid_dimensions(Size::new(10.0, 10.0)), (2, 1));

        assert_eq!(
            metrics.pixel_to_cell(Point::new(9.0, 10.0)),
            (0, 0, Side::Left)
        );
        assert_eq!(
            metrics.pixel_to_cell(Point::new(14.0, 10.0)),
            (0, 0, Side::Right)
        );
        assert_eq!(
            metrics.pixel_to_cell(Point::new(25.0, 45.0)),
            (2, 2, Side::Left)
        );
    }

    #[test]
    fn maps_iced_keys_to_terminal_keys() {
        let (k, m) =
            map_iced_key(&Key::Character("c".into()), Modifiers::CTRL, Some("\u{3}")).unwrap();
        assert_eq!(k, TerminalKey::Char("c".into()));
        assert!(m.ctrl);

        let (k, m) = map_iced_key(&Key::Named(Named::ArrowUp), Modifiers::empty(), None).unwrap();
        assert_eq!(k, TerminalKey::ArrowUp);
        assert!(!m.ctrl && !m.shift && !m.alt);

        assert!(map_iced_key(&Key::Named(Named::Shift), Modifiers::SHIFT, None).is_none());
    }
}

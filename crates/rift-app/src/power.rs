use std::time::Duration;

pub const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(530);

/// Power-aware window focus, minimize, cursor-blink, and hidden-tab redraw gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerManager {
    window_focused: bool,
    window_minimized: bool,
    cursor_blink_enabled: bool,
    cursor_visible: bool,
}

impl PowerManager {
    pub fn new(cursor_blink_enabled: bool) -> Self {
        Self {
            window_focused: true,
            window_minimized: false,
            cursor_blink_enabled,
            cursor_visible: true,
        }
    }

    /// Updates focus state. Returns `true` if rendering just resumed from an inactive state.
    pub fn on_focus_changed(&mut self, focused: bool) -> bool {
        let was_active = self.window_focused && !self.window_minimized;
        self.window_focused = focused;
        if focused {
            self.window_minimized = false;
        }
        self.cursor_visible = true;
        let is_active = self.window_focused && !self.window_minimized;
        !was_active && is_active
    }

    /// Updates minimized state based on client viewport size (Windows reports <= 1px when minimized).
    /// Returns `true` if the window just resumed from minimized while focused.
    pub fn on_window_resized(&mut self, width: f32, height: f32) -> bool {
        let was_active = self.window_focused && !self.window_minimized;
        self.window_minimized = width <= 1.0 || height <= 1.0;
        if self.window_minimized {
            self.cursor_visible = true;
        }
        let is_active = self.window_focused && !self.window_minimized;
        !was_active && is_active
    }

    /// Redraw scheduling is allowed only for the active visible tab while the window is
    /// focused and not minimized. Hidden tabs still parse incoming bytes offscreen.
    pub fn should_schedule_terminal_redraws(&self, tab_is_active: bool) -> bool {
        self.window_focused && !self.window_minimized && tab_is_active
    }

    /// Cursor blink timer runs only when enabled, window is focused/visible, and terminal has focus.
    pub fn should_blink_cursor(&self, terminal_focused: bool) -> bool {
        self.cursor_blink_enabled
            && self.window_focused
            && !self.window_minimized
            && terminal_focused
    }

    pub fn on_blink_tick(&mut self) {
        if self.cursor_blink_enabled && self.window_focused && !self.window_minimized {
            self.cursor_visible = !self.cursor_visible;
        } else {
            self.cursor_visible = true;
        }
    }

    pub fn reset_cursor_blink(&mut self) {
        self.cursor_visible = true;
    }

    pub fn is_cursor_visible(&self) -> bool {
        if self.cursor_blink_enabled && self.window_focused && !self.window_minimized {
            self.cursor_visible
        } else {
            true
        }
    }

    pub fn is_window_focused(&self) -> bool {
        self.window_focused
    }

    pub fn is_window_minimized(&self) -> bool {
        self.window_minimized
    }

    pub fn set_cursor_blink_enabled(&mut self, enabled: bool) {
        self.cursor_blink_enabled = enabled;
        self.cursor_visible = true;
    }
}

pub fn next_tab_index(current: usize, len: usize) -> Option<usize> {
    if len == 0 {
        None
    } else {
        Some((current + 1) % len)
    }
}

pub fn prev_tab_index(current: usize, len: usize) -> Option<usize> {
    if len == 0 {
        None
    } else {
        Some((current + len - 1) % len)
    }
}

pub fn active_tab_after_close(
    active: Option<usize>,
    closed: usize,
    new_len: usize,
) -> Option<usize> {
    if new_len == 0 {
        return None;
    }
    match active {
        None => Some(0),
        Some(idx) if idx > closed => Some(idx - 1),
        Some(idx) if idx == closed => Some(closed.min(new_len - 1)),
        Some(idx) => Some(idx.min(new_len - 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_cursor_blink_and_redraws_when_unfocused_or_minimized() {
        let mut pm = PowerManager::new(true);
        assert!(pm.should_schedule_terminal_redraws(true));
        assert!(!pm.should_schedule_terminal_redraws(false));
        assert!(pm.should_blink_cursor(true));
        assert!(!pm.should_blink_cursor(false));

        // Unfocus stops cursor blink and pauses redraw scheduling.
        assert!(!pm.on_focus_changed(false));
        assert!(!pm.is_window_focused());
        assert!(!pm.should_schedule_terminal_redraws(true));
        assert!(!pm.should_blink_cursor(true));
        assert!(pm.is_cursor_visible());

        // Refocus resumes rendering and signals immediate repaint.
        assert!(pm.on_focus_changed(true));
        assert!(pm.is_window_focused());
        assert!(pm.should_schedule_terminal_redraws(true));
        assert!(pm.should_blink_cursor(true));

        // Minimize (0x0 client size on Windows) pauses both blink and redraws.
        assert!(!pm.on_window_resized(0.0, 0.0));
        assert!(pm.is_window_minimized());
        assert!(!pm.should_schedule_terminal_redraws(true));
        assert!(!pm.should_blink_cursor(true));

        // Restore window size resumes rendering and signals immediate repaint.
        assert!(pm.on_window_resized(1040.0, 660.0));
        assert!(!pm.is_window_minimized());
        assert!(pm.should_schedule_terminal_redraws(true));
    }

    #[test]
    fn cursor_blink_toggles_and_resets_on_typing() {
        let mut pm = PowerManager::new(true);
        assert!(pm.is_cursor_visible());
        pm.on_blink_tick();
        assert!(!pm.is_cursor_visible());
        pm.reset_cursor_blink();
        assert!(pm.is_cursor_visible());

        let solid = PowerManager::new(false);
        assert!(!solid.should_blink_cursor(true));
        assert!(solid.is_cursor_visible());
    }

    #[test]
    fn tab_navigation_wraps_and_handles_close_cleanly() {
        assert_eq!(next_tab_index(0, 0), None);
        assert_eq!(next_tab_index(0, 3), Some(1));
        assert_eq!(next_tab_index(2, 3), Some(0));

        assert_eq!(prev_tab_index(0, 0), None);
        assert_eq!(prev_tab_index(0, 3), Some(2));
        assert_eq!(prev_tab_index(2, 3), Some(1));

        assert_eq!(active_tab_after_close(Some(0), 0, 0), None);
        assert_eq!(active_tab_after_close(Some(1), 0, 2), Some(0));
        assert_eq!(active_tab_after_close(Some(2), 2, 2), Some(1));
        assert_eq!(active_tab_after_close(Some(0), 2, 2), Some(0));
    }
}

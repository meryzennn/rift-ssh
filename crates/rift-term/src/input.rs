use alacritty_terminal::term::TermMode;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl KeyModifiers {
    fn xterm_param(self) -> u8 {
        1 + u8::from(self.shift) + (u8::from(self.alt) << 1) + (u8::from(self.ctrl) << 2)
    }

    fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalKey {
    Enter,
    Backspace,
    Tab,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    F(u8),
    Space,
    Char(String),
}

pub fn encode_key(key: &TerminalKey, modifiers: KeyModifiers, mode: TermMode) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let mod_param = modifiers.xterm_param();

    match key {
        TerminalKey::Enter => Some(if modifiers.alt {
            vec![0x1b, b'\r']
        } else {
            vec![b'\r']
        }),
        TerminalKey::Backspace => Some(if modifiers.ctrl {
            vec![0x08]
        } else if modifiers.alt {
            vec![0x1b, 0x7f]
        } else {
            vec![0x7f]
        }),
        TerminalKey::Tab => Some(if modifiers.shift {
            b"\x1b[Z".to_vec()
        } else {
            vec![b'\t']
        }),
        TerminalKey::Escape => Some(vec![0x1b]),
        TerminalKey::Space => Some(if modifiers.ctrl {
            vec![0x00]
        } else if modifiers.alt {
            vec![0x1b, b' ']
        } else {
            vec![b' ']
        }),
        TerminalKey::ArrowUp => Some(encode_cursor_key(b'A', mod_param, app_cursor)),
        TerminalKey::ArrowDown => Some(encode_cursor_key(b'B', mod_param, app_cursor)),
        TerminalKey::ArrowRight => Some(encode_cursor_key(b'C', mod_param, app_cursor)),
        TerminalKey::ArrowLeft => Some(encode_cursor_key(b'D', mod_param, app_cursor)),
        TerminalKey::Home => Some(encode_cursor_key(b'H', mod_param, app_cursor)),
        TerminalKey::End => Some(encode_cursor_key(b'F', mod_param, app_cursor)),
        TerminalKey::Insert => Some(encode_tilde_key(2, mod_param)),
        TerminalKey::Delete => Some(encode_tilde_key(3, mod_param)),
        TerminalKey::PageUp => Some(encode_tilde_key(5, mod_param)),
        TerminalKey::PageDown => Some(encode_tilde_key(6, mod_param)),
        TerminalKey::F(n) => encode_function_key(*n, mod_param),
        TerminalKey::Char(text) => encode_text(text, modifiers),
    }
}

/// Encodes clipboard text for terminal insertion.
/// When `TermMode::BRACKETED_PASTE` is active, strips nested end markers to prevent injection.
pub fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let sanitized = text.replace("\x1b[200~", "").replace("\x1b[201~", "");
        let mut out = Vec::with_capacity(sanitized.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(sanitized.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

fn encode_cursor_key(code: u8, mod_param: u8, app_cursor: bool) -> Vec<u8> {
    if mod_param > 1 {
        format!("\x1b[1;{mod_param}{}", code as char).into_bytes()
    } else if app_cursor {
        vec![0x1b, b'O', code]
    } else {
        vec![0x1b, b'[', code]
    }
}

fn encode_tilde_key(code: u8, mod_param: u8) -> Vec<u8> {
    if mod_param > 1 {
        format!("\x1b[{code};{mod_param}~").into_bytes()
    } else {
        format!("\x1b[{code}~").into_bytes()
    }
}

fn encode_function_key(n: u8, mod_param: u8) -> Option<Vec<u8>> {
    match n {
        1..=4 => {
            let suffix = match n {
                1 => 'P',
                2 => 'Q',
                3 => 'R',
                _ => 'S',
            };
            Some(if mod_param > 1 {
                format!("\x1b[1;{mod_param}{suffix}").into_bytes()
            } else {
                format!("\x1bO{suffix}").into_bytes()
            })
        }
        5..=12 => {
            const CODES: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            let code = CODES[usize::from(n - 5)];
            Some(encode_tilde_key(code, mod_param))
        }
        _ => None,
    }
}

fn encode_text(text: &str, modifiers: KeyModifiers) -> Option<Vec<u8>> {
    if modifiers.ctrl {
        let ch = text.chars().next()?;
        let ctrl_byte = match ch.to_ascii_lowercase() {
            'a'..='z' => (ch.to_ascii_lowercase() as u8) - b'a' + 1,
            '@' | '2' | ' ' => 0x00,
            '[' | '3' => 0x1b,
            '\\' | '4' => 0x1c,
            ']' | '5' => 0x1d,
            '^' | '6' => 0x1e,
            '_' | '-' | '7' => 0x1f,
            '?' | '8' => 0x7f,
            _ => return None,
        };
        return Some(if modifiers.alt {
            vec![0x1b, ctrl_byte]
        } else {
            vec![ctrl_byte]
        });
    }

    if text.is_empty() {
        return None;
    }

    if modifiers.alt && !modifiers.ctrl {
        let mut out = Vec::with_capacity(text.len() + 1);
        out.push(0x1b);
        out.extend_from_slice(text.as_bytes());
        return Some(out);
    }

    if !modifiers.any() || modifiers.shift {
        return Some(text.as_bytes().to_vec());
    }

    None
}

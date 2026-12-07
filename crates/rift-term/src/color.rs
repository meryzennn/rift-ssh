use alacritty_terminal::vte::ansi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn dim(self) -> Self {
        Self {
            r: ((self.r as u16 * 2) / 3) as u8,
            g: ((self.g as u16 * 2) / 3) as u8,
            b: ((self.b as u16 * 2) / 3) as u8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalPalette {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection_bg: Rgb,
    pub search_match_bg: Rgb,
    pub search_active_bg: Rgb,
    pub ansi: [Rgb; 16],
}

impl Default for TerminalPalette {
    fn default() -> Self {
        Self::rift_dark()
    }
}

impl TerminalPalette {
    pub const fn rift_dark() -> Self {
        Self {
            background: Rgb::new(0x13, 0x16, 0x1d),
            foreground: Rgb::new(0xe6, 0xeb, 0xf5),
            cursor: Rgb::new(0x5b, 0x8e, 0xf4),
            selection_bg: Rgb::new(0x2d, 0x45, 0x73),
            search_match_bg: Rgb::new(0x5c, 0x4a, 0x1f),
            search_active_bg: Rgb::new(0xb8, 0x79, 0x1e),
            ansi: [
                Rgb::new(0x1c, 0x20, 0x2b),
                Rgb::new(0xf2, 0x6b, 0x7a),
                Rgb::new(0x3d, 0xd6, 0x8c),
                Rgb::new(0xf2, 0xb8, 0x4b),
                Rgb::new(0x5b, 0x8e, 0xf4),
                Rgb::new(0xbb, 0x86, 0xfc),
                Rgb::new(0x56, 0xd4, 0xdd),
                Rgb::new(0xd0, 0xd7, 0xe5),
                Rgb::new(0x4b, 0x55, 0x6b),
                Rgb::new(0xff, 0x85, 0x93),
                Rgb::new(0x63, 0xe6, 0xa8),
                Rgb::new(0xff, 0xcf, 0x6e),
                Rgb::new(0x7c, 0xa8, 0xff),
                Rgb::new(0xd2, 0xa6, 0xff),
                Rgb::new(0x7d, 0xe6, 0xed),
                Rgb::new(0xf4, 0xf7, 0xfc),
            ],
        }
    }

    pub fn resolve(&self, color: ansi::Color, _is_fg: bool) -> Rgb {
        match color {
            ansi::Color::Spec(rgb) => Rgb::new(rgb.r, rgb.g, rgb.b),
            ansi::Color::Named(named) => self.resolve_named(named),
            ansi::Color::Indexed(idx) => self.resolve_indexed(idx),
        }
    }

    fn resolve_named(&self, named: ansi::NamedColor) -> Rgb {
        use ansi::NamedColor;
        match named {
            NamedColor::Black => self.ansi[0],
            NamedColor::Red => self.ansi[1],
            NamedColor::Green => self.ansi[2],
            NamedColor::Yellow => self.ansi[3],
            NamedColor::Blue => self.ansi[4],
            NamedColor::Magenta => self.ansi[5],
            NamedColor::Cyan => self.ansi[6],
            NamedColor::White => self.ansi[7],
            NamedColor::BrightBlack => self.ansi[8],
            NamedColor::BrightRed => self.ansi[9],
            NamedColor::BrightGreen => self.ansi[10],
            NamedColor::BrightYellow => self.ansi[11],
            NamedColor::BrightBlue => self.ansi[12],
            NamedColor::BrightMagenta => self.ansi[13],
            NamedColor::BrightCyan => self.ansi[14],
            NamedColor::BrightWhite => self.ansi[15],
            NamedColor::DimBlack => self.ansi[0].dim(),
            NamedColor::DimRed => self.ansi[1].dim(),
            NamedColor::DimGreen => self.ansi[2].dim(),
            NamedColor::DimYellow => self.ansi[3].dim(),
            NamedColor::DimBlue => self.ansi[4].dim(),
            NamedColor::DimMagenta => self.ansi[5].dim(),
            NamedColor::DimCyan => self.ansi[6].dim(),
            NamedColor::DimWhite => self.ansi[7].dim(),
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::DimForeground => self.foreground.dim(),
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
        }
    }

    fn resolve_indexed(&self, idx: u8) -> Rgb {
        const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

        if idx < 16 {
            self.ansi[usize::from(idx)]
        } else if idx >= 232 {
            let v = 8 + (idx - 232) * 10;
            Rgb::new(v, v, v)
        } else {
            let n = idx - 16;
            let r = CUBE_LEVELS[usize::from(n / 36)];
            let g = CUBE_LEVELS[usize::from((n % 36) / 6)];
            let b = CUBE_LEVELS[usize::from(n % 6)];
            Rgb::new(r, g, b)
        }
    }
}

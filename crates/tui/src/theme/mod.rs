mod contrast;
mod program;

use std::env;

use ratatui::style::{Color, Modifier, Style};

use program::ProgramColours;

/// Panels differ by shade instead of borders, and colour is kept for things with a meaning.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub base: Style,
    pub side: Style,
    pub bar: Style,
    pub dialog: Style,
    /// The selected row where the keys go.
    pub selected: Style,
    /// The selected row of a list that isn't in use.
    pub remembered: Style,
    pub strong: Style,
    pub muted: Style,
    pub faint: Style,
    pub accent: Style,
    pub good: Style,
    pub warn: Style,
    pub bad: Style,
    pub moved: Style,
    pub added_line: Style,
    pub removed_line: Style,
    /// The name that a key press would look up.
    pub name: Style,
    pub code_keyword: Style,
    pub code_type: Style,
    pub code_text: Style,
    pub code_punctuation: Style,
    pub program: ProgramColours,
}

/// A colour, and the closest one in the 256 that older terminals have.
type Shade = (u32, u8);

struct Palette {
    base: Shade,
    side: Shade,
    bar: Shade,
    selected: Shade,
    remembered: Shade,
    text: Shade,
    strong: Shade,
    muted: Shade,
    faint: Shade,
    accent: Shade,
    good: Shade,
    warn: Shade,
    bad: Shade,
    moved: Shade,
    added_line: Shade,
    removed_line: Shade,
    name: Shade,
    code_keyword: Shade,
    code_type: Shade,
    code_text: Shade,
    code_punctuation: Shade,
    program: [Shade; 16],
}

const DARK: Palette = Palette {
    base: (0x1b1b1e, 234),
    side: (0x232327, 235),
    bar: (0x2c2c31, 236),
    selected: (0x42424a, 239),
    remembered: (0x313137, 237),
    text: (0xd6d6da, 252),
    strong: (0xf4f4f6, 231),
    muted: (0x92929b, 246),
    faint: (0x5e5e67, 241),
    accent: (0x7fabea, 110),
    good: (0x8fca93, 114),
    warn: (0xe6b562, 179),
    bad: (0xe67f74, 174),
    moved: (0xb99fdc, 140),
    added_line: (0x1e3025, 22),
    removed_line: (0x3b2426, 52),
    name: (0x34507c, 24),
    code_keyword: (0xb3a4d2, 146),
    code_type: (0x93c1c4, 109),
    code_text: (0xc9b48e, 180),
    code_punctuation: (0x92929b, 246),
    program: [
        (0x3a3a41, 237),
        (0xe67f74, 174),
        (0x8fca93, 114),
        (0xe6b562, 179),
        (0x7fabea, 110),
        (0xb99fdc, 140),
        (0x93c1c4, 109),
        (0xd6d6da, 252),
        (0x92929b, 246),
        (0xf29b91, 210),
        (0xa9dcac, 151),
        (0xf2cb87, 222),
        (0xa3c4f3, 153),
        (0xcfbaea, 183),
        (0xb0d8da, 152),
        (0xf4f4f6, 231),
    ],
};

const LIGHT: Palette = Palette {
    base: (0xfcfcfb, 231),
    side: (0xf3f3f1, 255),
    bar: (0xe8e8e5, 254),
    selected: (0xcfcfcb, 251),
    remembered: (0xdededb, 253),
    text: (0x2b2b2f, 235),
    strong: (0x000000, 16),
    muted: (0x67676d, 242),
    faint: (0xa3a3a8, 247),
    accent: (0x2b5fb3, 25),
    good: (0x26702f, 28),
    warn: (0x8f5b00, 94),
    bad: (0xb3342a, 124),
    moved: (0x764ba3, 97),
    added_line: (0xdcf1df, 194),
    removed_line: (0xfae0dd, 224),
    name: (0xbcd3f7, 153),
    code_keyword: (0x6a4b9c, 97),
    code_type: (0x1f6a72, 23),
    code_text: (0x7d5a14, 94),
    code_punctuation: (0x67676d, 242),
    program: [
        (0x2b2b2f, 235),
        (0xb3342a, 124),
        (0x26702f, 28),
        (0x8f5b00, 94),
        (0x2b5fb3, 25),
        (0x764ba3, 97),
        (0x1f6a72, 23),
        (0xcfcfcb, 251),
        (0x6b6b71, 242),
        (0xc2382d, 160),
        (0x2c7d36, 28),
        (0x946000, 94),
        (0x3169c4, 26),
        (0x8254b3, 97),
        (0x24757e, 30),
        (0xffffff, 231),
    ],
};

impl Theme {
    /// `KNOCKON_THEME` decides, then what the terminal says about its background.
    pub fn from_environment() -> Self {
        let read = |name| env::var(name).unwrap_or_default();
        let has_all_colours = matches!(read("COLORTERM").as_str(), "truecolor" | "24bit");
        let is_light = is_light(&read("KNOCKON_THEME"), &read("COLORFGBG"));
        Self::new(if is_light { &LIGHT } else { &DARK }, has_all_colours)
    }

    fn new(palette: &Palette, has_all_colours: bool) -> Self {
        let color = |(rgb, index): Shade| {
            if has_all_colours {
                Color::from_u32(rgb)
            } else {
                Color::Indexed(index)
            }
        };
        let front = |shade| Style::new().fg(color(shade));
        let back = |shade| Style::new().bg(color(shade));
        let panel = |shade| back(shade).fg(color(palette.text));
        Self {
            base: panel(palette.base),
            side: panel(palette.side),
            bar: panel(palette.bar),
            dialog: panel(palette.bar),
            selected: back(palette.selected),
            remembered: back(palette.remembered),
            strong: front(palette.strong).add_modifier(Modifier::BOLD),
            muted: front(palette.muted),
            faint: front(palette.faint),
            accent: front(palette.accent),
            good: front(palette.good),
            warn: front(palette.warn),
            bad: front(palette.bad),
            moved: front(palette.moved),
            added_line: back(palette.added_line),
            removed_line: back(palette.removed_line),
            name: back(palette.name).fg(color(palette.strong)),
            code_keyword: front(palette.code_keyword),
            code_type: front(palette.code_type),
            code_text: front(palette.code_text),
            code_punctuation: front(palette.code_punctuation),
            program: ProgramColours::new(&palette.program, palette.text, palette.base, color),
        }
    }
}

// COLORFGBG looks like `15;0`, and its last number is the background.
fn is_light(wanted: &str, terminal: &str) -> bool {
    match wanted {
        "light" => true,
        "dark" => false,
        _ => matches!(terminal.rsplit(';').next(), Some("7" | "15")),
    }
}

#[cfg(test)]
pub fn for_tests() -> Theme {
    Theme::new(&DARK, true)
}

#[cfg(test)]
mod tests {
    use super::contrast::contrast;
    use super::*;

    #[test]
    fn the_users_choice_wins_over_the_terminal() {
        assert!(is_light("", "0;15"));
        assert!(!is_light("", "15;0"));
        assert!(!is_light("", ""));
        assert!(!is_light("dark", "0;15"));
        assert!(is_light("light", "15;0"));
    }

    // The common accessibility rule: text needs a contrast of at least 4.5.
    #[test]
    fn text_is_readable_on_every_panel() {
        for palette in [&DARK, &LIGHT] {
            for panel in [palette.base, palette.side, palette.bar] {
                for text in [
                    palette.text,
                    palette.muted,
                    palette.accent,
                    palette.good,
                    palette.warn,
                    palette.bad,
                    palette.moved,
                    palette.code_keyword,
                    palette.code_type,
                    palette.code_text,
                    palette.code_punctuation,
                ] {
                    let contrast = contrast(panel.0, text.0);
                    assert!(contrast >= 4.5, "{:x} on {:x}: {contrast}", text.0, panel.0);
                }
            }
            for row in [
                palette.selected,
                palette.name,
                palette.added_line,
                palette.removed_line,
            ] {
                assert!(contrast(row.0, palette.text.0) >= 4.5);
            }
        }
    }
}

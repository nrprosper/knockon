use std::mem;
use std::num::NonZeroU16;

use vt100::{Callbacks, Parser};

use super::Size;
use crate::Printed;

/// Rows that are kept after they left the screen.
const REMEMBERED: usize = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// One place on the screen, and how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell<'a> {
    /// Empty where nothing was printed.
    pub text: &'a str,
    pub front: Color,
    pub back: Color,
    pub is_bold: bool,
    pub is_dim: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
    pub is_inverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Up(usize),
    Down(usize),
    Top,
    Bottom,
}

/// What a program printed, as a terminal would show it.
pub struct Screen {
    parser: Parser<Replies>,
}

impl Screen {
    pub fn new(size: Size) -> Self {
        let (rows, columns) = lengths(size);
        let replies = Replies::default();
        Self {
            parser: Parser::new_with_callbacks(rows, columns, REMEMBERED, replies),
        }
    }

    pub fn size(&self) -> Size {
        let (rows, columns) = self.parser.screen().size();
        Size {
            rows: rows.get(),
            columns: columns.get(),
        }
    }

    pub fn resize(&mut self, size: Size) {
        let (rows, columns) = lengths(size);
        self.parser.set_size(rows, columns);
    }

    pub fn print(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    /// Answers to what the program asked its terminal.
    pub fn take_replies(&mut self) -> Vec<u8> {
        mem::take(&mut self.parser.callbacks_mut().0)
    }

    pub fn cell(&self, row: u16, column: u16) -> Option<Cell<'_>> {
        let cell = self.parser.screen().cell(row, column)?;
        Some(Cell {
            text: cell.contents(),
            front: color(cell.fgcolor()),
            back: color(cell.bgcolor()),
            is_bold: cell.bold(),
            is_dim: cell.dim(),
            is_italic: cell.italic(),
            is_underlined: cell.underline(),
            is_inverse: cell.inverse(),
        })
    }

    /// Nothing while it is hidden or out of sight.
    pub fn cursor(&self) -> Option<(u16, u16)> {
        let screen = self.parser.screen();
        let is_visible = !screen.hide_cursor() && self.scrolled() == 0;
        is_visible.then(|| screen.cursor_position())
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        let rows = match scroll {
            Scroll::Up(rows) => self.scrolled() + rows,
            Scroll::Down(rows) => self.scrolled().saturating_sub(rows),
            Scroll::Top => usize::MAX,
            Scroll::Bottom => 0,
        };
        self.parser.screen_mut().set_scrollback(rows);
    }

    /// How many rows lie below what is shown.
    pub fn scrolled(&self) -> usize {
        self.parser.screen().scrollback()
    }

    pub fn line(&self, row: u16) -> String {
        let screen = self.parser.screen();
        let columns = screen.size().1.get();
        let mut rows = screen.rows(0, columns).skip(row.into());
        rows.next().unwrap_or_default().trim_end().to_owned()
    }

    /// Everything that was printed and is still remembered, from the oldest row on.
    pub fn history(&mut self) -> Vec<Printed> {
        let shown = self.scrolled();
        let height = self.size().rows;
        let screen = self.parser.screen_mut();
        let columns = screen.size().1.get();
        let total = screen.scrollback_len() + usize::from(height);
        let mut history = Vec::with_capacity(total);
        while history.len() < total {
            let below = total - history.len();
            screen.set_scrollback(below.saturating_sub(height.into()));
            // The last page can overlap with the one before.
            let known = usize::from(height).saturating_sub(below);
            let rows = (0..height).zip(screen.rows(0, columns)).skip(known);
            history.extend(rows.map(|(row, text)| Printed {
                text,
                goes_on: screen.row_wrapped(row),
            }));
        }
        screen.set_scrollback(shown);
        history
    }

    /// The first row on screen, counted from the oldest one.
    pub fn first_row(&self) -> usize {
        self.parser.screen().scrollback_len() - self.scrolled()
    }

    /// Whether arrow keys are sent in the form that full-screen programs ask for.
    pub fn wants_application_keys(&self) -> bool {
        self.parser.screen().application_cursor()
    }

    pub fn wants_marked_paste(&self) -> bool {
        self.parser.screen().bracketed_paste()
    }
}

fn lengths(size: Size) -> (NonZeroU16, NonZeroU16) {
    let length = |length| NonZeroU16::new(length).unwrap_or(NonZeroU16::MIN);
    (length(size.rows), length(size.columns))
}

fn color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Default,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(red, green, blue) => Color::Rgb(red, green, blue),
    }
}

/// Some programs wait until their terminal says where the cursor is, or what it can do.
#[derive(Default)]
struct Replies(Vec<u8>);

impl Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        parameters: &[&[u16]],
        letter: char,
    ) {
        let parameter = parameters.first().and_then(|values| values.first());
        match (first, letter, parameter.copied().unwrap_or(0)) {
            (None, 'n', 5) => self.0.extend(b"\x1b[0n"),
            (None, 'n', 6) => {
                let (row, column) = screen.cursor_position();
                let place = format!("\x1b[{};{}R", row + 1, column + 1);
                self.0.extend(place.into_bytes());
            }
            // A simple terminal with colours.
            (None, 'c', 0) => self.0.extend(b"\x1b[?62;22c"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(printed: &str) -> Screen {
        let mut screen = Screen::new(Size {
            rows: 3,
            columns: 10,
        });
        screen.print(printed.as_bytes());
        screen
    }

    #[test]
    fn colours_and_movements_are_understood() {
        let screen = screen("50%\r\x1b[1;31m100\x1b[0m%\x1b[3;4H\x1b[38;2;1;2;3mx");
        assert_eq!(screen.line(0), "100%");
        let one = screen.cell(0, 0).unwrap();
        assert!(one.is_bold);
        assert_eq!((one.text, one.front), ("1", Color::Indexed(1)));
        let last = screen.cell(2, 3).unwrap();
        assert_eq!((last.text, last.front), ("x", Color::Rgb(1, 2, 3)));
        assert_eq!(screen.cursor(), Some((2, 4)));
    }

    #[test]
    fn old_rows_can_be_read_again() {
        let mut screen = screen("1\r\n2\r\n3\r\n4\r\n5\r\n6\r\nseven is long");
        let history = screen.history();
        let texts: Vec<_> = history.iter().map(|row| row.text.trim_end()).collect();
        assert_eq!(texts, ["1", "2", "3", "4", "5", "6", "seven is l", "ong"]);
        assert!(history[6].goes_on && !history[5].goes_on);
        assert_eq!((screen.scrolled(), screen.first_row()), (0, 5));

        screen.scroll(Scroll::Up(2));
        assert_eq!((screen.line(0).as_str(), screen.first_row()), ("4", 3));
        assert_eq!(screen.cursor(), None);
        // What is being read stays in place while more is printed.
        screen.print(b"\r\nmore");
        assert_eq!(screen.line(0), "4");
        assert_eq!(screen.history().len(), 9);
        assert_eq!(screen.line(0), "4");
        screen.scroll(Scroll::Top);
        assert_eq!(screen.line(0), "1");
    }

    #[test]
    fn questions_to_the_terminal_get_an_answer() {
        let mut screen = screen("ab\x1b[6n\x1b[c\x1b[?1h\x1b[?2004h");
        assert_eq!(screen.take_replies(), b"\x1b[1;3R\x1b[?62;22c");
        assert!(screen.take_replies().is_empty());
        assert!(screen.wants_application_keys() && screen.wants_marked_paste());
    }

    #[test]
    fn garbage_and_sudden_sizes_do_no_harm() {
        let parts = [
            "\x1b[", "\x1b]0;", ";", "H", "m", "J", "K", "r", "L", "?1049h", "é", "用", "\r\n",
            "\t", "9999", "3",
        ];
        let mut screen = screen("");
        // Always the same sequence, so a failure can be repeated.
        let mut state = 7_u32;
        let mut next = |below: usize| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as usize % below
        };
        for _ in 0..200_000 {
            screen.print(parts[next(parts.len())].as_bytes());
            if next(500) == 0 {
                let rows = u16::try_from(next(40)).unwrap();
                let columns = u16::try_from(next(90)).unwrap();
                screen.resize(Size { rows, columns });
                screen.scroll(Scroll::Up(next(9)));
                let _ = (screen.cursor(), screen.first_row(), screen.line(0));
            }
        }
        assert!(!screen.history().is_empty());
    }
}

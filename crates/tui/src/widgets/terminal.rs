use std::ops::Range;

use knockon_run::{Color as Printed, Screen};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use super::fill;
use crate::theme::Theme;

/// Letters of the output that stand out, counted from the start of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub row: usize,
    pub letters: Range<usize>,
}

/// Draws what a program printed, in the colours that it chose.
pub fn draw_screen(
    frame: &mut Frame,
    area: Rect,
    screen: &Screen,
    mark: Option<&Mark>,
    theme: &Theme,
) {
    let buffer = frame.buffer_mut();
    let size = screen.size();
    for row in 0..area.height.min(size.rows) {
        for column in 0..area.width.min(size.columns) {
            let Some(cell) = screen.cell(row, column) else {
                continue;
            };
            let target = &mut buffer[(area.x + column, area.y + row)];
            if !cell.text.is_empty() {
                target.set_symbol(cell.text);
            }
            let mut style = Style::new();
            if let Some(front) = front(cell.front, cell.back, theme) {
                style = style.fg(front);
            }
            if let Some(back) = back(cell.back, theme) {
                style = style.bg(back);
            }
            for (is_set, modifier) in [
                (cell.is_bold, Modifier::BOLD),
                (cell.is_dim, Modifier::DIM),
                (cell.is_italic, Modifier::ITALIC),
                (cell.is_underlined, Modifier::UNDERLINED),
                (cell.is_inverse, Modifier::REVERSED),
            ] {
                if is_set {
                    style = style.add_modifier(modifier);
                }
            }
            target.set_style(style);
        }
    }
    if let Some(mark) = mark {
        draw_mark(frame, area, screen, mark, theme);
    }
}

fn draw_mark(frame: &mut Frame, area: Rect, screen: &Screen, mark: &Mark, theme: &Theme) {
    let columns = usize::from(screen.size().columns).max(1);
    for letter in mark.letters.clone() {
        // It goes on in the next row when the line is too long for one.
        let row = (mark.row + letter / columns).checked_sub(screen.first_row());
        let row = row.and_then(|row| u16::try_from(row).ok());
        let column = u16::try_from(letter % columns).unwrap_or(u16::MAX);
        let Some(row) = row.filter(|row| *row < area.height && column < area.width) else {
            continue;
        };
        let cell = Rect {
            x: area.x + column,
            y: area.y + row,
            width: 1,
            height: 1,
        };
        fill(frame, cell, theme.name);
    }
}

fn front(front: Printed, back: Printed, theme: &Theme) -> Option<Color> {
    let basic = match (front, back) {
        (Printed::Default, Printed::Default) => return None,
        (Printed::Default | Printed::Indexed(_), Printed::Default | Printed::Indexed(_)) => {
            theme.program.front(index(front), index(back))
        }
        _ => None,
    };
    basic.or_else(|| exact(front))
}

fn back(back: Printed, theme: &Theme) -> Option<Color> {
    let basic = index(back).and_then(|index| theme.program.back(index));
    basic.or_else(|| exact(back))
}

fn index(color: Printed) -> Option<u8> {
    match color {
        Printed::Indexed(index) => Some(index),
        _ => None,
    }
}

fn exact(color: Printed) -> Option<Color> {
    match color {
        Printed::Default => None,
        Printed::Indexed(index) => Some(Color::Indexed(index)),
        Printed::Rgb(red, green, blue) => Some(Color::Rgb(red, green, blue)),
    }
}

use std::ops::Range;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;

use crate::theme::Theme;

/// A cursor in a list that may be much longer than the screen.
#[derive(Debug, Default)]
pub struct List {
    pub selected: usize,
    offset: usize,
    height: usize,
    is_jumping: bool,
}

#[derive(Clone, Copy)]
pub struct ListLook {
    pub selected: Style,
    pub scroll: Style,
}

impl ListLook {
    pub fn new(theme: &Theme, is_focused: bool) -> Self {
        Self {
            selected: if is_focused {
                theme.selected
            } else {
                theme.remembered
            },
            scroll: theme.faint,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

impl Step {
    pub fn from_key(key: &KeyEvent) -> Option<Self> {
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        Some(match key.code {
            KeyCode::Char('d') if is_control => Self::PageDown,
            KeyCode::Char('u') if is_control => Self::PageUp,
            _ if is_control => return None,
            KeyCode::Up | KeyCode::Char('k') => Self::Up,
            KeyCode::Down | KeyCode::Char('j') => Self::Down,
            KeyCode::PageUp => Self::PageUp,
            KeyCode::PageDown => Self::PageDown,
            KeyCode::Home | KeyCode::Char('g') => Self::Top,
            KeyCode::End | KeyCode::Char('G') => Self::Bottom,
            _ => return None,
        })
    }
}

impl List {
    pub fn step(&mut self, step: Step, length: usize) {
        let page = (self.height / 2).max(1);
        self.selected = match step {
            Step::Up => self.selected.saturating_sub(1),
            Step::Down => self.selected + 1,
            Step::PageUp => self.selected.saturating_sub(page),
            Step::PageDown => self.selected + page,
            Step::Top => 0,
            Step::Bottom => length,
        };
        self.clamp(length);
    }

    /// Goes far, and shows some rows above so the place is easy to read.
    pub fn jump(&mut self, index: usize) {
        self.selected = index;
        self.is_jumping = true;
    }

    /// The row on screen that is selected, if it is visible.
    pub fn selected_row(&self) -> Option<u16> {
        let row = self.selected.checked_sub(self.offset)?;
        u16::try_from(row).ok().filter(|_| row < self.height)
    }

    /// Moves to the closest row that is more than a title.
    pub fn leave_titles(
        &mut self,
        length: usize,
        is_going_up: bool,
        is_title: impl Fn(usize) -> bool,
    ) {
        let at = self.selected;
        let up = || (0..=at).rev().find(|row| *row < length && !is_title(*row));
        let down = || (at..length).find(|row| !is_title(*row));
        let found = if is_going_up {
            up().or_else(down)
        } else {
            down().or_else(up)
        };
        self.selected = found.unwrap_or(0);
    }

    pub fn clamp(&mut self, length: usize) {
        self.selected = self.selected.min(length.saturating_sub(1));
    }

    /// Draws only the rows that fit, so length doesn't matter for speed.
    pub fn draw<'a>(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        length: usize,
        look: ListLook,
        row: impl Fn(usize, u16) -> Line<'a>,
    ) {
        // The last column belongs to the scroll mark.
        let width = area.width.saturating_sub(1);
        for (y, index) in (area.y..).zip(self.window(length, area.height)) {
            let line = Rect {
                y,
                height: 1,
                ..area
            };
            let content = row(index, width);
            frame.buffer_mut().set_style(line, content.style);
            frame.render_widget(content, Rect { width, ..line });
            if index == self.selected {
                frame.buffer_mut().set_style(line, look.selected);
            }
        }
        self.draw_scroll_mark(frame, area, length, look.scroll);
    }

    fn draw_scroll_mark(&self, frame: &mut Frame, area: Rect, length: usize, style: Style) {
        if length <= self.height || self.height == 0 || area.width < 2 {
            return;
        }
        let size = (self.height * self.height / length).max(1);
        let travel = self.height - size;
        let start = self.offset * travel / (length - self.height);
        for y in (area.y..area.bottom()).skip(start).take(size) {
            frame.buffer_mut()[(area.right() - 1, y)]
                .set_symbol("▐")
                .set_style(style);
        }
    }

    fn window(&mut self, length: usize, height: u16) -> Range<usize> {
        self.height = usize::from(height);
        self.clamp(length);
        let last_offset = length.saturating_sub(self.height);
        let lowest = (self.selected + 1).saturating_sub(self.height);
        let is_visible = (self.offset..self.offset + self.height).contains(&self.selected);
        if self.is_jumping && self.height > 0 {
            self.is_jumping = false;
            if !is_visible || self.offset == 0 {
                self.offset = self.selected.saturating_sub(self.height / 3);
            }
        }
        self.offset = self.offset.clamp(lowest, self.selected.max(lowest));
        self.offset = self.offset.min(last_offset);
        self.offset..(self.offset + self.height).min(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_follows_the_cursor() {
        let mut list = List::default();
        assert_eq!(list.window(100, 10), 0..10);
        list.step(Step::Bottom, 100);
        assert_eq!((list.selected, list.window(100, 10)), (99, 90..100));
        list.step(Step::Up, 100);
        assert_eq!(list.window(100, 10), 90..100);
        list.step(Step::PageUp, 100);
        list.step(Step::PageUp, 100);
        assert_eq!((list.selected, list.window(100, 10)), (88, 88..98));
    }

    #[test]
    fn a_shrinking_list_keeps_the_cursor_inside() {
        let mut list = List::default();
        list.step(Step::Bottom, 100);
        list.window(100, 10);
        assert_eq!((list.window(3, 10), list.selected), (0..3, 2));
        assert_eq!((list.window(0, 10), list.selected), (0..0, 0));
        assert_eq!(list.window(5, 0).len(), 0);
    }
}

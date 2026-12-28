use std::ops::Range;
use std::path::{Path, PathBuf};

use knockon_protocol::Location;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::{List, ListLook, Step, note, padded};
use crate::code::{Kind, Source};
use crate::effect::Effect;
use crate::text::{follow, next_tab_stop, printable};
use crate::theme::Theme;
use crate::work::Look;

const SIDE_STEP: usize = 8;

/// Shows a file with a cursor that stands on names. It never changes the file.
#[derive(Debug, Default)]
pub struct Viewer {
    file: Option<PathBuf>,
    source: Option<Result<Source, String>>,
    list: List,
    /// The byte in the line where the cursor wants to be.
    byte: usize,
    shift: usize,
    target: Option<Target>,
}

/// The place that the file was opened at.
#[derive(Clone, Copy, Debug)]
struct Target {
    line: u32,
    column: u32,
    /// Where an error ends, to underline it.
    end: Option<(u32, u32)>,
}

impl Target {
    fn is_name(self) -> bool {
        self.end.is_none() && (self.line, self.column) != (1, 1)
    }
}

impl Viewer {
    /// Goes to a place, and reads the file unless it is already open.
    pub fn open(&mut self, place: &Location, end: Option<(u32, u32)>) -> Vec<Effect> {
        self.target = Some(Target {
            line: place.line,
            column: place.column,
            end,
        });
        if self.file.as_ref() == Some(&place.file) {
            self.go_to_target();
            return Vec::new();
        }
        *self = Self {
            file: Some(place.file.clone()),
            target: self.target,
            ..Self::default()
        };
        self.reload()
    }

    pub fn reload(&self) -> Vec<Effect> {
        let file = self.file.iter().cloned();
        file.map(|file| Effect::Look(Look::Source(file))).collect()
    }

    /// Goes along with a file or folder that was moved.
    pub fn follow(&mut self, from: &Path, to: &Path) {
        if let Some(file) = &mut self.file {
            follow(file, from, to);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Takes a file that was read. Returns false when it is another one.
    pub fn show(&mut self, file: &Path, source: &mut Option<Result<Source, String>>) -> bool {
        if self.file.as_deref() != Some(file) {
            return false;
        }
        let is_first = self.source.is_none();
        self.source = source.take();
        if is_first {
            self.go_to_target();
        }
        self.list.clamp(self.len());
        true
    }

    pub fn press(&mut self, key: &KeyEvent) {
        if let Some(step) = Step::from_key(key) {
            return self.list.step(step, self.len());
        }
        match key.code {
            KeyCode::Right | KeyCode::Char('l' | 'w') => self.next_name(),
            KeyCode::Left | KeyCode::Char('h') => self.previous_name(),
            KeyCode::Char('L') => self.shift += SIDE_STEP,
            KeyCode::Char('H') => self.shift = self.shift.saturating_sub(SIDE_STEP),
            _ => {}
        }
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The line under the cursor, counted from 1.
    pub fn line(&self) -> u32 {
        u32::try_from(self.list.selected + 1).unwrap_or(1)
    }

    /// The name under the cursor and where it is.
    pub fn name(&self) -> Option<(&str, Location)> {
        let source = self.source()?;
        let line = self.list.selected;
        let range = self.name_range()?;
        let location = Location {
            file: self.file.clone()?,
            line: self.line(),
            column: source.column(line, range.start),
        };
        Some((&source.text(line)[range], location))
    }

    fn source(&self) -> Option<&Source> {
        self.source.as_ref()?.as_ref().ok()
    }

    fn len(&self) -> usize {
        self.source().map_or(0, Source::len)
    }

    // The nearest name to where the cursor wants to be, so moving down keeps the column.
    fn name_range(&self) -> Option<Range<usize>> {
        let names = self.source()?.names(self.list.selected);
        let distance = |range: &Range<usize>| {
            if range.contains(&self.byte) {
                return 0;
            }
            range
                .start
                .abs_diff(self.byte)
                .min(range.end.abs_diff(self.byte))
                + 1
        };
        names.map(|name| name.range.clone()).min_by_key(distance)
    }

    fn next_name(&mut self) {
        let (line, after) = (self.list.selected, self.name_range().map(|range| range.end));
        let Some(source) = self.source() else { return };
        let found = (line..source.len()).find_map(|at| {
            let from = if at == line { after.unwrap_or(0) } else { 0 };
            let mut names = source.names(at);
            let name = names.find(|name| name.range.start >= from)?;
            Some((at, name.range.start))
        });
        self.stand_on(found);
    }

    fn previous_name(&mut self) {
        let (line, before) = (
            self.list.selected,
            self.name_range().map(|range| range.start),
        );
        let Some(source) = self.source() else { return };
        let found = (0..=line).rev().find_map(|at| {
            let to = if at == line {
                before.unwrap_or(0)
            } else {
                usize::MAX
            };
            let mut names = source.names(at).rev();
            let name = names.find(|name| name.range.start < to)?;
            Some((at, name.range.start))
        });
        self.stand_on(found);
    }

    fn stand_on(&mut self, place: Option<(usize, usize)>) {
        if let Some((line, byte)) = place {
            self.list.selected = line;
            self.byte = byte;
        }
    }

    fn go_to_target(&mut self) {
        let (Some(target), Some(source)) = (self.target, self.source()) else {
            return;
        };
        let line = (target.line as usize).saturating_sub(1);
        self.byte = source.byte(line, target.column);
        self.shift = 0;
        self.list.jump(line);
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, is_focused: bool, theme: &Theme) {
        let source = match &self.source {
            None => return,
            Some(Err(problem)) => {
                let problem = Line::styled(printable(problem.as_bytes()), theme.bad);
                return frame.render_widget(problem, padded(area));
            }
            Some(Ok(source)) if source.len() == 0 => {
                return note(frame, padded(area), "This file is empty", theme);
            }
            Some(Ok(source)) => source,
        };
        let digits = source.len().to_string().len();
        let gutter = digits + 3;
        let room = usize::from(area.width).saturating_sub(gutter + 1);
        let name = self.name_range().filter(|name| {
            // A preview marks only the name that it was opened for.
            is_focused || (name.start == self.byte && self.target.is_some_and(Target::is_name))
        });
        let target = self.target.filter(|_| !is_focused);
        let error_here =
            target.and_then(|target| underlined(source, self.list.selected, target, target.end?));
        if let Some(name) = name.as_ref().or(error_here.as_ref()) {
            // A name far to the right scrolls into view.
            let text = source.text(self.list.selected);
            let start = width_of(&text[..name.start]);
            let end = start + width_of(&text[name.clone()]).min(room);
            if end > self.shift + room {
                self.shift = end - room;
            } else if start < self.shift {
                self.shift = start;
            }
        }
        let error = self.target.and_then(|target| Some((target, target.end?)));
        let (shift, selected) = (self.shift, self.list.selected);
        let look = ListLook {
            selected: if is_focused {
                theme.selected
            } else {
                theme.remembered
            },
            scroll: theme.faint,
        };
        let draw = |index: usize, _| {
            let number = Span::styled(format!(" {:>digits$}  ", index + 1), theme.faint);
            let mut marks: Vec<(Range<usize>, Style)> = Vec::new();
            if let Some((start, end)) = error {
                marks.extend(
                    underlined(source, index, start, end)
                        .map(|range| (range, theme.bad.add_modifier(Modifier::UNDERLINED))),
                );
            }
            if index == selected {
                marks.extend(name.clone().map(|range| (range, theme.name)));
            }
            let mut spans = vec![number];
            spans.extend(draw_code(source, index, &marks, shift, room, theme));
            Line::from(spans)
        };
        self.list.draw(frame, area, source.len(), look, draw);
        if let Some(name) = name
            && let Some(y) = self.list.selected_row()
        {
            // The row's own shade was painted over the name.
            let text = source.text(selected);
            let start = gutter + width_of(&text[..name.start]).saturating_sub(shift);
            let width = width_of(&text[name]).min(room);
            let x = area.x + u16::try_from(start).unwrap_or(u16::MAX);
            let area = Rect {
                x,
                y: area.y + y,
                width: u16::try_from(width).unwrap_or(0),
                height: 1,
            };
            let area = area.intersection(frame.area());
            frame.buffer_mut().set_style(area, theme.name);
        }
    }
}

fn underlined(
    source: &Source,
    index: usize,
    start: Target,
    end: (u32, u32),
) -> Option<Range<usize>> {
    let line = u32::try_from(index + 1).ok()?;
    if line < start.line || line > end.0 {
        return None;
    }
    let from = if line == start.line {
        source.byte(index, start.column)
    } else {
        0
    };
    let to = if line == end.0 {
        source.byte(index, end.1)
    } else {
        source.text(index).len()
    };
    (from < to).then_some(from..to)
}

fn width_of(text: &str) -> usize {
    let mut column = 0;
    for letter in text.chars() {
        column += match letter {
            '\t' => next_tab_stop(column) - column,
            _ => Span::raw(letter.to_string()).width(),
        };
    }
    column
}

/// One line in colour. Only the part that is visible is built.
fn draw_code(
    source: &Source,
    index: usize,
    marks: &[(Range<usize>, Style)],
    shift: usize,
    room: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut tokens = source.tokens(index).iter().peekable();
    let mut column = 0;
    let (mut text, mut style) = (String::new(), Style::new());
    for (byte, letter) in source.text(index).char_indices() {
        if column >= shift + room {
            break;
        }
        while tokens.next_if(|token| token.range.end <= byte).is_some() {}
        let token = tokens.peek().filter(|token| token.range.contains(&byte));
        let mut wanted = token.map_or(theme.code_punctuation, |token| style_of(token.kind, theme));
        for (range, mark) in marks {
            if range.contains(&byte) {
                wanted = wanted.patch(*mark);
            }
        }
        if wanted != style {
            spans.push(Span::styled(std::mem::take(&mut text), style));
            style = wanted;
        }
        if letter == '\t' {
            let end = next_tab_stop(column);
            text.extend((column..end).filter(|at| *at >= shift).map(|_| ' '));
            column = end;
            continue;
        }
        if column >= shift {
            text.push(if letter.is_control() { '·' } else { letter });
        }
        column += Span::raw(letter.to_string()).width();
    }
    spans.push(Span::styled(text, style));
    spans
}

fn style_of(kind: Kind, theme: &Theme) -> Style {
    match kind {
        Kind::Keyword => theme.code_keyword,
        Kind::Name => Style::new(),
        Kind::Type => theme.code_type,
        Kind::Text | Kind::Number => theme.code_text,
        Kind::Comment => theme.muted,
    }
}

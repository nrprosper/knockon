use knockon_protocol::{NewParameter, Query, Signature};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use crate::effect::Effect;
use crate::text::printable;
use crate::theme::Theme;
use crate::widgets::{Input, List, ListLook, Step, fill, note, padded, row};

/// Where the text of a parameter starts in its row.
const TEXT_COLUMN: u16 = 4;
const CALLS_PASS: &str = "   calls pass ";

/// The parameters of a function, to add, remove, reorder and reword them.
#[derive(Debug)]
pub struct SignaturePage {
    signature: Signature,
    rows: Vec<Parameter>,
    list: List,
    typing: Option<(Field, Input)>,
}

#[derive(Clone, Debug)]
struct Parameter {
    /// Its place in the old list. Nothing for a new one.
    from: Option<u32>,
    text: String,
    /// What existing calls pass for a new one.
    argument: String,
    is_removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Text,
    Argument,
}

impl SignaturePage {
    pub fn new(signature: Signature) -> Self {
        let rows = signature.parameters.iter().zip(0..);
        let rows = rows.map(|(text, index)| Parameter {
            from: Some(index),
            text: text.clone(),
            argument: String::new(),
            is_removed: false,
        });
        Self {
            rows: rows.collect(),
            signature,
            list: List::default(),
            typing: None,
        }
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    pub fn paste(&mut self, text: &str) {
        if let Some((_, input)) = &mut self.typing {
            input.insert(text);
        }
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.typing {
            Some((Field::Text, _)) => vec![("enter", "done"), ("esc", "cancel")],
            Some((Field::Argument, _)) => {
                vec![("enter", "done, or leave it empty"), ("esc", "cancel")]
            }
            None => vec![
                ("p", "preview"),
                ("enter", "edit"),
                ("a", "add"),
                ("d", "remove"),
                ("J K", "reorder"),
                ("esc", "back"),
            ],
        }
    }

    /// Returns `None` when the page should close.
    pub fn press(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        if self.typing.is_some() {
            self.press_while_typing(key);
            return Some(Vec::new());
        }
        let at = self.list.selected;
        match key.code {
            KeyCode::Esc => return None,
            KeyCode::Char('p') => return Some(vec![self.preview()]),
            KeyCode::Char('a') => self.add(),
            KeyCode::Enter if at < self.rows.len() => self.start_typing(Field::Text),
            KeyCode::Char('d') if key.modifiers.is_empty() => self.remove(),
            KeyCode::Char('J') if at + 1 < self.rows.len() => {
                self.rows.swap(at, at + 1);
                self.list.selected += 1;
            }
            KeyCode::Char('K') if at > 0 && at < self.rows.len() => {
                self.rows.swap(at, at - 1);
                self.list.selected -= 1;
            }
            _ => {
                if let Some(step) = Step::from_key(key) {
                    self.list.step(step, self.rows.len());
                }
            }
        }
        Some(Vec::new())
    }

    fn preview(&self) -> Effect {
        let kept = self.rows.iter().filter(|row| !row.is_removed);
        let parameters = kept.map(|row| NewParameter {
            from: row.from,
            text: row.text.clone(),
            argument: (!row.argument.is_empty()).then(|| row.argument.clone()),
        });
        let place = &self.signature.location;
        let query = Query::ChangeSignature {
            file: place.file.clone(),
            line: place.line,
            column: place.column,
            parameters: parameters.collect(),
        };
        let title = format!("Change the parameters of {}", self.signature.name);
        Effect::Preview(title, query)
    }

    fn add(&mut self) {
        let at = (self.list.selected + 1).min(self.rows.len());
        let new = Parameter {
            from: None,
            text: String::new(),
            argument: String::new(),
            is_removed: false,
        };
        self.rows.insert(at, new);
        self.list.selected = at;
        self.start_typing(Field::Text);
    }

    // An old one stays visible, so that it can come back.
    fn remove(&mut self) {
        let at = self.list.selected;
        match self.rows.get_mut(at) {
            Some(row) if row.from.is_some() => row.is_removed = !row.is_removed,
            Some(_) => {
                self.rows.remove(at);
                self.list.clamp(self.rows.len());
            }
            None => {}
        }
    }

    fn start_typing(&mut self, field: Field) {
        let Some(row) = self.rows.get(self.list.selected) else {
            return;
        };
        let mut input = Input::default();
        input.insert(match field {
            Field::Text => &row.text,
            Field::Argument => &row.argument,
        });
        self.typing = Some((field, input));
    }

    fn press_while_typing(&mut self, key: &KeyEvent) {
        let Some((field, input)) = &mut self.typing else {
            return;
        };
        let field = *field;
        if !matches!(key.code, KeyCode::Enter | KeyCode::Esc) {
            return input.press(key);
        }
        let text = input.text().trim().to_owned();
        self.typing = None;
        let at = self.list.selected;
        let is_new = self.rows[at].from.is_none();
        if key.code == KeyCode::Enter {
            match field {
                Field::Text if text.is_empty() => {}
                Field::Text => {
                    self.rows[at].text = text;
                    if is_new {
                        self.start_typing(Field::Argument);
                    }
                }
                Field::Argument => self.rows[at].argument = text,
            }
        }
        // Nothing was typed for a new one.
        if self.rows[at].text.is_empty() {
            self.rows.remove(at);
            self.list.selected = at.saturating_sub(1);
        }
    }

    fn whole(&self) -> String {
        let kept = self.rows.iter().filter(|row| !row.is_removed);
        let texts: Vec<_> = kept.map(|row| one_line(&row.text)).collect();
        format!("{}({})", self.signature.name, texts.join(", "))
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let [title, body, info] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(area);
        fill(frame, area, theme.base);
        fill(frame, title, theme.bar);
        fill(frame, info, theme.side);
        let name = format!("Parameters of {}", self.signature.name);
        frame.render_widget(Line::styled(name, theme.strong), padded(title));
        let whole = vec![Span::styled(self.whole(), theme.muted)];
        let info = padded(info);
        frame.render_widget(row(whole, Vec::new(), info.width), info);
        if self.rows.is_empty() {
            return note(frame, padded(body), "None yet. Press a to add one", theme);
        }
        let (rows, typing, selected) = (&self.rows, &self.typing, self.list.selected);
        let look = ListLook::new(theme, true);
        self.list
            .draw(frame, body, rows.len(), look, |index, width| {
                let typing = typing.as_ref().filter(|_| index == selected);
                draw_parameter(&rows[index], typing, width, theme)
            });
        self.draw_cursor(frame, body);
    }

    fn draw_cursor(&self, frame: &mut Frame, body: Rect) {
        let (Some((field, input)), Some(y)) = (&self.typing, self.list.selected_row()) else {
            return;
        };
        let width = |text: &str| Span::raw(text).width();
        let before = match field {
            Field::Text => 0,
            Field::Argument => {
                let text = &self.rows[self.list.selected].text;
                width(&one_line(text)) + width(CALLS_PASS)
            }
        };
        let column = before + width(&input.before_cursor());
        let x = usize::from(body.x + TEXT_COLUMN) + column;
        let x = u16::try_from(x).unwrap_or(u16::MAX);
        let x = x.min(body.right().saturating_sub(1));
        frame.set_cursor_position((x, body.y + y));
    }
}

fn one_line(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    printable(words.join(" ").as_bytes())
}

fn draw_parameter(
    parameter: &Parameter,
    typing: Option<&(Field, Input)>,
    width: u16,
    theme: &Theme,
) -> Line<'static> {
    let (mark, style) = match (parameter.is_removed, parameter.from) {
        (true, _) => ("  - ", theme.bad),
        (_, None) => ("  + ", theme.good),
        _ => ("    ", theme.muted),
    };
    let mut left = vec![Span::styled(mark, style)];
    let typed = |wanted: Field| {
        let input = typing.filter(|(field, _)| *field == wanted);
        input.map(|(_, input)| input.text())
    };
    let text = typed(Field::Text).unwrap_or_else(|| one_line(&parameter.text));
    let argument = typed(Field::Argument);
    if parameter.is_removed {
        left.push(Span::styled(text, theme.muted));
        return row(left, vec![Span::styled("removed ", theme.bad)], width);
    }
    left.push(Span::raw(text));
    if argument.is_some() || !parameter.argument.is_empty() {
        let argument = argument.unwrap_or_else(|| one_line(&parameter.argument));
        left.push(Span::styled(CALLS_PASS, theme.muted));
        left.push(Span::raw(argument));
    }
    row(left, Vec::new(), width)
}

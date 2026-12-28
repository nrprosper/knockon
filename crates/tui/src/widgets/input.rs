use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// One line of text being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    letters: Vec<char>,
    cursor: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        let letters: Vec<_> = text.chars().collect();
        Self {
            cursor: letters.len(),
            letters,
        }
    }

    pub fn text(&self) -> String {
        self.letters.iter().collect()
    }

    pub fn before_cursor(&self) -> String {
        self.letters[..self.cursor].iter().collect()
    }

    pub fn insert(&mut self, text: &str) {
        for letter in text.trim_end().chars() {
            let letter = if letter.is_control() { ' ' } else { letter };
            self.letters.insert(self.cursor, letter);
            self.cursor += 1;
        }
    }

    pub fn press(&mut self, key: &KeyEvent) {
        // Alt with a letter is a shortcut of some other program, not text.
        if key.modifiers.contains(KeyModifiers::ALT) {
            return;
        }
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if is_control => drop(self.letters.drain(..self.cursor)),
            KeyCode::Char('w') if is_control => {
                let start = self.word_start();
                self.letters.drain(start..self.cursor);
                self.cursor = start;
                return;
            }
            KeyCode::Char('a') if is_control => self.cursor = 0,
            KeyCode::Char('e') if is_control => self.cursor = self.letters.len(),
            KeyCode::Char(letter) if !is_control => {
                self.letters.insert(self.cursor, letter);
                self.cursor += 1;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.letters.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.letters.len() => {
                self.letters.remove(self.cursor);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.letters.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.letters.len(),
            _ => {}
        }
        if is_control && key.code == KeyCode::Char('u') {
            self.cursor = 0;
        }
    }

    fn word_start(&self) -> usize {
        let before = &self.letters[..self.cursor];
        let end = before
            .iter()
            .rposition(|letter| *letter != ' ')
            .unwrap_or(0);
        before[..end]
            .iter()
            .rposition(|letter| *letter == ' ')
            .map_or(0, |space| space + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_in_the_middle() {
        let mut input = Input::new("fix usérs");
        for code in [KeyCode::Left, KeyCode::Left, KeyCode::Backspace] {
            input.press(&KeyEvent::from(code));
        }
        input.press(&KeyEvent::from(KeyCode::Char('e')));
        assert_eq!(
            (input.text(), input.before_cursor()),
            ("fix users".into(), "fix use".into())
        );
    }

    #[test]
    fn deletes_words_and_lines() {
        let control = |letter| KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL);
        let mut input = Input::new("one two  ");
        input.press(&control('w'));
        assert_eq!(input.text(), "one ");
        input.press(&control('u'));
        assert_eq!(
            (input.text(), input.before_cursor()),
            (String::new(), String::new())
        );
        input.press(&control('w'));
        input.press(&KeyEvent::from(KeyCode::Backspace));
    }

    #[test]
    fn pasted_line_breaks_stay_on_one_line() {
        let mut input = Input::default();
        input.insert("one\ntwo\n");
        assert_eq!(input.text(), "one two");
    }
}

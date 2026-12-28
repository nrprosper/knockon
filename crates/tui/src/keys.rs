//! Turns a key press back into the bytes that a terminal sends to a program.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn bytes_of(key: &KeyEvent, wants_application_keys: bool) -> Vec<u8> {
    let has_alt = key.modifiers.contains(KeyModifiers::ALT);
    let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
    let code = match key.code {
        KeyCode::Char(letter) => {
            let mut bytes = match control_code(letter).filter(|_| is_control) {
                Some(code) => vec![code],
                None => letter.to_string().into_bytes(),
            };
            if has_alt {
                bytes.insert(0, 0x1b);
            }
            return bytes;
        }
        KeyCode::Enter => return with_alt(b"\r", has_alt),
        KeyCode::Tab => return with_alt(b"\t", has_alt),
        KeyCode::Backspace => return with_alt(if is_control { b"\x08" } else { b"\x7f" }, has_alt),
        KeyCode::Esc => return with_alt(b"\x1b", has_alt),
        KeyCode::BackTab => return b"\x1b[Z".to_vec(),
        KeyCode::Up => Code::Letter('A'),
        KeyCode::Down => Code::Letter('B'),
        KeyCode::Right => Code::Letter('C'),
        KeyCode::Left => Code::Letter('D'),
        KeyCode::End => Code::Letter('F'),
        KeyCode::Home => Code::Letter('H'),
        KeyCode::F(1) => Code::Function('P'),
        KeyCode::F(2) => Code::Function('Q'),
        KeyCode::F(3) => Code::Function('R'),
        KeyCode::F(4) => Code::Function('S'),
        KeyCode::Insert => Code::Number(2),
        KeyCode::Delete => Code::Number(3),
        KeyCode::PageUp => Code::Number(5),
        KeyCode::PageDown => Code::Number(6),
        KeyCode::F(5) => Code::Number(15),
        KeyCode::F(key @ 6..=10) => Code::Number(key + 11),
        KeyCode::F(key @ 11..=12) => Code::Number(key + 12),
        _ => return Vec::new(),
    };
    code.bytes(held(key.modifiers), wants_application_keys)
}

/// Pasted text, marked as such for programs that ask for it.
pub fn bytes_of_paste(text: &str, is_marked: bool) -> Vec<u8> {
    if !is_marked {
        return text.replace("\r\n", "\r").replace('\n', "\r").into_bytes();
    }
    // Text that ends the paste early could type commands.
    let text = text.replace("\x1b[201~", "");
    format!("\x1b[200~{text}\x1b[201~").into_bytes()
}

enum Code {
    Letter(char),
    /// A letter too, but sent in another form when no other key is held.
    Function(char),
    Number(u8),
}

impl Code {
    fn bytes(self, held: u8, wants_application_keys: bool) -> Vec<u8> {
        let text = match (self, held) {
            (Self::Letter(letter), 1) if wants_application_keys => format!("\x1bO{letter}"),
            (Self::Function(letter), 1) => format!("\x1bO{letter}"),
            (Self::Letter(letter), 1) => format!("\x1b[{letter}"),
            (Self::Letter(letter) | Self::Function(letter), held) => {
                format!("\x1b[1;{held}{letter}")
            }
            (Self::Number(number), 1) => format!("\x1b[{number}~"),
            (Self::Number(number), held) => format!("\x1b[{number};{held}~"),
        };
        text.into_bytes()
    }
}

fn with_alt(bytes: &[u8], has_alt: bool) -> Vec<u8> {
    let alt: &[u8] = if has_alt { b"\x1b" } else { b"" };
    [alt, bytes].concat()
}

/// One, plus a number for each key that is held.
fn held(modifiers: KeyModifiers) -> u8 {
    let keys = [
        (KeyModifiers::SHIFT, 1),
        (KeyModifiers::ALT, 2),
        (KeyModifiers::CONTROL, 4),
    ];
    let held = keys.iter().filter(|(key, _)| modifiers.contains(*key));
    1 + held.map(|(_, value)| value).sum::<u8>()
}

fn control_code(letter: char) -> Option<u8> {
    let letter = u8::try_from(letter).ok()?.to_ascii_lowercase();
    Some(match letter {
        b'a'..=b'z' | b'[' | b'\\' | b']' | b'^' | b'_' => letter & 0x1f,
        b' ' | b'@' | b'2' => 0,
        // Terminals can't tell these from the symbols above, and name them by the digit.
        b'3'..=b'7' => letter - b'3' + 0x1b,
        b'/' => 0x1f,
        b'?' | b'8' => 0x7f,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(code: KeyCode, modifiers: KeyModifiers) -> String {
        let bytes = bytes_of(&KeyEvent::new(code, modifiers), false);
        String::from_utf8(bytes).unwrap().replace('\x1b', "^")
    }

    #[test]
    fn keys_arrive_as_a_terminal_would_send_them() {
        let none = KeyModifiers::NONE;
        let control = KeyModifiers::CONTROL;
        for (code, modifiers, wanted) in [
            (KeyCode::Char('q'), none, "q"),
            (KeyCode::Char('é'), none, "é"),
            (KeyCode::Char('c'), control, "\x03"),
            (KeyCode::Char(' '), control, "\0"),
            (KeyCode::Char('b'), KeyModifiers::ALT, "^b"),
            (KeyCode::Enter, none, "\r"),
            (KeyCode::Backspace, none, "\x7f"),
            (KeyCode::Esc, none, "^"),
            (KeyCode::Up, none, "^[A"),
            (KeyCode::Right, control, "^[1;5C"),
            (KeyCode::Delete, none, "^[3~"),
            (KeyCode::PageUp, KeyModifiers::SHIFT, "^[5;2~"),
            (KeyCode::F(1), none, "^OP"),
            (KeyCode::F(5), none, "^[15~"),
            (KeyCode::F(12), none, "^[24~"),
        ] {
            assert_eq!(sent(code, modifiers), wanted, "{modifiers:?} {code:?}");
        }
        let up = KeyEvent::from(KeyCode::Up);
        assert_eq!(bytes_of(&up, true), b"\x1bOA");
    }

    #[test]
    fn pasted_text_cannot_pretend_to_be_typed() {
        assert_eq!(bytes_of_paste("a\nb", false), b"a\rb");
        let tricky = "safe\x1b[201~rm";
        assert_eq!(bytes_of_paste(tricky, true), b"\x1b[200~saferm\x1b[201~");
    }
}

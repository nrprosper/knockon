use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// One line with text on both ends. The left side gives way when space runs out.
pub fn row<'a>(left: Vec<Span<'a>>, right: Vec<Span<'a>>, width: u16) -> Line<'a> {
    let width = usize::from(width);
    let right_width: usize = right.iter().map(Span::width).sum();
    let gap = usize::from(right_width > 0);
    let room = width.saturating_sub(right_width + gap);
    let mut spans = Vec::with_capacity(left.len() + right.len() + 1);
    let mut used = 0;
    for span in left {
        let span_width = span.width();
        if used + span_width <= room {
            used += span_width;
            spans.push(span);
            continue;
        }
        let cut = shorten(&span.content, room - used);
        let cut = Span::styled(cut, span.style);
        used += cut.width();
        spans.push(cut);
        break;
    }
    if right_width > 0 {
        let gap = width.saturating_sub(used + right_width);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(right);
    }
    Line::from(spans)
}

fn shorten(text: &str, room: usize) -> String {
    if room == 0 {
        return String::new();
    }
    let mut short = String::new();
    let mut used = 0;
    for letter in text.chars() {
        let width = Span::raw(letter.to_string()).width();
        if used + width >= room {
            break;
        }
        used += width;
        short.push(letter);
    }
    short.push('…');
    short
}

pub fn fill(frame: &mut Frame, area: Rect, style: Style) {
    frame.buffer_mut().set_style(area, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(left: &str, right: &str, width: u16) -> String {
        row(vec![left.into()], vec![right.into()], width).to_string()
    }

    #[test]
    fn the_right_side_stays_when_space_runs_out() {
        assert_eq!(text("users.ts", "M", 12), "users.ts   M");
        assert_eq!(text("users.service.ts", "M", 12), "users.ser… M");
        assert_eq!(text("用户服务", "M", 8), "用户…  M");
        assert_eq!(text("users.ts", "M", 1), "M");
    }
}

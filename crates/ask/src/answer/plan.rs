use knockon_protocol::{ImpactPage, Plan};

use super::impact::{breaks, write_breaks, write_limits};
use crate::text::{Text, count};

pub fn write(text: &mut Text, plan: &Plan, impact: &ImpactPage) {
    let files = count(plan.files as usize, "file");
    text.line(format!(
        "{}, in {files}. Nothing is written yet",
        plan.title
    ));
    match breaks(impact) {
        0 => text.line("It would break nothing"),
        breaks => text.line(format!("It would break {}", count(breaks, "thing"))),
    }
    write_breaks(text, impact);
    write_limits(text, impact);
    if !plan.notes.is_empty() {
        text.title("Look at these yourself");
        text.list(&plan.notes, |text, note| {
            let place = text.place(&note.location);
            text.line(format!("  {place}  {}", note.text));
        });
    }
    text.title("Edits");
    let lines: Vec<_> = plan.patch.lines().collect();
    text.list(&lines, |text, line| text.line(line));
}

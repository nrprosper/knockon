//! Turns edits into lines, the way Git shows them.

use std::fmt::Write;
use std::ops::Range;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::draft::Edits;
use crate::text::{Text, number};

const CONTEXT: u32 = 3;

/// Lines that take the place of others. Both count from 1, and either can be empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub old: Range<u32>,
    pub new: Range<u32>,
}

/// The text of a range after the edits inside it.
pub fn edited(text: &str, range: Range<usize>, edits: &Edits) -> String {
    let mut result = String::new();
    let mut at = range.start;
    for ((start, end), new) in edits.range((range.start, 0)..) {
        if *end > range.end {
            break;
        }
        result += &text[at..*start];
        result += new;
        at = *end;
    }
    result + &text[at..range.end]
}

/// The lines that edits touch. Edits on the same or the next line belong together.
pub fn changed_lines(text: &Text, edits: &Edits) -> Vec<Lines> {
    let mut found: Vec<Lines> = Vec::new();
    let mut shift = 0_i64;
    for ((start, end), new) in edits {
        let old = number(text.line(*start))..number(text.line(*end)) + 1;
        let removed = i64::from(old.end - old.start) - 1;
        let added = i64::try_from(new.matches('\n').count()).unwrap_or(0);
        let place = |line: u32, shift: i64| u32::try_from(i64::from(line) + shift).unwrap_or(0);
        let new = place(old.start, shift)..place(old.end, shift + added - removed);
        shift += added - removed;
        match found.last_mut() {
            Some(last) if old.start <= last.old.end => {
                last.old.end = last.old.end.max(old.end);
                last.new.end = last.new.end.max(new.end);
            }
            _ => found.push(Lines { old, new }),
        }
    }
    found
}

/// Writes one file as a part of a patch.
pub fn write(patch: &mut String, paths: [&Path; 2], texts: [&str; 2], changed: &[Lines]) {
    let [from, to] = paths.map(Path::display);
    let _ = writeln!(patch, "diff --git a/{from} b/{to}");
    if paths[0] != paths[1] {
        let _ = writeln!(patch, "rename from {from}\nrename to {to}");
    }
    if changed.is_empty() {
        return;
    }
    let _ = writeln!(patch, "--- a/{from}\n+++ b/{to}");
    let [old, new] = texts.map(|text| text.split_inclusive('\n').collect::<Vec<_>>());
    let changed = trimmed(changed, &old, &new);
    let mut rest = changed.as_slice();
    while let Some(first) = rest.first() {
        let is_near =
            |pair: &[Lines]| pair[1].old.start.saturating_sub(pair[0].old.end) <= 2 * CONTEXT;
        let together = 1 + rest.windows(2).take_while(|pair| is_near(pair)).count();
        let (hunk, later) = rest.split_at(together);
        rest = later;
        let before = CONTEXT.min(first.old.start - 1);
        let last = &hunk[hunk.len() - 1];
        let after = CONTEXT.min((number(old.len()) + 1).saturating_sub(last.old.end));
        let (old_start, new_start) = (first.old.start - before, first.new.start - before);
        let old_count = last.old.end + after - old_start;
        let new_count = last.new.end + after - new_start;
        let start = |start: u32, count: u32| if count == 0 { start - 1 } else { start };
        let _ = writeln!(
            patch,
            "@@ -{},{old_count} +{},{new_count} @@",
            start(old_start, old_count),
            start(new_start, new_count),
        );
        let mut at = old_start;
        for Lines {
            old: was,
            new: becomes,
        } in hunk
        {
            put(patch, ' ', &old, at..was.start);
            put(patch, '-', &old, was.clone());
            put(patch, '+', &new, becomes.clone());
            at = was.end;
        }
        put(patch, ' ', &old, at..at + after);
    }
}

fn put(patch: &mut String, mark: char, text: &[&str], lines: Range<u32>) {
    for line in lines.filter_map(|line| text.get(line as usize - 1)) {
        patch.push(mark);
        patch.push_str(line);
        if !line.ends_with('\n') {
            patch.push_str("\n\\ No newline at end of file\n");
        }
    }
}

// An edit can touch a line without changing it, for example at a line break.
fn trimmed(changed: &[Lines], old: &[&str], new: &[&str]) -> Vec<Lines> {
    let is_same = |was: u32, is: u32| {
        let was = old.get(was as usize - 1);
        was.is_some() && was == new.get(is as usize - 1)
    };
    let trim = |lines: &Lines| {
        let mut lines = lines.clone();
        lines.old.end = lines.old.end.min(number(old.len()) + 1);
        lines.new.end = lines.new.end.min(number(new.len()) + 1);
        while !lines.old.is_empty()
            && !lines.new.is_empty()
            && is_same(lines.old.start, lines.new.start)
        {
            lines.old.start += 1;
            lines.new.start += 1;
        }
        while !lines.old.is_empty()
            && !lines.new.is_empty()
            && is_same(lines.old.end - 1, lines.new.end - 1)
        {
            lines.old.end -= 1;
            lines.new.end -= 1;
        }
        lines
    };
    let changed = changed.iter().map(trim);
    changed
        .filter(|lines| !lines.old.is_empty() || !lines.new.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(old: &str, edits: &[(&str, &str)]) -> String {
        let text = Text::new(old.to_owned());
        let edits = edits.iter().map(|(was, new)| {
            let start = old.find(was).unwrap();
            ((start, start + was.len()), (*new).to_owned())
        });
        let edits: Edits = edits.collect();
        let new = edited(old, 0..old.len(), &edits);
        let mut patch = String::new();
        let path = Path::new("a.ts");
        let lines = changed_lines(&text, &edits);
        write(&mut patch, [path, path], [old, &new], &lines);
        patch.split_once("+++ b/a.ts\n").unwrap().1.to_owned()
    }

    #[test]
    fn distant_edits_are_separate_hunks() {
        let old: String = (1..=20).map(|line| format!("line {line};\n")).collect();
        let shown = patch(&old, &[("line 2;", "two;"), ("line 15;", "x\ny;")]);
        let expected = "\
@@ -1,5 +1,5 @@
 line 1;
-line 2;
+two;
 line 3;
 line 4;
 line 5;
@@ -12,7 +12,8 @@
 line 12;
 line 13;
 line 14;
-line 15;
+x
+y;
 line 16;
 line 17;
 line 18;
";
        assert_eq!(shown, expected);
    }

    #[test]
    fn a_file_can_end_without_a_line_break() {
        let shown = patch("a;\nb;", &[("b", "c")]);
        let end = "\\ No newline at end of file\n";
        assert_eq!(shown, format!("@@ -1,2 +1,2 @@\n a;\n-b;\n{end}+c;\n{end}"));
    }

    #[test]
    fn removed_lines_leave_no_empty_change() {
        let shown = patch("a;\nb;\nc;\n", &[("b;\n", "")]);
        assert_eq!(shown, "@@ -1,3 +1,2 @@\n a;\n-b;\n c;\n");
    }
}

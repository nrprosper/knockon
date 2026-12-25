use knockon_protocol::{Confirmation, Problem};
use serde::Serialize;

use crate::text::{Text, count};

/// An error, and who reports it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    #[serde(flatten)]
    pub problem: Problem,
    /// Whether the project's own TypeScript agrees. Nothing when it wasn't asked.
    pub is_confirmed: Option<bool>,
    /// Only the project's own TypeScript reports it.
    pub is_own: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondOpinion {
    pub typescript: String,
    /// Why some files couldn't be checked.
    pub reason: Option<String>,
}

impl Checked {
    pub fn all(problems: Vec<Problem>) -> Vec<Self> {
        let unchecked = |problem| Self {
            problem,
            is_confirmed: None,
            is_own: false,
        };
        problems.into_iter().map(unchecked).collect()
    }
}

impl SecondOpinion {
    /// The two versions number and word some errors differently, so only the line counts.
    pub fn compare(problems: Vec<Problem>, given: Confirmation) -> (Vec<Checked>, Option<Self>) {
        let is_same = |one: &Problem, other: &Problem| {
            one.start.file == other.start.file && one.start.line == other.start.line
        };
        let own: Vec<_> = given
            .problems
            .iter()
            .filter(|own| !problems.iter().any(|known| is_same(own, known)))
            .cloned()
            .collect();
        let mut checked: Vec<_> = problems
            .into_iter()
            .map(|problem| Checked {
                is_confirmed: given
                    .files
                    .contains(&problem.start.file)
                    .then(|| given.problems.iter().any(|own| is_same(own, &problem))),
                problem,
                is_own: false,
            })
            .collect();
        checked.extend(own.into_iter().map(|problem| Checked {
            problem,
            is_confirmed: Some(true),
            is_own: true,
        }));
        checked.sort_by(|one, other| one.problem.cmp(&other.problem));
        let opinion = Self {
            typescript: given.typescript,
            reason: given.reason,
        };
        (checked, Some(opinion))
    }
}

pub fn write(
    text: &mut Text,
    checked: u32,
    problems: &[Checked],
    second_opinion: Option<&SecondOpinion>,
) {
    let files = count(checked as usize, "file");
    match problems.len() {
        _ if checked == 0 => text.line("No edited code to check"),
        0 => text.line(format!("No errors in {files}")),
        errors => text.line(format!("{} in {files}", count(errors, "error"))),
    }
    text.list(problems, |text, checked| {
        let who = match (checked.is_own, checked.is_confirmed) {
            (true, _) => "  (only the project's own TypeScript says so)",
            (false, Some(false)) => "  (the project's own TypeScript doesn't agree)",
            _ => "",
        };
        write_problem(text, &checked.problem, who);
    });
    if let Some(opinion) = second_opinion {
        let version = &opinion.typescript;
        text.title(match &opinion.reason {
            Some(reason) => format!("TypeScript {version} couldn't check everything: {reason}"),
            None => format!("Also checked with the project's own TypeScript {version}"),
        });
    }
}

pub fn write_problem(text: &mut Text, problem: &Problem, more: &str) {
    let place = text.place(&problem.start);
    let mut lines = problem.message.lines();
    let first = lines.next().unwrap_or_default();
    text.line(format!("  {place}  TS{}: {first}{more}", problem.code));
    for line in lines {
        text.line(format!("    {line}"));
    }
}

#[cfg(test)]
mod tests {
    use knockon_protocol::Location;

    use super::*;

    fn problem(file: &str, line: u32, code: u32) -> Problem {
        let at = Location {
            file: file.into(),
            line,
            column: 1,
        };
        Problem {
            start: at,
            end_line: line,
            end_column: 2,
            message: "wrong".to_owned(),
            code,
        }
    }

    #[test]
    fn compares_two_opinions_by_line() {
        let given = Confirmation {
            typescript: "5.9.3".to_owned(),
            files: vec!["a.ts".into()],
            problems: vec![problem("a.ts", 1, 2345), problem("a.ts", 9, 7)],
            reason: None,
        };
        let known = vec![
            problem("a.ts", 1, 2741),
            problem("a.ts", 2, 1),
            problem("b.ts", 1, 1),
        ];
        let (checked, _) = SecondOpinion::compare(known, given);
        let found: Vec<_> = checked
            .iter()
            .map(|one| (one.problem.start.line, one.is_confirmed, one.is_own))
            .collect();
        let expected = [
            (1, Some(true), false),
            (2, Some(false), false),
            (9, Some(true), true),
            // Nobody else has checked this file.
            (1, None, false),
        ];
        assert_eq!(found, expected);
    }
}

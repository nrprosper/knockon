use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

use knockon_protocol::Query;

const KINDS: [&str; 6] = [
    "class ",
    "abstract class ",
    "function ",
    "const ",
    "interface ",
    "enum ",
];

pub struct Symbol {
    pub name: String,
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
    mentions: u32,
}

impl Symbol {
    pub fn ask(&self, query: impl Fn(PathBuf, u32, u32) -> Query) -> Query {
        query(self.file.clone(), self.line, self.column)
    }
}

/// Picks exported symbols by how often their name appears in the project.
pub fn pick(project: &Path, per_group: usize) -> io::Result<Vec<(&'static str, Vec<Symbol>)>> {
    let mut mentions: HashMap<String, u32> = HashMap::new();
    let mut declared: HashMap<String, Vec<Symbol>> = HashMap::new();
    for file in source_files(project)? {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for word in text
            .split(|letter: char| !is_name(letter))
            .filter(|word| word.len() > 4)
        {
            *mentions.entry(word.to_owned()).or_default() += 1;
        }
        for (line, content) in (1..).zip(text.lines()) {
            if let Some((column, name)) = exported_name(content) {
                let symbol = Symbol {
                    name: name.to_owned(),
                    file: file.clone(),
                    line,
                    column,
                    mentions: 0,
                };
                declared.entry(name.to_owned()).or_default().push(symbol);
            }
        }
    }

    let mut unique: Vec<_> = declared
        .into_iter()
        .filter(|(_, places)| places.len() == 1)
        .flat_map(|(name, places)| {
            let mentions = mentions.get(&name).copied().unwrap_or(0);
            places
                .into_iter()
                .map(move |place| Symbol { mentions, ..place })
        })
        .collect();
    unique.sort_by(|a, b| (a.mentions, &a.file, a.line).cmp(&(b.mentions, &b.file, b.line)));
    let very_common = unique.split_off(unique.len().saturating_sub(per_group));
    let mut common: Vec<_> = Vec::new();
    let mut rare: Vec<_> = Vec::new();
    for symbol in unique {
        match symbol.mentions {
            3..=6 => rare.push(symbol),
            30..=100 => common.push(symbol),
            _ => {}
        }
    }
    let groups = [
        ("rare", spread(rare, per_group)),
        ("common", spread(common, per_group)),
        ("very common", very_common),
    ];
    Ok(groups
        .into_iter()
        .filter(|(_, symbols)| !symbols.is_empty())
        .collect())
}

fn source_files(project: &Path) -> io::Result<Vec<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["ls-files", "-z", "*.ts", "*.tsx"])
        .output()?;
    let names = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    Ok(names
        .split_terminator('\0')
        .filter(|name| !name.ends_with(".d.ts"))
        .map(|name| project.join(name))
        .collect())
}

fn exported_name(line: &str) -> Option<(u32, &str)> {
    let rest = line.strip_prefix("export ")?;
    let rest = KINDS.iter().find_map(|kind| rest.strip_prefix(kind))?;
    let name = rest
        .split(|letter| !is_name(letter))
        .next()
        .filter(|name| !name.is_empty())?;
    let column = u32::try_from(line.len() - rest.len()).ok()? + 1;
    Some((column, name))
}

fn is_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

fn spread(symbols: Vec<Symbol>, wanted: usize) -> Vec<Symbol> {
    let step = symbols.len().div_ceil(wanted).max(1);
    symbols.into_iter().step_by(step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_name_and_column_of_an_export() {
        assert_eq!(
            exported_name("export class UsersService {"),
            Some((14, "UsersService"))
        );
        assert_eq!(
            exported_name("export abstract class Base<T> {"),
            Some((23, "Base"))
        );
        assert_eq!(exported_name("export { a } from './a';"), None);
        assert_eq!(exported_name("  export class Nested {"), None);
    }
}

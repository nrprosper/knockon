use std::path::Path;

use knockon_run::Package;

use super::session::Session;

/// One line of the list: what was started, then what could be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Started,
    Package(usize),
    Session(usize),
    /// A script of a package.
    Script(usize, usize),
    Broken(usize),
    Gap,
}

impl Row {
    pub fn is_title(self) -> bool {
        matches!(self, Self::Started | Self::Package(_) | Self::Gap)
    }
}

/// Every word of the filter has to appear in the name of a script or its package.
pub fn arrange(sessions: &[Session], packages: &[Package], filter: &str) -> Vec<Row> {
    let filter = filter.to_lowercase();
    let words: Vec<_> = filter.split_whitespace().collect();
    let mut rows = Vec::new();
    if !sessions.is_empty() {
        rows.push(Row::Started);
        rows.extend((0..sessions.len()).map(Row::Session));
    }
    for (index, package) in packages.iter().enumerate() {
        let title = title(package);
        let scripts = package.scripts.iter().enumerate().filter(|(_, script)| {
            let text = format!("{title} {}", script.name).to_lowercase();
            words.iter().all(|word| text.contains(word))
        });
        let mut found: Vec<_> = scripts
            .map(|(script, _)| Row::Script(index, script))
            .collect();
        if package.problem.is_some() && words.is_empty() {
            found.push(Row::Broken(index));
        }
        if found.is_empty() {
            continue;
        }
        if !rows.is_empty() {
            rows.push(Row::Gap);
        }
        rows.push(Row::Package(index));
        rows.extend(found);
    }
    rows
}

pub fn title(package: &Package) -> String {
    if package.folder == Path::new("") {
        return "Scripts".to_owned();
    }
    package.folder.to_string_lossy().into_owned()
}

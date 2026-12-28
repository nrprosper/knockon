//! Paths that the engine doesn't follow, such as the one in `jest.mock('../users')`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use knockon_engine::{Kind, Node};
use knockon_protocol::Location;

use crate::draft::Draft;
use crate::error::Result;
use crate::paths::{relative, resolve, shortened};
use crate::plan::Move;
use crate::project::{Project, add_new, is_code};

const CALLS: [&str; 3] = ["import(", "require(", "require.resolve("];
const TEST_TOOLS: [&str; 2] = ["jest", "vi"];
const TEST_CALLS: [&str; 9] = [
    "mock",
    "unmock",
    "doMock",
    "dontMock",
    "doUnmock",
    "requireActual",
    "requireMock",
    "importActual",
    "importMock",
];

/// Files that could lead to what is moved, before anyone looks closer.
pub fn candidates(project: Project<'_>, moved: &Move) -> Result<Vec<PathBuf>> {
    // The path to an `index.ts` can be just `..`, and any other one has the name in it.
    let name = moved.from.file_stem().and_then(|name| name.to_str());
    let texts = match name.map(|name| name.trim_end_matches(".d")) {
        Some(name) if name != "index" => vec![name.to_owned()],
        _ => ["index".to_owned()].into_iter().chain(calls()).collect(),
    };
    let found = project.repository.files_with_texts(&texts)?;
    let found = found.into_iter().map(|file| project.root().join(file));
    Ok(found.filter(|file| project.owns(file)).collect())
}

fn calls() -> impl Iterator<Item = String> {
    let tests = TEST_CALLS.iter().map(|name| format!(".{name}"));
    CALLS.iter().map(|&call| call.to_owned()).chain(tests)
}

/// Edits what the engine left out, in every file that has such a call.
pub fn fix(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    moved: &Move,
    candidates: &[PathBuf],
) -> Result<()> {
    let calls: Vec<_> = calls().collect();
    let mut files = moved.files.clone();
    add_new(&mut files, draft.edited_files());
    add_new(&mut files, candidates.iter().cloned());
    for file in files.iter().filter(|file| is_code(file)) {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if calls.iter().any(|call| text.contains(call)) {
            fix_file(project, draft, moved, file)?;
        }
    }
    Ok(())
}

fn fix_file(project: Project<'_>, draft: &mut Draft<'_>, moved: &Move, file: &Path) -> Result<()> {
    let text = draft.text(file)?;
    let syntax = project.syntax(file)?;
    let Some(root) = syntax.root() else {
        return Ok(());
    };
    let quoted = |node: Node<'_>| {
        let range = node.range();
        let (start, end) = (
            text.byte(range.start as usize)?,
            text.byte(range.end as usize)?,
        );
        (end >= start + 2).then_some(start + 1..end - 1)
    };
    // What the engine already decided for the same path in this file.
    let mut known = HashMap::new();
    for node in root.within().filter(|node| node.kind() == Kind::Text) {
        if let Some(range) = quoted(node)
            && draft.has_edit(file, &range)
        {
            let new = draft.rendered(file, range.clone())?;
            known.insert(text.slice(range).to_owned(), new);
        }
    }
    let calls = root.within().filter(|node| node.kind() == Kind::Call);
    for call in calls.filter(|call| loads_a_file(*call)) {
        let arguments = call.arguments();
        let path = arguments.first().filter(|path| path.kind() == Kind::Text);
        let Some(range) = path.and_then(|path| quoted(*path)) else {
            continue;
        };
        let old = text.slice(range.clone());
        if draft.has_edit(file, &range) {
            continue;
        }
        let new = known
            .get(old)
            .cloned()
            .or_else(|| follow(project, moved, file, old));
        if let Some(new) = new.filter(|new| new != old) {
            draft.replace(file, range, new)?;
        }
    }
    Ok(())
}

fn loads_a_file(call: Node<'_>) -> bool {
    let Some(callee) = call.parts().next() else {
        return false;
    };
    let name = callee.text();
    if CALLS
        .iter()
        .any(|call| call.strip_suffix('(') == Some(&name))
    {
        return true;
    }
    let parts = name.split_once('.');
    parts.is_some_and(|(tool, name)| TEST_TOOLS.contains(&tool) && TEST_CALLS.contains(&name))
}

/// The new path for an old one, or nothing when it stays the same or can't be told.
fn follow(project: Project<'_>, moved: &Move, file: &Path, old: &str) -> Option<String> {
    let folder = file.parent()?;
    if old.starts_with('.') {
        let target = moved.follow(&resolve(&folder.join(old))?);
        let new_file = moved.follow(file);
        let new_folder = new_file.parent()?;
        if target == resolve(&folder.join(old))? && new_folder == folder {
            return None;
        }
        return Some(relative(new_folder, &target, old));
    }
    // `src/users/users` counts from a folder above, and only matters when the target moves.
    let above = folder
        .ancestors()
        .take_while(|above| above.starts_with(project.root()));
    above.into_iter().find_map(|above| {
        let target = resolve(&above.join(old))?;
        let new = moved.follow(&target);
        let inside = (new != target).then(|| shortened(&new, old));
        let inside = inside?.strip_prefix(above).ok()?.to_owned();
        inside.to_str().map(str::to_owned)
    })
}

/// Other files that still say the old path, such as `package.json`.
pub fn note_mentions(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    moved: &Move,
    candidates: &[PathBuf],
) -> Result<()> {
    let from = moved.from.with_extension("");
    let has_package = |folder: &&Path| folder.join("package.json").is_file();
    let mut folders = from.ancestors().skip(1);
    let base = folders.find(has_package).unwrap_or(project.root());
    let Some(path) = from.strip_prefix(base).ok().and_then(Path::to_str) else {
        return Ok(());
    };
    // A single word can mean anything.
    if !path.contains('/') {
        return Ok(());
    }
    let edited = draft.edited_files();
    for file in candidates {
        if edited.contains(file) || moved.files.contains(file) {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
        let line = (1..)
            .zip(text.lines())
            .find(|(_, line)| line.contains(path));
        let Some((line, _)) = line else { continue };
        let location = Location {
            file: file.clone(),
            line,
            column: 1,
        };
        draft.note(format!("still says {path}"), location);
    }
    Ok(())
}

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::diff::MAX_BYTES;
use crate::repository::{path, text};
use crate::{Diff, GitError, LineKind, Repository};

/// Which edits to look at, and what they are compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everything since the last commit, staged or not.
    Uncommitted,
    Staged,
    /// Everything since the branch left the main one, uncommitted edits included.
    Branch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edits {
    pub files: Vec<Edit>,
    /// How many edited files were not wanted.
    pub skipped: u32,
    /// The commit or branch that the edits are compared with.
    pub base: String,
}

/// One edited file, before and after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    pub path: PathBuf,
    /// Where the file was before. A new file has no such place.
    pub old_path: Option<PathBuf>,
    pub old: Option<String>,
    /// Nothing when the file was deleted.
    pub new: Option<String>,
    pub replaced: Vec<Replaced>,
}

/// Lines that took the place of others. Both count from 1, and either can be empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub old: Range<u32>,
    pub new: Range<u32>,
}

impl Replaced {
    /// A file that wasn't there before.
    pub(crate) fn all_new(text: &str) -> Self {
        let lines = u32::try_from(text.lines().count()).unwrap_or(u32::MAX - 1);
        Self {
            old: 1..1,
            new: 1..lines + 1,
        }
    }
}

#[derive(Debug)]
struct Entry {
    old: Blob,
    new: Blob,
    old_path: PathBuf,
    path: PathBuf,
}

#[derive(Debug)]
enum Blob {
    Missing,
    /// The file on disk, which Git hasn't stored.
    Disk,
    Stored(String),
}

impl Repository {
    /// Reads every edited file that is wanted, with its text before and after.
    pub fn edits(&self, scope: Scope, wants: &dyn Fn(&Path) -> bool) -> Result<Edits, GitError> {
        let (base, commit) = self.base_of(scope)?;
        let options: &[&str] = match scope {
            Scope::Staged => &["diff", "--cached", "--find-renames", "--no-ext-diff"],
            Scope::Uncommitted | Scope::Branch => &["diff", "--find-renames", "--no-ext-diff"],
        };
        let mut raw = self.git(options);
        raw.args(["--raw", "-z", "--no-abbrev", &commit, "--"]);
        let mut patch = self.git(options);
        patch.args(["--patch", "--unified=0", "--no-textconv"]);
        patch.args(["--src-prefix=a/", "--dst-prefix=b/", &commit, "--"]);

        let (entries, mut skipped) = parse_raw(&self.read(&mut raw)?, wants);
        let (patch, is_cut) = self.read_up_to(&mut patch, MAX_BYTES)?;
        if is_cut {
            let reason = "This change is too large to analyse".to_owned();
            return Err(GitError::Refused(reason));
        }
        let mut replaced = replaced_lines(&Diff::parse(patch, false));
        let texts = self.blobs(&entries)?;
        let mut files: Vec<_> = entries
            .into_iter()
            .map(|entry| {
                let text_of = |blob: &Blob, path: &Path| match blob {
                    Blob::Missing => None,
                    Blob::Disk => self.on_disk(path),
                    Blob::Stored(hash) => texts.get(hash).cloned(),
                };
                Edit {
                    old: text_of(&entry.old, &entry.old_path),
                    new: text_of(&entry.new, &entry.path),
                    replaced: replaced.remove(&entry.path).unwrap_or_default(),
                    old_path: (!matches!(entry.old, Blob::Missing)).then_some(entry.old_path),
                    path: entry.path,
                }
            })
            .collect();
        if scope != Scope::Staged {
            let (new, others): (Vec<_>, _) = self.untracked()?.into_iter().partition(|f| wants(f));
            skipped += u32::try_from(others.len()).unwrap_or(u32::MAX);
            files.extend(new.into_iter().filter_map(|path| self.new_file(path)));
        }
        Ok(Edits {
            files,
            skipped,
            base,
        })
    }

    /// The text of a file as it is staged, or nothing when it isn't in the index.
    pub fn staged_text(&self, file: &Path) -> Option<String> {
        let mut name = std::ffi::OsString::from(":0:./");
        name.push(file);
        let mut command = self.git(["cat-file", "blob"]);
        Some(text(&self.read(command.arg(name)).ok()?))
    }

    /// The lines that differ between the staged version of a file and the one on disk.
    pub fn unstaged_lines(&self, file: &Path) -> Result<Vec<Replaced>, GitError> {
        let mut command = self.git(["diff", "--no-ext-diff", "--no-textconv", "--patch"]);
        command.args(["--unified=0", "--src-prefix=a/", "--dst-prefix=b/", "--"]);
        let (patch, _) = self.read_up_to(command.arg(file), MAX_BYTES)?;
        let mut found = replaced_lines(&Diff::parse(patch, false));
        Ok(found.remove(file).unwrap_or_default())
    }

    /// Returns a name to show, and what Git should compare with.
    fn base_of(&self, scope: Scope) -> Result<(String, String), GitError> {
        let head = self.resolve("HEAD^{commit}");
        let Some(head) = head else {
            self.read(&mut self.git(["rev-parse", "--git-dir"]))?;
            // Before the first commit, everything is new.
            let nothing =
                self.write(&mut self.git(["hash-object", "-t", "tree", "--stdin"]), b"")?;
            return Ok(("nothing".to_owned(), text(&nothing).trim().to_owned()));
        };
        if scope != Scope::Branch {
            return Ok(("the last commit".to_owned(), head));
        }
        let (name, main) = self.main_branch().ok_or_else(|| {
            GitError::Refused("There is no main branch to compare with".to_owned())
        })?;
        let found = self.read(&mut self.git(["merge-base", &main, &head]))?;
        let found = text(&found).trim().to_owned();
        if found.is_empty() {
            let reason = format!("This branch shares no history with {name}");
            return Err(GitError::Refused(reason));
        }
        Ok((name, found))
    }

    fn main_branch(&self) -> Option<(String, String)> {
        let mut command = self.git(["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]);
        let default = self.read(&mut command).ok();
        let default = default.map(|name| text(&name).trim().to_owned());
        let known = ["origin/main", "origin/master", "main", "master"];
        let names = default.filter(|name| !name.is_empty()).into_iter();
        names
            .chain(known.map(str::to_owned))
            .find_map(|name| Some((name.clone(), self.resolve(&format!("{name}^{{commit}}"))?)))
            .map(|(name, commit)| {
                let short = name.strip_prefix("refs/remotes/").unwrap_or(&name);
                (short.to_owned(), commit)
            })
    }

    pub(crate) fn resolve(&self, name: &str) -> Option<String> {
        let mut command = self.git(["rev-parse", "--verify", "--quiet", "--end-of-options"]);
        let found = text(&self.read(command.arg(name)).ok()?);
        Some(found.trim().to_owned()).filter(|hash| !hash.is_empty())
    }

    pub(crate) fn untracked(&self) -> Result<Vec<PathBuf>, GitError> {
        let output =
            self.read(&mut self.git(["ls-files", "--others", "--exclude-standard", "-z"]))?;
        let names = output.split(|byte| *byte == 0);
        Ok(names.filter(|name| !name.is_empty()).map(path).collect())
    }

    fn new_file(&self, path: PathBuf) -> Option<Edit> {
        let new = self.on_disk(&path)?;
        Some(Edit {
            path,
            replaced: vec![Replaced::all_new(&new)],
            new: Some(new),
            ..Edit::default()
        })
    }

    pub(crate) fn on_disk(&self, file: &Path) -> Option<String> {
        let file = self.root().join(file);
        Some(text(&std::fs::read(file).ok()?))
    }

    // One process reads them all.
    fn blobs(&self, entries: &[Entry]) -> Result<HashMap<String, String>, GitError> {
        let blobs = entries.iter().flat_map(|entry| [&entry.old, &entry.new]);
        let hashes: Vec<&str> = blobs
            .filter_map(|blob| match blob {
                Blob::Stored(hash) => Some(hash.as_str()),
                _ => None,
            })
            .collect();
        if hashes.is_empty() {
            return Ok(HashMap::new());
        }
        let input = hashes.join("\n") + "\n";
        let mut command = self.git(["cat-file", "--batch"]);
        let output = self.write(&mut command, input.as_bytes())?;
        parse_batch(&output).ok_or(GitError::Unreadable("stored files"))
    }
}

fn parse_batch(output: &[u8]) -> Option<HashMap<String, String>> {
    let mut texts = HashMap::new();
    let mut rest = output;
    while !rest.is_empty() {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let title = text(&rest[..end]);
        rest = &rest[end + 1..];
        let mut words = title.split(' ');
        let (hash, kind) = (words.next()?, words.next()?);
        // A partial clone may lack the object.
        if kind == "missing" {
            continue;
        }
        let size: usize = words.next()?.parse().ok()?;
        texts.insert(hash.to_owned(), text(rest.get(..size)?));
        rest = rest.get(size + 1..)?;
    }
    Some(texts)
}

// Reads `:100644 100644 <old> <new> M\0name\0`, where a rename has two names.
fn parse_raw(output: &[u8], wants: &dyn Fn(&Path) -> bool) -> (Vec<Entry>, u32) {
    let mut parts = output.split(|byte| *byte == 0).filter(|p| !p.is_empty());
    let (mut entries, mut skipped) = (Vec::new(), 0);
    while let (Some(title), Some(first)) = (parts.next(), parts.next()) {
        let title = text(title);
        let mut words = title.trim_start_matches(':').split(' ');
        let mut word = || words.next().unwrap_or_default();
        let (old_mode, new_mode, old, new, status) = (word(), word(), word(), word(), word());
        let old_path = path(first);
        let new_path = if status.starts_with(['R', 'C']) {
            parts.next().map_or_else(|| old_path.clone(), path)
        } else {
            old_path.clone()
        };
        // Links and submodules hold no code.
        let is_file = |mode: &str| mode.starts_with("100") || mode == "000000";
        if !(is_file(old_mode) && is_file(new_mode)) || !(wants(&new_path) || wants(&old_path)) {
            skipped += 1;
            continue;
        }
        entries.push(Entry {
            old: blob(old_mode, old),
            new: blob(new_mode, new),
            old_path,
            path: new_path,
        });
    }
    (entries, skipped)
}

fn blob(mode: &str, hash: &str) -> Blob {
    if mode == "000000" {
        Blob::Missing
    } else if hash.bytes().all(|byte| byte == b'0') {
        Blob::Disk
    } else {
        Blob::Stored(hash.to_owned())
    }
}

pub(crate) fn replaced_lines(diff: &Diff) -> HashMap<PathBuf, Vec<Replaced>> {
    let mut found: HashMap<PathBuf, Vec<Replaced>> = HashMap::new();
    for hunk in &diff.hunks {
        let title = &diff.lines[hunk.lines.start];
        debug_assert_eq!(title.kind, LineKind::Hunk);
        let title = text(diff.text_of(title));
        let mut ranges = title.split(' ').skip(1);
        let (old, new) = (lines_in(ranges.next()), lines_in(ranges.next()));
        let path = diff.files[hunk.file].path.clone();
        found.entry(path).or_default().push(Replaced { old, new });
    }
    found
}

// `-5,0` stands for the empty place after line 5.
fn lines_in(range: Option<&str>) -> Range<u32> {
    let range = range.unwrap_or_default().trim_start_matches(['-', '+']);
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    let (start, count): (u32, u32) = (start.parse().unwrap_or(0), count.parse().unwrap_or(0));
    let start = if count == 0 { start + 1 } else { start };
    start..start + count
}

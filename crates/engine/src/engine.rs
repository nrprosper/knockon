use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_protocol::{Confirmation, Location, OutlineSymbol, Problem, Symbol};

use crate::{Cancel, EngineError, Syntax};

/// Reports how many parts of the project are loaded, out of how many.
pub type OnProgress = Box<dyn Fn(u32, u32) + Send>;

/// Receives the problems of one more project, how many are checked, and out of how many.
pub type OnProblems<'a> = dyn FnMut(Vec<Problem>, u32, u32) + 'a;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSymbols {
    /// The best match comes first.
    pub symbols: Vec<Symbol>,
    pub is_partial: bool,
}

/// Lines and columns count from 1, and columns count UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Changed,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub file: PathBuf,
    pub kind: ChangeKind,
}

/// Something that a file declares, with all the lines that belong to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub symbol: OutlineSymbol,
    /// From the first decorator to the closing brace.
    pub lines: Range<u32>,
    pub role: Role,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It has a name that other code can use.
    Symbol,
    /// `describe`, `it` and the like. The name holds the whole call.
    Test,
    /// Another function without a name, passed to a call.
    Callback,
}

/// Text that takes the place of some other in a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextEdit {
    pub start: Location,
    pub end_line: u32,
    pub end_column: u32,
    pub text: String,
}

/// Another version of the code, told by how it differs from the files on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub texts: HashMap<PathBuf, String>,
    /// Files that don't exist in this version.
    pub missing: Vec<PathBuf>,
}

/// What a name stands for, through every import on the way.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    pub file: PathBuf,
    /// The number of the declaration in the syntax of its file.
    pub node: usize,
    /// How the file that declares it calls it.
    pub name: String,
}

pub trait CodeEngine: Send + Sync {
    fn file_count(&self) -> u32;

    /// Finds every place that uses the symbol, including its declaration.
    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError>;

    /// An import leads to the original declaration, also through other files.
    fn definition(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError>;

    fn implementations(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError>;

    /// The type and documentation of the symbol, or nothing when there is no symbol.
    fn describe(&self, position: &Position, cancel: &Cancel)
    -> Result<Option<String>, EngineError>;

    fn symbols(&self, text: &str, cancel: &Cancel) -> Result<FoundSymbols, EngineError>;

    /// What a file declares, from top to bottom and without details inside functions.
    fn declarations(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Declaration>, EngineError>;

    /// The same for texts that aren't on disk. The path only tells the language.
    fn declarations_in(
        &self,
        texts: &[(&Path, &str)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError>;

    fn outline(&self, file: &Path, cancel: &Cancel) -> Result<Vec<OutlineSymbol>, EngineError> {
        let found = self.declarations(file, cancel)?.into_iter();
        Ok(found.map(|declaration| declaration.symbol).collect())
    }

    /// Syntax and type errors in one file.
    fn problems(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Problem>, EngineError>;

    /// Errors that these files would have in another version of the code.
    fn problems_in(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError>;

    /// Finds what uses each of these names in another version of the code, themselves included.
    /// Only the projects that hold one of the last files are searched.
    fn usages_in(
        &self,
        version: &Version,
        places: &[Position],
        among: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError>;

    /// Tells the whole type of each name in another version of the code.
    fn types_in(
        &self,
        version: &Version,
        places: &[Position],
        cancel: &Cancel,
    ) -> Result<Vec<Option<String>>, EngineError>;

    /// Reads the syntax of files in a version of the code. Files that aren't there give nothing.
    fn syntax(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Option<Arc<Syntax>>>, EngineError>;

    /// Finds out what names stand for. Each file comes with offsets in UTF-16 units.
    fn origins(
        &self,
        version: &Version,
        names: &[(PathBuf, Vec<u32>)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Option<Origin>>>, EngineError>;

    /// Whether the project of one file reads another file itself, and not what was built from it.
    fn sees(&self, from: &Path, file: &Path, cancel: &Cancel) -> Result<bool, EngineError>;

    /// Tells what giving a symbol another name would change. Nothing is written, and the
    /// new name isn't checked. A symbol that can't get another name gives nothing.
    fn rename(
        &self,
        position: &Position,
        name: &str,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError>;

    /// Tells which imports would change with the place of a file or folder.
    fn move_file(
        &self,
        from: &Path,
        to: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError>;

    /// Checks every project. This can take a while and a lot of memory.
    fn all_problems(
        &self,
        cancel: &Cancel,
        on_problems: &mut OnProblems<'_>,
    ) -> Result<(), EngineError>;

    /// The version that the project itself uses, when that is another engine than this one.
    fn other_typescript(&self) -> Option<String>;

    /// Checks files with the project's own TypeScript. This runs code from `node_modules`.
    fn confirm(&self, files: &[PathBuf], cancel: &Cancel) -> Result<Confirmation, EngineError>;

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError>;
}

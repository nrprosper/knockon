use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use knockon_engine::{Cancel, CodeEngine, EngineError, Kind, Node, Origin, Syntax, Version};
use knockon_git::{GitError, Repository};
use knockon_protocol::Location;

const MARKS: [&str; 8] = [
    "@Module(",
    "@Controller(",
    "@Injectable(",
    "NestFactory",
    "CommandFactory",
    ".setGlobalPrefix(",
    ".enableVersioning(",
    ".useGlobalGuards(",
];

/// Whether a file says something about NestJS.
pub fn has_nest(text: &str) -> bool {
    MARKS.iter().any(|mark| text.contains(mark))
}

/// Files that say something about NestJS. Tests build small apps of their own, so they don't count.
pub fn files_with_nest(
    repository: &Repository,
    version: &Version,
) -> Result<Vec<PathBuf>, GitError> {
    let marks = MARKS.map(str::to_owned);
    let found = repository.files_with_texts(&marks)?;
    let found = found.into_iter().map(|file| repository.root().join(file));
    let is_same =
        |file: &PathBuf| !version.texts.contains_key(file) && !version.missing.contains(file);
    let mut files: BTreeSet<_> = found.filter(is_same).collect();
    let others = version.texts.iter();
    let others = others.filter(|(_, text)| has_nest(text));
    files.extend(others.map(|(file, _)| file.clone()));
    let is_code = |file: &PathBuf| {
        let extension = file.extension().and_then(|extension| extension.to_str());
        extension.is_some_and(|extension| ["ts", "tsx", "mts", "cts"].contains(&extension))
    };
    files.retain(|file| is_code(file) && !is_test(repository.root(), file));
    Ok(files.into_iter().collect())
}

fn is_test(root: &Path, file: &Path) -> bool {
    let path = file.strip_prefix(root).unwrap_or(file);
    let name = path.file_name().and_then(|name| name.to_str());
    let marks = [".spec.", ".test.", "-spec.", ".e2e", ".d.ts"];
    let is_named = name.is_some_and(|name| marks.iter().any(|mark| name.contains(mark)));
    let folders = ["test", "tests", "e2e", "__tests__", "__mocks__"];
    let mut parts = path.iter().filter_map(|part| part.to_str());
    is_named || parts.any(|part| folders.contains(&part))
}

#[derive(Debug)]
pub struct File {
    pub path: PathBuf,
    syntax: Arc<Syntax>,
    pub imports: HashMap<String, Import>,
}

#[derive(Debug)]
pub struct Import {
    /// The text after `from`.
    pub module: String,
    /// What the other file calls it, `default`, or `*` for everything.
    pub name: String,
    offset: u32,
}

impl Import {
    /// Nest's own names mean the same everywhere, so nobody has to look them up.
    fn is_nest(&self) -> bool {
        self.module.starts_with("@nestjs/")
    }
}

impl File {
    fn new(path: PathBuf, syntax: Arc<Syntax>) -> Self {
        let mut file = Self {
            path,
            syntax,
            imports: HashMap::new(),
        };
        file.imports = file.find_imports();
        file
    }

    pub fn node(&self, index: usize) -> Option<Node<'_>> {
        self.syntax.node(index)
    }

    pub fn statements(&self) -> impl Iterator<Item = Node<'_>> {
        self.syntax.root().into_iter().flat_map(Node::listed)
    }

    pub fn nodes(&self) -> impl Iterator<Item = Node<'_>> {
        self.syntax.root().into_iter().flat_map(Node::within)
    }

    pub fn location(&self, node: Node<'_>) -> Location {
        let (line, column) = node.place();
        Location {
            file: self.path.clone(),
            line,
            column,
        }
    }

    fn find_imports(&self) -> HashMap<String, Import> {
        let mut found = HashMap::new();
        let imports = self.statements().filter(|node| node.kind() == Kind::Import);
        for import in imports {
            let Some(module) = import.part(Kind::Text) else {
                continue;
            };
            let module = unquote(&module.text());
            let mut add = |local: Node<'_>, name: String| {
                let import = Import {
                    module: module.clone(),
                    name,
                    offset: local.start(),
                };
                found.insert(local.text(), import);
            };
            let Some(clause) = import.parts().find(|part| part.kind() == Kind::Other) else {
                continue;
            };
            if let Some(name) = clause.part(Kind::Name) {
                add(name, "default".to_owned());
            }
            for part in clause.within() {
                let names: Vec<_> = part
                    .parts()
                    .filter(|part| part.kind() == Kind::Name)
                    .collect();
                match (part.kind(), names.as_slice()) {
                    (Kind::ImportStar, [local]) => add(*local, "*".to_owned()),
                    (Kind::ImportName, [name]) => add(*name, name.text()),
                    (Kind::ImportName, [name, local]) => add(*local, name.text()),
                    _ => {}
                }
            }
        }
        found
    }

    /// Imports that matter here. Services import much more than Nest looks at.
    fn wanted(&self) -> Vec<u32> {
        let classes: Vec<_> = self
            .nodes()
            .filter(|node| node.kind() == Kind::Class)
            .collect();
        let is_module = self.imports.values().any(|import| {
            import.module.starts_with("@nestjs/")
                && ["Module", "DynamicModule", "NestFactory"].contains(&import.name.as_str())
        });
        let imports = self.imports.values().filter(|import| !import.is_nest());
        if is_module || classes.is_empty() {
            return imports.map(|import| import.offset).collect();
        }
        let around = classes.into_iter().flat_map(looked_at);
        let names = around.flat_map(Node::within);
        let names = names.filter(|node| node.kind() == Kind::Name);
        let names: HashSet<_> = names.map(Node::text).collect();
        let imports = names.iter().filter_map(|name| self.imports.get(name));
        let imports = imports.filter(|import| !import.is_nest());
        imports.map(|import| import.offset).collect()
    }
}

/// The parts of a class that Nest reads: decorators, its base, and what it's created with.
fn looked_at(class: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    for part in class.listed() {
        let decorators = part.listed().filter(|part| part.kind() == Kind::Decorator);
        let decorators: Vec<_> = decorators.collect();
        match part.kind() {
            Kind::Decorator | Kind::Extends | Kind::Constructor => found.push(part),
            Kind::Property if !decorators.is_empty() => found.push(part),
            _ => found.extend(decorators),
        }
    }
    found
}

/// What an imported name leads to.
#[derive(Clone, Debug)]
pub enum Target {
    /// Code of this project, with the number of the declaration.
    Own(Rc<File>, usize),
    Library {
        package: String,
        name: String,
    },
}

type Origins = HashMap<(PathBuf, u32), Option<Origin>>;

/// Reads files once, and remembers what their imports lead to.
pub struct Code<'a> {
    engine: &'a dyn CodeEngine,
    version: &'a Version,
    cancel: &'a Cancel,
    files: RefCell<HashMap<PathBuf, Option<Rc<File>>>>,
    origins: RefCell<Origins>,
}

impl<'a> Code<'a> {
    pub fn new(engine: &'a dyn CodeEngine, version: &'a Version, cancel: &'a Cancel) -> Self {
        Self {
            engine,
            version,
            cancel,
            files: RefCell::default(),
            origins: RefCell::default(),
        }
    }

    /// Reads many files at once, and the files of this project that they need.
    pub fn load(&self, files: &[PathBuf]) -> Result<(), EngineError> {
        let mut wanted = files.to_vec();
        while !wanted.is_empty() {
            let origins = self.read(&wanted)?;
            let files = self.files.borrow();
            let next = origins.into_iter().filter(|file| !files.contains_key(file));
            wanted = next.filter(|file| is_own(file)).collect();
        }
        Ok(())
    }

    /// Returns the files that the imports lead to.
    fn read(&self, files: &[PathBuf]) -> Result<BTreeSet<PathBuf>, EngineError> {
        let found = self.engine.syntax(self.version, files, self.cancel)?;
        let mut names = Vec::new();
        for (path, syntax) in files.iter().zip(found) {
            let file = syntax.map(|syntax| Rc::new(File::new(path.clone(), syntax)));
            if let Some(file) = &file {
                names.push((path.clone(), file.wanted()));
            }
            self.files.borrow_mut().insert(path.clone(), file);
        }
        self.find_origins(&names)
    }

    fn find_origins(
        &self,
        names: &[(PathBuf, Vec<u32>)],
    ) -> Result<BTreeSet<PathBuf>, EngineError> {
        let found = self.engine.origins(self.version, names, self.cancel)?;
        let mut leads = BTreeSet::new();
        let mut origins = self.origins.borrow_mut();
        for ((file, offsets), found) in names.iter().zip(found) {
            for (offset, origin) in offsets.iter().zip(found) {
                leads.extend(origin.as_ref().map(|origin| origin.file.clone()));
                origins.insert((file.clone(), *offset), origin);
            }
        }
        Ok(leads)
    }

    pub fn file(&self, path: &Path) -> Result<Option<Rc<File>>, EngineError> {
        if !self.files.borrow().contains_key(path) {
            self.read(&[path.to_owned()])?;
        }
        Ok(self.files.borrow().get(path).cloned().flatten())
    }

    /// Every file that had to be read.
    pub fn into_files(self) -> HashSet<PathBuf> {
        self.files.into_inner().into_keys().collect()
    }

    /// Whether an import comes from one file.
    pub fn leads_to(&self, file: &File, import: &Import, to: &Path) -> Result<bool, EngineError> {
        Ok(match self.target(file, import)? {
            Target::Own(found, _) => found.path == to,
            Target::Library { .. } => false,
        })
    }

    pub fn target(&self, file: &File, import: &Import) -> Result<Target, EngineError> {
        if import.is_nest() {
            return Ok(Target::Library {
                package: package(&import.module).to_owned(),
                name: import.name.clone(),
            });
        }
        let key = (file.path.clone(), import.offset);
        if !self.origins.borrow().contains_key(&key) {
            let all = file.imports.values().map(|import| import.offset);
            self.find_origins(&[(file.path.clone(), all.collect())])?;
        }
        let origin = self.origins.borrow().get(&key).cloned().flatten();
        let own = origin.as_ref().filter(|origin| is_own(&origin.file));
        if let Some(origin) = own
            && let Some(file) = self.file(&origin.file)?
        {
            return Ok(Target::Own(file, origin.node));
        }
        let name = origin.map_or_else(|| import.name.clone(), |origin| origin.name);
        Ok(Target::Library {
            package: package(&import.module).to_owned(),
            name,
        })
    }
}

fn is_own(file: &Path) -> bool {
    let is_library = file.iter().any(|part| part == "node_modules");
    !is_library && !file.to_string_lossy().ends_with(".d.ts")
}

// `@nestjs/common/decorators` and `@nestjs/common` are the same package.
fn package(module: &str) -> &str {
    let parts = if module.starts_with('@') { 2 } else { 1 };
    let end = module.match_indices('/').nth(parts - 1);
    match end {
        Some((end, _)) if !module.starts_with('.') => &module[..end],
        _ => module,
    }
}

pub fn unquote(text: &str) -> String {
    let inner = text
        .get(1..text.len().saturating_sub(1))
        .unwrap_or_default();
    inner.replace("\\'", "'").replace("\\\"", "\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_have_no_path() {
        assert_eq!(package("@nestjs/common/decorators"), "@nestjs/common");
        assert_eq!(package("@nestjs/common"), "@nestjs/common");
        assert_eq!(package("rxjs/operators"), "rxjs");
        assert_eq!(package("../users/users"), "../users/users");
    }

    #[test]
    fn tests_are_left_out() {
        let root = Path::new("/home/me/test/shop");
        for file in ["src/a.spec.ts", "test/app.ts", "src/__tests__/a.ts"] {
            assert!(is_test(root, &root.join(file)), "{file}");
        }
        assert!(!is_test(root, &root.join("src/testing.module.ts")));
    }
}

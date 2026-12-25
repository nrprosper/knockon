use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use knockon_client::{Client, ClientEvent, LaunchDaemon};
use knockon_daemon::{Exit, Options, serve};
use knockon_engine::{
    Cancel, CodeEngine, Declaration, EngineError, FileChange, FoundSymbols, OnProblems, Origin,
    Position, Syntax, TextEdit, Version,
};
use knockon_protocol::{
    Confirmation, Endpoint, IndexState, Location, Problem, Response, ServerMessage, Symbol,
    SymbolKind,
};

pub const WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct FakeEngine {
    pub usages: u32,
    pub waits_for_cancel: bool,
    pub changes: Arc<Mutex<Vec<FileChange>>>,
}

impl CodeEngine for FakeEngine {
    fn file_count(&self) -> u32 {
        7
    }

    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError> {
        if self.waits_for_cancel && position.line == 1 {
            while !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            return Err(EngineError::Cancelled);
        }
        let place = |line| Location {
            file: position.file.clone(),
            line,
            column: 1,
        };
        Ok((1..=self.usages).map(place).collect())
    }

    fn definition(&self, position: &Position, _: &Cancel) -> Result<Vec<Location>, EngineError> {
        Ok(vec![location(&position.file, position.line + 1)])
    }

    fn implementations(&self, _: &Position, _: &Cancel) -> Result<Vec<Location>, EngineError> {
        Ok(Vec::new())
    }

    fn describe(&self, _: &Position, _: &Cancel) -> Result<Option<String>, EngineError> {
        Ok(None)
    }

    fn symbols(&self, text: &str, _: &Cancel) -> Result<FoundSymbols, EngineError> {
        let symbol = Symbol {
            name: text.to_owned(),
            kind: SymbolKind::Class,
            container: None,
            location: location(Path::new("/a.ts"), 1),
        };
        Ok(FoundSymbols {
            symbols: vec![symbol],
            is_partial: true,
        })
    }

    fn declarations(&self, _: &Path, _: &Cancel) -> Result<Vec<Declaration>, EngineError> {
        Ok(Vec::new())
    }

    fn declarations_in(
        &self,
        texts: &[(&Path, &str)],
        _: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError> {
        Ok(vec![Vec::new(); texts.len()])
    }

    fn usages_in(
        &self,
        _: &Version,
        places: &[Position],
        _: &[PathBuf],
        _: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError> {
        Ok(vec![Vec::new(); places.len()])
    }

    fn types_in(
        &self,
        _: &Version,
        places: &[Position],
        _: &Cancel,
    ) -> Result<Vec<Option<String>>, EngineError> {
        Ok(vec![None; places.len()])
    }

    fn syntax(
        &self,
        _: &Version,
        files: &[PathBuf],
        _: &Cancel,
    ) -> Result<Vec<Option<Arc<Syntax>>>, EngineError> {
        Ok(files.iter().map(|_| None).collect())
    }

    fn origins(
        &self,
        _: &Version,
        names: &[(PathBuf, Vec<u32>)],
        _: &Cancel,
    ) -> Result<Vec<Vec<Option<Origin>>>, EngineError> {
        Ok(names
            .iter()
            .map(|(_, offsets)| vec![None; offsets.len()])
            .collect())
    }

    fn rename(
        &self,
        position: &Position,
        name: &str,
        _: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError> {
        // The tests only rename a name of one letter.
        Ok(vec![TextEdit {
            start: Location {
                file: position.file.clone(),
                line: position.line,
                column: position.column,
            },
            end_line: position.line,
            end_column: position.column + 1,
            text: name.to_owned(),
        }])
    }

    fn move_file(&self, _: &Path, _: &Path, _: &Cancel) -> Result<Vec<TextEdit>, EngineError> {
        Ok(Vec::new())
    }

    fn sees(&self, _: &Path, _: &Path, _: &Cancel) -> Result<bool, EngineError> {
        Ok(true)
    }

    fn problems_in(
        &self,
        _: &Version,
        _: &[PathBuf],
        _: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        Ok(Vec::new())
    }

    fn problems(&self, file: &Path, _: &Cancel) -> Result<Vec<Problem>, EngineError> {
        Ok(vec![problem(file)])
    }

    fn all_problems(
        &self,
        _: &Cancel,
        on_problems: &mut OnProblems<'_>,
    ) -> Result<(), EngineError> {
        on_problems(Vec::new(), 0, 1);
        on_problems(vec![problem(Path::new("/z.ts"))], 1, 1);
        Ok(())
    }

    fn other_typescript(&self) -> Option<String> {
        Some("5.9.3".to_owned())
    }

    fn confirm(&self, files: &[PathBuf], _: &Cancel) -> Result<Confirmation, EngineError> {
        Ok(Confirmation {
            files: files.to_vec(),
            ..Confirmation::default()
        })
    }

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        self.changes.lock().unwrap().extend_from_slice(changes);
        Ok(())
    }
}

fn location(file: &Path, line: u32) -> Location {
    Location {
        file: file.to_owned(),
        line,
        column: 1,
    }
}

fn problem(file: &Path) -> Problem {
    Problem {
        start: location(file, 1),
        end_line: 1,
        end_column: 2,
        code: 2322,
        message: "Wrong type.".to_owned(),
    }
}

pub struct Project {
    pub root: PathBuf,
    pub endpoint: Endpoint,
}

impl Project {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "knockon-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(name);
        let root = base.join("project");
        std::fs::create_dir_all(&root).unwrap();
        Self {
            endpoint: Endpoint::new(&base, &root),
            root,
        }
    }

    pub fn serve(&self, engine: FakeEngine, idle_timeout: Duration) -> JoinHandle<Exit> {
        let options = Options {
            root: self.root.clone(),
            endpoint: self.endpoint.clone(),
            idle_timeout,
            trust_file: self.trust_file(),
            history_file: self.history_file(),
        };
        thread::spawn(move || serve(options, move |_| Ok(Arc::new(engine) as _)).unwrap())
    }

    pub fn history_file(&self) -> PathBuf {
        self.root.with_file_name("refactors").join("project")
    }

    pub fn trust_file(&self) -> PathBuf {
        self.root.with_file_name("trust").join("project")
    }

    pub fn connect(&self) -> Connection {
        self.connect_or_launch(Box::new(|| Ok(())))
    }

    pub fn connect_or_launch(&self, launch: LaunchDaemon) -> Connection {
        let (sender, events) = mpsc::channel();
        let client = Client::start(self.endpoint.clone(), "test", launch, move |event| {
            drop(sender.send(event))
        });
        Connection { client, events }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

pub struct Connection {
    pub client: Client,
    pub events: Receiver<ClientEvent>,
}

impl Connection {
    pub fn wait_for<T>(&self, mut pick: impl FnMut(ClientEvent) -> Option<T>) -> T {
        loop {
            if let Some(found) = pick(self.events.recv_timeout(WAIT).unwrap()) {
                return found;
            }
        }
    }

    pub fn wait_until_ready(&self) {
        self.wait_for(|event| match event {
            ClientEvent::Message(ServerMessage::Index {
                state: IndexState::Ready { .. },
            }) => Some(()),
            _ => None,
        });
    }

    pub fn response(&self) -> (u64, Response) {
        self.wait_for(|event| match event {
            ClientEvent::Message(ServerMessage::Response { id, response }) => Some((id, response)),
            _ => None,
        })
    }
}

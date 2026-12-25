use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, process};

use knockon_desktop::project::{Programs, Project};
use knockon_run::Editor;

pub const SERVICE: &str = "src/modules/users/services/users.ts";
pub const CONTROLLER: &str = "src/modules/users/controllers/users.ts";

/// The sample app as a project of its own.
pub struct Sandbox {
    pub root: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let root = env::temp_dir().join(format!("knockon-desk-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/nest-sample");
        let project = root.join("project");
        run(Command::new("cp").arg("-a").arg(&sample).arg(&project));
        let sandbox = Self { root };
        fs::write(sandbox.project().join(".gitignore"), "node_modules/\n").unwrap();
        sandbox.git(&["init", "--quiet", "--initial-branch", "main"]);
        sandbox.git(&["add", "--all"]);
        sandbox.git(&["commit", "--quiet", "--message", "first"]);
        sandbox
    }

    pub fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    pub fn copies(&self) -> PathBuf {
        self.root.join("copies")
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let mut git = Command::new("git");
        git.arg("-C").arg(self.project());
        git.args(["-c", "user.name=t", "-c", "user.email=t@localhost"]);
        run(git.args(arguments))
    }

    /// The folders that have an engine.
    pub fn engines(&self) -> Vec<String> {
        let engines = format!("knockon daemon {}", self.root.display());
        let found = Command::new("pgrep")
            .args(["--list-full", "--full", &engines])
            .output();
        let found = String::from_utf8(found.unwrap().stdout).unwrap();
        let folders = found.lines().filter_map(|line| line.rsplit_once('/'));
        folders.map(|(_, folder)| folder.to_owned()).collect()
    }

    /// Writes down how it was started, and is named like one that is known.
    fn editor(&self) -> PathBuf {
        let editor = self.root.join("webstorm");
        let script = "#!/bin/sh\nprintf '%s ' \"$@\" > \"$0.started\"\n";
        fs::write(&editor, script).unwrap();
        fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();
        editor
    }

    pub fn started_editor(&self) -> Option<String> {
        let started = fs::read_to_string(self.root.join("webstorm.started")).ok()?;
        (!started.is_empty()).then_some(started)
    }

    pub fn service(&self) -> String {
        fs::read_to_string(self.project().join(SERVICE)).unwrap()
    }

    pub fn opened(&self) -> Project {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let knockon = manifest.join("../target/debug/knockon");
        assert!(knockon.exists(), "build it first: cargo build");
        Project {
            root: self.project(),
            copies: self.copies(),
            programs: Programs {
                knockon: knockon.canonicalize().unwrap(),
                agent: manifest.join("tests/support/agent.sh"),
                claude: None,
                editor: Editor::parse(&self.editor().to_string_lossy()),
            },
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let engines = format!("knockon daemon {}", self.root.display());
        let _ = Command::new("pkill").arg("--full").arg(engines).status();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use knockon_git::{Change, Repository};

/// A throwaway repository that ignores the machine's own Git settings.
pub struct Sandbox {
    pub root: PathBuf,
    pub repository: Repository,
}

impl Sandbox {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("git-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let sandbox = Self {
            repository: Repository::new(root.clone()),
            root,
        };
        sandbox.git(&["init", "--quiet", "--initial-branch=main"]);
        for (key, value) in [
            ("user.name", "Ada"),
            ("user.email", "ada@example.com"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", ".git/hooks"),
            // Hostile settings: none of them may change what is read.
            ("color.ui", "always"),
            ("diff.noprefix", "true"),
            ("diff.external", "false"),
            ("diff.context", "0"),
            ("status.showUntrackedFiles", "no"),
            ("apply.whitespace", "error-all"),
        ] {
            sandbox.git(&["config", key, value]);
        }
        sandbox
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(arguments)
            .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z")
            .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")
            .output()
            .unwrap();
        let complaints = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {arguments:?}: {complaints}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    pub fn write(&self, name: &str, content: &str) {
        let file = self.root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join(name)).unwrap()
    }

    pub fn commit_all(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    pub fn change(&self, name: &str) -> Change {
        let status = self.repository.status().unwrap();
        let found = status.changes.into_iter();
        found
            .into_iter()
            .find(|change| change.path == Path::new(name))
            .unwrap_or_else(|| panic!("{name} is not changed"))
    }

    pub fn staged(&self, name: &str) -> String {
        self.git(&["show", &format!(":{name}")])
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

//! A file that somebody edits here. It is only written over the text that was read.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Larger files belong in a real editor.
const LARGEST: u64 = 1024 * 1024;
const BYTE_ORDER_MARK: &str = "\u{feff}";

pub struct TextFile {
    path: PathBuf,
    /// Exactly what was read or written last.
    known: Vec<u8>,
    has_mark: bool,
    has_windows_endings: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Yes,
    /// Somebody else wrote the file, and nothing was done.
    ChangedMeanwhile,
}

impl TextFile {
    /// Reads a file of a project, and gives its text with plain line endings.
    pub fn open(root: &Path, file: &str) -> Result<(Self, String), String> {
        let explain = |error: io::Error| format!("{file}: {error}");
        let path = root.join(file).canonicalize().map_err(explain)?;
        // Packages in a copy are the ones of the project itself.
        if !path.starts_with(root) {
            return Err(format!("{file} is outside of this folder"));
        }
        if fs::metadata(&path).map_err(explain)?.len() > LARGEST {
            return Err(format!("{file} is too large to edit here"));
        }
        let known = fs::read(&path).map_err(explain)?;
        let text = str::from_utf8(&known).map_err(|_| format!("{file} is not UTF-8 text"))?;
        let (text, has_mark) = match text.strip_prefix(BYTE_ORDER_MARK) {
            Some(text) => (text, true),
            None => (text, false),
        };
        let plain = text.replace("\r\n", "\n");
        let has_windows_endings = plain.len() != text.len();
        let is_mixed = has_windows_endings && plain.replace('\n', "\r\n") != text;
        if is_mixed || plain.contains('\r') {
            return Err(format!(
                "{file} mixes line endings, which would get lost here"
            ));
        }
        let file = Self {
            path,
            has_mark,
            has_windows_endings,
            known,
        };
        Ok((file, plain))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn has_changed(&self) -> bool {
        fs::read(&self.path).map_or(true, |now| now != self.known)
    }

    pub fn save(&mut self, text: &str) -> io::Result<Saved> {
        if self.has_changed() {
            return Ok(Saved::ChangedMeanwhile);
        }
        self.overwrite(text)?;
        Ok(Saved::Yes)
    }

    /// Writes the file whatever is in it now.
    pub fn overwrite(&mut self, text: &str) -> io::Result<()> {
        let mark = if self.has_mark { BYTE_ORDER_MARK } else { "" };
        let mut whole = format!("{mark}{text}");
        if self.has_windows_endings {
            whole = whole.replace('\n', "\r\n");
        }
        replace(&self.path, whole.as_bytes())?;
        self.known = whole.into_bytes();
        Ok(())
    }
}

/// The old file stays complete until the new one takes its place.
fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = OsString::from(".");
    name.push(file.file_name().unwrap_or_default());
    name.push(format!(".knockon-{}", std::process::id()));
    let temporary = file.with_file_name(name);
    let result = (|| {
        let mut options = OpenOptions::new();
        let mut output = options.write(true).create_new(true).open(&temporary)?;
        output.write_all(bytes)?;
        if let Ok(before) = fs::metadata(file) {
            output.set_permissions(before.permissions())?;
        }
        fs::rename(&temporary, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("knockon-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder.canonicalize().unwrap())
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_save_changes_only_the_text() {
        let folder = Folder::new("save");
        let path = folder.write("a.ts", "\u{feff}one\r\ntwo\r\n".as_bytes());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        let (mut file, text) = TextFile::open(&folder.0, "a.ts").unwrap();
        assert_eq!(text, "one\ntwo\n");
        assert_eq!(file.save("one\n2\n").unwrap(), Saved::Yes);
        assert_eq!(fs::read(&path).unwrap(), "\u{feff}one\r\n2\r\n".as_bytes());
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
        assert_eq!(file.save("three").unwrap(), Saved::Yes);
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn work_of_somebody_else_is_not_written_over() {
        let folder = Folder::new("meanwhile");
        let path = folder.write("a.ts", b"one");
        let (mut file, _) = TextFile::open(&folder.0, "a.ts").unwrap();
        fs::write(&path, "theirs").unwrap();
        assert_eq!(file.save("mine").unwrap(), Saved::ChangedMeanwhile);
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        fs::remove_file(&path).unwrap();
        assert_eq!(file.save("mine").unwrap(), Saved::ChangedMeanwhile);
        file.overwrite("mine").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn files_that_would_lose_something_are_refused() {
        let folder = Folder::new("refused");
        folder.write("mixed.ts", b"one\r\ntwo\n");
        folder.write("latin.ts", b"caf\xe9");
        folder.write("large.ts", &vec![b'a'; LARGEST as usize + 1]);
        let outside = Folder::new("outside");
        outside.write("a.ts", b"one");
        symlink(&outside.0, folder.0.join("node_modules")).unwrap();
        for (file, why) in [
            ("mixed.ts", "mixes line endings"),
            ("latin.ts", "not UTF-8"),
            ("large.ts", "too large"),
            ("node_modules/a.ts", "outside"),
            ("gone.ts", "No such file"),
        ] {
            let refusal = TextFile::open(&folder.0, file).err().unwrap();
            assert!(refusal.contains(why), "{refusal}");
        }
    }
}

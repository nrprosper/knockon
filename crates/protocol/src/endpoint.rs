use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Where the daemon of one project can be reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub directory: PathBuf,
    pub socket: PathBuf,
    pub lock: PathBuf,
    pub log: PathBuf,
    /// A name for the project that is safe in a file name.
    pub name: String,
}

impl Endpoint {
    pub fn new(runtime_directory: &Path, root: &Path) -> Self {
        let directory = runtime_directory.join("knockon");
        let name = format!("{:016x}", fnv1a(root.as_os_str().as_bytes()));
        Self {
            socket: directory.join(format!("{name}.sock")),
            lock: directory.join(format!("{name}.lock")),
            log: directory.join(format!("{name}.log")),
            directory,
            name,
        }
    }
}

// The standard hasher may change between Rust releases, which would hide a running daemon.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_published_fnv1a_values() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn each_project_gets_its_own_socket() {
        let runtime = Path::new("/run/user/1000");
        let first = Endpoint::new(runtime, Path::new("/work/a"));
        let second = Endpoint::new(runtime, Path::new("/work/b"));

        assert_ne!(first.socket, second.socket);
        assert_eq!(first, Endpoint::new(runtime, Path::new("/work/a")));
    }
}

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::fs::{Advice, fadvise};

/// Drops a file from the file cache, so the next read comes from the disk.
pub fn evict(path: &Path) -> io::Result<()> {
    let file = File::open(path)?;
    file.sync_all()?;
    fadvise(&file, 0, None, Advice::DontNeed)?;
    Ok(())
}

/// How long the disk alone needs to read a whole file.
pub fn read_time(path: &Path) -> io::Result<Duration> {
    evict(path)?;
    let mut file = File::open(path)?;
    let mut buffer = vec![0; 128 * 1024];
    let started = Instant::now();
    while file.read(&mut buffer)? > 0 {}
    Ok(started.elapsed())
}

use std::{fs, io};

pub struct Usage {
    pub settled_mb: u64,
    pub peak_mb: u64,
}

/// Memory of a process and everything it started. Shared pages count once.
pub fn of_tree(pid: u32) -> io::Result<Usage> {
    let mut usage = Usage {
        settled_mb: 0,
        peak_mb: 0,
    };
    let mut pending = vec![pid];
    while let Some(pid) = pending.pop() {
        usage.settled_mb += field(&format!("/proc/{pid}/smaps_rollup"), "Pss:")? / 1024;
        usage.peak_mb += field(&format!("/proc/{pid}/status"), "VmHWM:")? / 1024;
        for thread in fs::read_dir(format!("/proc/{pid}/task"))? {
            let children = fs::read_to_string(thread?.path().join("children"))?;
            pending.extend(
                children
                    .split_whitespace()
                    .filter_map(|child| child.parse::<u32>().ok()),
            );
        }
    }
    Ok(usage)
}

fn field(file: &str, name: &str) -> io::Result<u64> {
    fs::read_to_string(file)?
        .lines()
        .find_map(|line| {
            line.strip_prefix(name)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| io::Error::other(format!("{file} has no {name}")))
}

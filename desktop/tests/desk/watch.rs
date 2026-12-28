use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::base::async_util::{Receiver, unbounded};
use knockon_desktop::project::Engine;
use knockon_desktop::watch::{Engines, Folder, News, Watch};
use knockon_git::Repository;

use crate::sandbox::Sandbox;

fn next_edits(news: &Receiver<News>) -> usize {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        match news.try_recv() {
            Ok(News::Changed(patch)) => return patch.files.len(),
            Ok(News::Failed(reason)) => panic!("{reason}"),
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    panic!("no edits were announced");
}

/// An engine that takes a while to start, as on a large project.
fn late(sandbox: &Sandbox) -> PathBuf {
    let program = sandbox.root.join("late.sh");
    let knockon = sandbox.opened().programs.knockon;
    let script = format!("#!/bin/sh\nsleep 1\nexec {} \"$@\"\n", knockon.display());
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    program
}

#[test]
fn an_edit_from_before_the_engine_was_there_is_seen() {
    let sandbox = Sandbox::new("early");
    let (sender, news) = unbounded();
    let folder = Folder::Project(Repository::new(sandbox.project()));
    let engines = Engines {
        knockon: late(&sandbox),
        shared: Engine::default(),
        own: Engine::default(),
    };
    let _watch = Watch::start(folder, engines.clone(), sender);
    assert_eq!(next_edits(&news), 0);
    fs::write(sandbox.project().join("early.ts"), "export {};\n").unwrap();
    assert_eq!(next_edits(&news), 1);
    fs::write(sandbox.project().join("later.ts"), "export {};\n").unwrap();
    assert_eq!(next_edits(&news), 2);
    engines.shared.stop();
}

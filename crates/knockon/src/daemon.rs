use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{env, io};

use knockon_client::{runtime_directory, state_directory};
use knockon_daemon::{Exit, Options, serve};
use knockon_engine::CodeEngine;
use knockon_engine::native::NativeEngine;
use knockon_protocol::Endpoint;

const DEFAULT_IDLE_MINUTES: u64 = 30;

pub fn run(root: PathBuf) -> io::Result<()> {
    // Leaving the terminal's session keeps the daemon alive after the terminal closes.
    let _ = rustix::process::setsid();
    let endpoint = Endpoint::new(&runtime_directory(), &root);
    let state = state_directory().ok_or_else(|| io::Error::other("HOME isn't set"))?;
    let options = Options {
        trust_file: state.join("knockon/trust").join(&endpoint.name),
        history_file: state.join("knockon/refactors").join(&endpoint.name),
        root: root.clone(),
        endpoint,
        idle_timeout: idle_timeout()?,
    };
    let exit = serve(options, move |on_progress| {
        let engine = NativeEngine::start(&crate::engine::executable()?, &root, &on_progress)?;
        Ok(Arc::new(engine) as Arc<dyn CodeEngine>)
    })?;
    if exit == Exit::AlreadyRunning {
        eprintln!("knockon: a daemon already serves this project");
    }
    Ok(())
}

fn idle_timeout() -> io::Result<Duration> {
    let Some(minutes) = env::var_os("KNOCKON_IDLE_MINUTES") else {
        return Ok(Duration::from_secs(DEFAULT_IDLE_MINUTES * 60));
    };
    minutes
        .to_str()
        .and_then(|text| text.parse().ok())
        .map(|minutes: u64| Duration::from_secs(minutes.saturating_mul(60)))
        .ok_or_else(|| io::Error::other("KNOCKON_IDLE_MINUTES must be a whole number"))
}

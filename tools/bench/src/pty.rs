use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags, open};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

const FRAME_END: &[u8] = b"\x1b[?2026l";
const TIMEOUT: Duration = Duration::from_secs(10);

/// A program running in its own pseudo-terminal.
pub struct Terminal {
    pub child: Child,
    pub started: Instant,
    input: File,
    output: Receiver<(Instant, Vec<u8>)>,
    pending: Vec<u8>,
}

impl Terminal {
    pub fn start(command: &mut Command) -> io::Result<Self> {
        let controller = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
        grantpt(&controller)?;
        unlockpt(&controller)?;
        let size = Winsize {
            ws_row: 40,
            ws_col: 120,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&controller, size)?;
        let name = ptsname(&controller, Vec::new())?;
        let terminal: OwnedFd = open(
            name.as_c_str(),
            OFlags::RDWR | OFlags::NOCTTY,
            Mode::empty(),
        )?;

        command
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(terminal.try_clone()?))
            .stdout(Stdio::from(terminal.try_clone()?))
            .stderr(Stdio::from(terminal));
        let input = File::from(controller);
        let mut reader = input.try_clone()?;
        let (sender, output) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0; 64 * 1024];
            while let Ok(read) = reader.read(&mut buffer) {
                if read == 0
                    || sender
                        .send((Instant::now(), buffer[..read].to_vec()))
                        .is_err()
                {
                    return;
                }
            }
        });
        let started = Instant::now();
        let child = command.spawn()?;
        // Otherwise this process would keep the terminal open after the program exits.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(Self {
            child,
            started,
            input,
            output,
            pending: Vec::new(),
        })
    }

    pub fn press(&mut self, key: &str) -> io::Result<Instant> {
        let pressed = Instant::now();
        self.input.write_all(key.as_bytes())?;
        Ok(pressed)
    }

    /// Waits for a complete frame that contains `text`, and returns when it arrived.
    pub fn frame_with(&mut self, text: &str) -> io::Result<Instant> {
        self.frame_with_any(&[text])
    }

    pub fn next_frame(&mut self) -> io::Result<Instant> {
        self.frame_with_any(&["\x1b"])
    }

    pub fn frame_with_any(&mut self, texts: &[&str]) -> io::Result<Instant> {
        let deadline = Instant::now() + TIMEOUT;
        let mut arrived = Instant::now();
        loop {
            while let Some(end) = find(&self.pending, FRAME_END) {
                let frame: Vec<_> = self.pending.drain(..end + FRAME_END.len()).collect();
                let is_wanted = |text: &&str| find(&frame, text.as_bytes()).is_some();
                if texts.iter().any(is_wanted) {
                    return Ok(arrived);
                }
            }
            match self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok((instant, bytes)) => {
                    arrived = instant;
                    self.pending.extend(bytes);
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::other(format!(
                        "no frame showed {texts:?} in time"
                    )));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("the program closed its terminal"));
                }
            }
        }
    }

    pub fn settle(&mut self, pause: Duration) {
        thread::sleep(pause);
        while self.output.try_recv().is_ok() {}
        self.pending.clear();
    }

    pub fn quit(mut self) -> io::Result<()> {
        self.press("q")?;
        let deadline = Instant::now() + TIMEOUT;
        while self.child.try_wait()?.is_none() {
            if Instant::now() > deadline {
                self.child.kill()?;
                return Err(io::Error::other("knockon did not quit"));
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

// A failed benchmark must not leave the program running.
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn find(bytes: &[u8], wanted: &[u8]) -> Option<usize> {
    bytes
        .windows(wanted.len())
        .position(|window| window == wanted)
}

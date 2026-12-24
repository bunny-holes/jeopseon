//! Ending a task together with everything it started.
//!
//! Ctrl-C reaches every program of a terminal, but `kill`, a closed terminal and a tool that gives up on a command tell
//! only the task: cargo and its compilers would go on. So the task runs in a second process, in a process group of its
//! own with all it starts, and the first one waits for it and ends the whole group when it is told to end.

use std::env;
use std::io;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Command, ExitCode};
use std::thread;

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// The name the second process is started under. Its environment would tell a task that a test of this one starts too.
const INNER: &str = "xtask, at work";

/// Does `run` in the second process and gives how it ended.
pub(crate) fn with_all_it_starts(run: impl FnOnce() -> ExitCode) -> ExitCode {
    if env::args_os().next().is_some_and(|name| name == INNER) {
        return run();
    }
    match watch() {
        Ok(code) => code,
        Err(error) => {
            tracing::warn!(%error, "the task runs without a process group of its own");
            run()
        }
    }
}

fn watch() -> io::Result<ExitCode> {
    // From here on a signal is kept until there is a group to pass it to.
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGTERM])?;
    let mut task = Command::new(env::current_exe()?)
        .arg0(INNER)
        .args(env::args_os().skip(1))
        .process_group(0)
        .spawn()?;
    let group = format!("-{}", task.id());
    thread::spawn(move || {
        for told in 0.. {
            if signals.forever().next().is_none() {
                return;
            }
            // The first asks. A second comes from somebody who does not wait.
            let how = if told == 0 { "TERM" } else { "KILL" };
            // It fails only when the group has ended by itself.
            let _ = Command::new("kill")
                .args(["-s", how, "--", &group])
                .status();
        }
    });
    let status = task.wait()?;
    // As a shell says it of a program that a signal ended.
    let code = status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal));
    Ok(ExitCode::from(
        code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1),
    ))
}

//! What the person's shell says about where programs are.

use std::env;
use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::{given, joined};

/// What launchd gives an app that it starts.
const LAUNCHD: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// How long an app waits for the shell.
const PATIENCE: Duration = Duration::from_secs(4);
/// How long the shell is listened to. One that is still at it then waits for something that does not come.
const GIVEN_UP: Duration = Duration::from_mins(1);

/// Where installers put programs without telling the shell.
const USUAL: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
const USUAL_AT_HOME: [&str; 4] = [".local/bin", ".cargo/bin", ".bun/bin", ".volta/bin"];

/// The shell becomes `printf`, so nothing that it does on its way out comes after the answer.
const SAY: &str = r#"exec /usr/bin/printf '\000PATH\000%s\000' "$PATH""#;
const MARK: &[u8] = b"\0PATH\0";
/// A shell that has written more is not going to answer.
const MOST: usize = 1 << 20;

/// What the shell says and then the usual places, or these alone as long as it has not answered. None when there is
/// nothing to ask, because the app was given another `PATH` than that of launchd.
pub(crate) fn path() -> Option<&'static OsStr> {
    static ASKED: OnceLock<Option<&Asked>> = OnceLock::new();
    static MEANWHILE: OnceLock<OsString> = OnceLock::new();
    let asked = ASKED.get_or_init(|| {
        doubted(&given()).then(|| {
            let shell = env::var_os("SHELL").map(PathBuf::from);
            let shell = shell.filter(|shell| shell.is_absolute());
            Asked::now(shell.unwrap_or_else(|| "/bin/zsh".into()), home())
        })
    });
    let said = (*asked)?.within(PATIENCE);
    Some(said.unwrap_or_else(|| MEANWHILE.get_or_init(|| with_the_usual(OsStr::new("")))))
}

/// Whether this is the `PATH` of an app that was not started from a shell.
fn doubted(given: &OsStr) -> bool {
    given.is_empty() || given == LAUNCHD
}

fn home() -> PathBuf {
    env::home_dir().unwrap_or_else(|| "/".into())
}

/// The folders that the shell has said, then the usual ones, then what the app was given.
fn with_the_usual(said: &OsStr) -> OsString {
    let home = home();
    let usual = USUAL.map(PathBuf::from).into_iter();
    let at_home = USUAL_AT_HOME.into_iter().map(|folder| home.join(folder));
    let given = given();
    joined(
        env::split_paths(said)
            .chain(usual)
            .chain(at_home)
            .chain(env::split_paths(&given)),
    )
}

/// A shell that was asked.
struct Asked {
    since: Instant,
    /// Empty until the shell has answered, and none in it when it is not going to.
    path: OnceLock<Option<OsString>>,
    waiting: Mutex<()>,
    come: Condvar,
}

impl Asked {
    /// An app asks once, so this is never given back.
    fn now(shell: PathBuf, home: PathBuf) -> &'static Self {
        let asked: &Self = Box::leak(Box::new(Self {
            since: Instant::now(),
            path: OnceLock::new(),
            waiting: Mutex::new(()),
            come: Condvar::new(),
        }));
        thread::spawn(move || {
            let said = ask(&shell, &home, GIVEN_UP);
            let took = asked.since.elapsed();
            if said.is_none() || took > PATIENCE {
                let (shell, answered) = (shell.display(), said.is_some());
                tracing::warn!(%shell, answered, ?took, "without the PATH of the shell only the usual places were searched");
            }
            asked
                .path
                .get_or_init(|| said.map(|said| with_the_usual(&said)));
            // Whoever is about to wait has looked for the answer under this lock.
            drop(asked.waiting.lock());
            asked.come.notify_all();
        });
        asked
    }

    /// The answer, if it is there or comes before this long after the shell was asked.
    fn within(&self, patience: Duration) -> Option<&OsStr> {
        let waiting = self.waiting.lock();
        let waiting = waiting.unwrap_or_else(PoisonError::into_inner);
        let left = patience.saturating_sub(self.since.elapsed());
        let unknown = |(): &mut ()| self.path.get().is_none();
        drop(self.come.wait_timeout_while(waiting, left, unknown));
        self.path.get()?.as_deref()
    }
}

/// The `PATH` of the shell, as a terminal has it.
fn ask(shell: &Path, home: &Path, patience: Duration) -> Option<OsString> {
    let mut asked = Command::new(shell)
        .args(["-ilc", SAY])
        .current_dir(home)
        // An interactive shell takes the terminal, if there is one. From a group of its own it cannot.
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = asked.stdout.take()?;
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        let mut said = Vec::new();
        let mut more = [0; 4096];
        // Not until it is closed: what the shell has started in the background can hold it open.
        while let Ok(read @ 1..) = out.read(&mut more) {
            said.extend_from_slice(&more[..read]);
            if let Some(path) = answer(&said) {
                // Nobody waits any more when it took too long.
                let _ = tell.send(OsString::from_vec(path.to_vec()));
                return;
            }
            if said.len() > MOST {
                return;
            }
        }
    });
    let path = told.recv_timeout(patience).ok();
    // It has answered, or it is not going to.
    let _ = asked.kill();
    let _ = asked.wait();
    path.filter(|path| !path.is_empty())
}

/// What stands behind the mark, once all of it is there.
fn answer(said: &[u8]) -> Option<&[u8]> {
    let at = said.windows(MARK.len()).position(|part| part == MARK)?;
    let path = &said[at + MARK.len()..];
    let end = path.iter().position(|&byte| byte == 0)?;
    Some(&path[..end])
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Instant;

    use super::*;

    /// A home with this script for a shell.
    fn shell(script: &str) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("a folder for the test");
        let shell = home.path().join("a shell");
        fs::write(&shell, script).expect("a file");
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).expect("it may be run");
        (home, shell)
    }

    /// What a shell answers that is this script, and how long that took.
    fn asked(script: &str, patience: Duration) -> (Option<OsString>, Duration) {
        let (home, shell) = shell(script);
        let start = Instant::now();
        (ask(&shell, home.path(), patience), start.elapsed())
    }

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn what_a_shell_writes_besides_and_leaves_running_does_not_matter() {
        let (path, took) = asked(
            "#!/bin/sh\necho Welcome\n/bin/sleep 20 &\n\
             PATH=\"$PWD/my tools:/bin\"\nexport PATH\nexec /bin/sh -c \"$2\"\n",
            LONG,
        );
        let path = path.expect("an answer").into_string().expect("text");
        assert!(path.ends_with("/my tools:/bin"), "{path}");
        assert!(took < Duration::from_secs(15), "{took:?}");
    }

    #[test]
    fn a_shell_that_ends_without_an_answer_is_not_waited_for() {
        for script in [
            "#!/bin/sh\necho 'Unknown option: -ilc'\nexit 1\n",
            "#!/bin/sh\nunset PATH\nexec /bin/sh -c 'PATH=; '\"$2\"\n",
        ] {
            let (path, took) = asked(script, LONG);
            assert_eq!(path, None, "{script}");
            assert!(took < Duration::from_secs(15), "{took:?}");
        }
        assert_eq!(ask(Path::new("/no/such/shell"), Path::new("/"), LONG), None);
    }

    #[test]
    fn a_shell_that_does_not_end_is_given_up() {
        let (path, took) = asked(
            "#!/bin/sh\nexec /bin/sleep 20\n",
            Duration::from_millis(100),
        );
        assert_eq!(path, None);
        assert!(took < Duration::from_secs(15), "{took:?}");
    }

    #[test]
    fn an_answer_counts_once_it_is_whole() {
        assert_eq!(answer(b"Welcome\n\0PATH\0/bin:/usr/b"), None);
        assert_eq!(answer(b"Welcome\n\0PATH\0/bin\0"), Some(&b"/bin"[..]));
    }

    #[test]
    fn who_does_not_wait_any_longer_gets_the_answer_once_it_has_come() {
        let (home, shell) = shell(
            "#!/bin/sh\nwhile [ ! -e go ]; do /bin/sleep 0.1; done\n\
             PATH=/tools\nexport PATH\nexec /bin/sh -c \"$2\"\n",
        );
        let asked = Asked::now(shell, home.path().to_owned());
        let patience = Duration::from_millis(200);
        assert_eq!(asked.within(patience), None);
        let start = Instant::now();
        assert_eq!(asked.within(patience), None);
        assert!(start.elapsed() < Duration::from_secs(2), "it waits again");

        fs::write(home.path().join("go"), "").expect("a file");
        let path = asked.within(LONG).expect("an answer");
        assert_eq!(env::split_paths(path).next(), Some("/tools".into()));
        assert!(
            start.elapsed() < LONG / 2,
            "it waits though the answer is there"
        );
    }

    #[test]
    fn only_the_path_of_launchd_is_doubted() {
        for given in ["", LAUNCHD] {
            assert!(doubted(OsStr::new(given)), "{given}");
        }
        assert!(!doubted(OsStr::new("/opt/homebrew/bin:/usr/bin:/bin")));
    }
}

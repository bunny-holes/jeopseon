//! Finds and starts the programs a person's terminal finds, from an app that was opened from the Dock.
//!
//! An app that is opened from the Dock, from Finder or at login gets the `PATH` of launchd: four folders of macOS
//! itself. What the person has installed with Homebrew, mise, nvm or bun is not on it. Their terminal finds it because
//! their shell says where it is, so on macOS this crate asks that shell.
//!
//! ```no_run
//! // The `git` of the person's terminal. It finds there what it starts itself, such as `gh`.
//! let status = jeopseon_programs::command("git").arg("status").output()?;
//! println!("{}", String::from_utf8_lossy(&status.stdout));
//!
//! if jeopseon_programs::find("ffmpeg").is_none() {
//!     println!("FFmpeg is not installed");
//! }
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # When the shell is asked
//!
//! Once, when [`path`], [`find`] or [`command`] is first called, and only when the app was given the `PATH` of
//! launchd. Any other comes from a shell or from the person, and is taken as it is.
//!
//! The shell takes as long as it takes to open a terminal: some tenths of a second, and seconds on a computer that has
//! much to do. Who asks meanwhile waits for it, but not longer than four seconds from the start. Then they get the
//! usual places below, and what the shell says as soon as it has said it. An app that must not wait asks when it
//! starts, from a thread of its own:
//!
//! ```no_run
//! std::thread::spawn(jeopseon_programs::path);
//! ```
//!
//! # When it is asked again
//!
//! When a program is not found, and one of the files that zsh and bash read has changed since: `.zshrc` and the like
//! in the home folder, `/etc/paths` and the like. Somebody who is told that a program is missing installs it, the
//! installer writes its line, and the next time the app looks it is there. Who looks for it waits for the answer as
//! the first time. Everybody else goes on with what the shell said before. A program that stays missing costs a look
//! at these files.
//!
//! # What it is asked
//!
//! The shell that `SHELL` names is started as a terminal starts it, as a login shell and interactive (`-ilc`), in the
//! home folder. One that is not interactive does not read `.zshrc`, where most installers write their line. It is
//! asked for its `PATH` and nothing else, and what it or its configuration writes besides is passed over. zsh and bash
//! answer; a shell that does not know these words, as tcsh, does not. It has no terminal, also when the app has one: an
//! interactive shell would take that, or stop until it gets it.
//!
//! After what the shell says come the usual places of programs, for what an installer has put there without telling
//! the shell: `/opt/homebrew/bin`, `/usr/local/bin`, and in the home folder `.local/bin`, `.cargo/bin`, `.bun/bin` and
//! `.volta/bin`. Without an answer they are all there is beside the `PATH` of launchd. The log has a warning then.
//!
//! # When it ends
//!
//! A shell can wait for something that does not come. After a minute it is ended with all that it has started, and so
//! is one whose app has ended meanwhile, also by force. What a shell that has answered leaves running goes on.
//!
//! # When it starts a program that asks
//!
//! A line in `.zshenv` can start a program with this crate in it. That would ask the shell again, which would start it
//! again, and so on without end. So the shell that is asked has `JEOPSEON_ASKS_FOR_PATH` in its environment, and a
//! program that finds it there asks nobody: it searches what there is without an answer. The configuration can look for
//! it too, and leave out what only a person needs.
//!
//! # What is never searched
//!
//! An entry that is no whole path, such as `.`, is left out: an app would run what lies in the folder it happens to
//! work in, which can be somebody else's project.
//!
//! # On each platform
//!
//! | | macOS | Windows | Linux and the rest |
//! | --- | --- | --- | --- |
//! | [`path`] | What the shell says, if the app was given the `PATH` of launchd | What the app was given | What the app was given |
//! | [`find`] | A file that may be run | A file with an ending of `PATHEXT`, as `npx.cmd` | A file that may be run |
//! | [`command`] | | Without a console window | |
//!
//! # What it is
//!
//! A Rust implementation written here, on the standard library, and on macOS on `nix` for one call of the system.
//! `which` finds a program on a `PATH` it is given, and does not ask the shell. Tauri's `fix-path-env` asks it, and
//! changes the environment of the running process, which is not safe once that has threads.

use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
mod shell;

/// The folders that programs are looked for in, as a `PATH` for what the app starts.
///
/// It can wait for the person's shell [when that has to be asked](self#when-the-shell-is-asked), and say something
/// else once the shell has answered, or was asked again.
pub fn path() -> &'static OsStr {
    static GIVEN: OnceLock<OsString> = OnceLock::new();
    #[cfg(target_os = "macos")]
    if let Some(said) = shell::path() {
        return said;
    }
    GIVEN.get_or_init(|| joined(env::split_paths(&given())))
}

/// What the app was given.
fn given() -> OsString {
    env::var_os("PATH").unwrap_or_default()
}

/// Where the program of this name is: the first on the [`path`] that can be run. For a name that is a path itself, as
/// `/bin/ls` or `bin/tool`, that file, if it can be run.
///
/// When there is none, the shell may be [asked again](self#when-it-is-asked-again).
pub fn find(program: impl AsRef<OsStr>) -> Option<PathBuf> {
    let program = program.as_ref();
    if Path::new(program).components().count() > 1 {
        return can_run(Path::new(program)).then(|| program.into());
    }
    let before = path();
    find_in(before, program).or_else(|| {
        #[cfg(target_os = "macos")]
        shell::look_again();
        // Another thread may have asked for the same reason.
        let now = path();
        (now != before).then(|| find_in(now, program)).flatten()
    })
}

/// A program ready to start: [found](find) where the person's terminal finds it, and with the [`path`] for what it
/// starts itself. On Windows it opens no console window.
///
/// When it is not found the name stays, and starting it fails with [`NotFound`](std::io::ErrorKind::NotFound).
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    let mut command = Command::new(find(program).as_deref().map_or(program, Path::as_os_str));
    command.env("PATH", path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The folders as a `PATH`: each once, and only whole paths.
fn joined(folders: impl Iterator<Item = PathBuf>) -> OsString {
    let mut seen = HashSet::new();
    let folders = folders.filter(|folder| {
        // One that has the separator in its name cannot be said in a `PATH`.
        folder.is_absolute() && env::join_paths([folder]).is_ok() && seen.insert(folder.clone())
    });
    env::join_paths(folders).unwrap_or_default()
}

fn find_in(path: &OsStr, program: &OsStr) -> Option<PathBuf> {
    let endings = cfg!(windows)
        .then(|| env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned()));
    let names = names(program, endings.as_deref());
    env::split_paths(path)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|file| can_run(file))
}

/// What the file of a program can be called. Where `endings` tell a program, as `.EXE;.CMD` on Windows, it has one of
/// them: beside `npx.cmd` lies a file `npx` that is for the shells of Unix.
fn names(program: &OsStr, endings: Option<&str>) -> Vec<OsString> {
    let Some(endings) = endings else {
        return vec![program.to_owned()];
    };
    let endings = endings.split(';').filter(|ending| ending.len() > 1);
    let name = program.to_string_lossy().to_lowercase();
    if endings
        .clone()
        .any(|ending| name.ends_with(&ending.to_lowercase()))
    {
        return vec![program.to_owned()];
    }
    let with = |ending| {
        let mut name = program.to_owned();
        name.push(ending);
        name
    };
    endings.map(with).collect()
}

fn can_run(file: &Path) -> bool {
    file.metadata().is_ok_and(|found| {
        #[cfg(unix)]
        let may = {
            use std::os::unix::fs::PermissionsExt as _;
            found.permissions().mode() & 0o111 != 0
        };
        #[cfg(not(unix))]
        let may = true;
        found.is_file() && may
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_paths_are_searched_and_each_once() {
        let given = ["/tools", ".", "", "bin", "/bin", "/tools", "/bin/"].map(PathBuf::from);
        let path = joined(given.into_iter());
        let folders: Vec<PathBuf> = env::split_paths(&path).collect();
        if cfg!(unix) {
            assert_eq!(folders, ["/tools", "/bin"].map(PathBuf::from));
        } else {
            assert_eq!(folders, [""].map(PathBuf::from), "no drive, no whole path");
        }
    }

    #[test]
    fn a_program_of_windows_has_an_ending() {
        let called = |program: &str| names(OsStr::new(program), Some(".COM;.EXE;.CMD;"));
        assert_eq!(called("npx"), ["npx.COM", "npx.EXE", "npx.CMD"]);
        assert_eq!(called("npx.cmd"), ["npx.cmd"]);
        assert_eq!(
            called("tool.v2"),
            ["tool.v2.COM", "tool.v2.EXE", "tool.v2.CMD"]
        );
        assert_eq!(names(OsStr::new("npx"), None), ["npx"]);
    }
}

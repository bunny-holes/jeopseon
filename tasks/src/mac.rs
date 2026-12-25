//! An app for this Mac from what cargo built: put together, signed, and in the place of the one before.
//!
//! macOS keeps what a person allowed an app, as Accessibility, for its bundle identifier and the certificate it is
//! signed with. So an app that needs any of it is opened as a bundle while it is developed too, signed with the same
//! certificate after every build.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use jeopseon_tasks::{Outcome, Tasks, mac};
//!
//! fn dev(tasks: &Tasks, _words: &[&str]) -> Outcome {
//!     tasks.build(&["--workspace", "--bin", "app"])?;
//!     let place = "target/debug/App.app";
//!
//!     let app = mac::App::beside(place)?;
//!     app.copy("target/debug/app", "Contents/MacOS/app")?;
//!     app.copy("macos/Info.plist", "Contents/Info.plist")?;
//!     app.icon("assets/icon.svg", "Contents/Resources/App.icns")?;
//!     let certificates = mac::identities("Apple Development")?;
//!     let mine = certificates.first().ok_or("no certificate for Apple Development")?;
//!     app.sign(&mine.hash, &[])?;
//!
//!     if !app.is_in_place() {
//!         mac::Running::of("org.example.app")?
//!             .opened_from(place)
//!             .quit(Duration::from_secs(15))?;
//!         app.put_in_place()?;
//!     }
//!     mac::open(place, &["APP_"])?;
//!     Ok(())
//! }
//! ```
//!
//! Until [`App::put_in_place`] the app that is there stays as it was, whatever fails: a copy, a signature, or the task
//! itself, ended in the middle.
//!
//! # On another system
//!
//! It compiles there too, so that the tasks of an app for several systems need no condition of the compiler, and
//! answers [`Error::Unsupported`]. A task asks `cfg!(target_os = "macos")` before it.
//!
//! # What it is
//!
//! A Rust implementation written here, over the tools that come with macOS: `codesign`, `security`, `sips`,
//! `iconutil`, `open`, and `AppKit` through `osascript`. Nothing else has to be installed.

mod app;
mod running;

use std::env;
use std::ffi::OsStr;
use std::io::{self, IsTerminal as _, Write as _};
use std::iter;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::tasks::show;
use crate::{Error, command, failed};

pub use app::App;
pub use running::Running;

/// A certificate in the keychain that code can be signed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The certificate's SHA-1, which [`App::sign`] takes. Two certificates can have the same name.
    pub hash: String,
    /// What it is for, whose it is and the team, as `Apple Development: Somebody (ABCDE12345)`.
    pub name: String,
}

/// The certificates that code can be signed with on this Mac and whose names begin with `kind`, as
/// `Apple Development`, in the order the keychain has them. There can be several, one for each team. Sign with the
/// same one every time: with another one macOS asks the person again for all the app had been allowed.
///
/// # Errors
///
/// When the keychain cannot be asked.
pub fn identities(kind: &str) -> Result<Vec<Identity>, Error> {
    on_a_mac()?;
    let mut security = command("/usr/bin/security");
    let listed = run(security.args(["find-identity", "-v", "-p", "codesigning"]))?;
    Ok(listed_of(kind, &String::from_utf8_lossy(&listed.stdout)))
}

/// Reads lines such as `  1) <hash> "Apple Development: Somebody (ABCDE12345)"`. One that is in two keychains is
/// listed twice.
fn listed_of(kind: &str, listed: &str) -> Vec<Identity> {
    let mut found: Vec<Identity> = Vec::new();
    for line in listed.lines() {
        let Some((hash, name)) = line
            .split_once(") ")
            .and_then(|(_, identity)| identity.split_once(" \""))
            .and_then(|(hash, name)| Some((hash, name.strip_suffix('"')?)))
        else {
            continue;
        };
        let of_the_kind = name.split_once(": ").is_some_and(|(of, _)| of == kind);
        if of_the_kind && found.iter().all(|known| known.hash != hash) {
            found.push(Identity {
                hash: hash.to_owned(),
                name: name.to_owned(),
            });
        }
    }
    found
}

/// Opens the app at `place` as the Dock does. Of the environment this task runs in, where a shell, an editor or an
/// agent has set what is for itself, it gets only the variables whose names begin with one of `passes`, as `APP_`.
///
/// For a person at a terminal it comes to the front. For anybody else who runs the task, as an agent or a script, it
/// opens behind the windows that somebody may be working in.
///
/// # Errors
///
/// When macOS does not open it.
pub fn open(place: impl AsRef<Path>, passes: &[&str]) -> Result<(), Error> {
    on_a_mac()?;
    let its_own = env::vars_os().filter(|(name, _)| {
        let name = name.to_string_lossy();
        passes.iter().any(|start| name.starts_with(start))
    });
    // `open` gives its own environment to the app, on top of the one every app gets from macOS.
    let mut open = Command::new("/usr/bin/open");
    open.env_clear().envs(its_own);
    if !io::stdin().is_terminal() {
        open.arg("-g");
    }
    show_and_run(open.arg(place.as_ref()))
}

/// Whether the tools are there. Everything in here begins with it.
fn on_a_mac() -> Result<(), Error> {
    if cfg!(target_os = "macos") {
        Ok(())
    } else {
        Err(Error::Unsupported)
    }
}

/// Shows a tool with its words and runs it.
fn show_and_run(tool: &mut Command) -> Result<(), Error> {
    let words: Vec<_> = tool.get_args().map(OsStr::to_string_lossy).collect();
    let words: Vec<&str> = words.iter().map(|word| &**word).collect();
    show(&tool.get_program().to_string_lossy(), &words);
    run(tool)?;
    Ok(())
}

/// Runs a tool and gives what it wrote.
fn run(tool: &mut Command) -> Result<Output, Error> {
    let ended = tool.stdin(Stdio::null()).output();
    well(tool, ended)
}

/// What a tool wrote that ended well. A person sees what it says only when it did not.
fn well(tool: &Command, ended: io::Result<Output>) -> Result<Output, Error> {
    let words = iter::once(tool.get_program()).chain(tool.get_args());
    let words: Vec<_> = words.map(OsStr::to_string_lossy).collect();
    let output = ended.map_err(failed(format!("run {}", words[0])))?;
    if output.status.success() {
        return Ok(output);
    }
    // Nobody is left to tell when stderr is gone.
    let _ = io::stderr().lock().write_all(&output.stderr);
    Err(Error::Failed {
        command: words.join(" "),
        status: output.status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_certificates_of_one_kind_are_picked_from_the_list() {
        let listed = "  1) 5E1F0A7C3B9D2846E0C7A15F9B3D6824AC70E51B \"Apple Development: Some Body (ABCDE12345)\"\n  \
                      2) B7D40C9265F81A3E7C02D9B4E6135FA8071C8E2D \"Developer ID Application: Some Body (FGHIJ67890)\"\n  \
                      3) 5E1F0A7C3B9D2846E0C7A15F9B3D6824AC70E51B \"Apple Development: Some Body (ABCDE12345)\"\n  \
                      4) 2C96E3F4180B75DA94C1E86F3702BD5A6E9F0817 \"Apple Development: Some Body (KLMNO13579)\"\n     \
                      4 valid identities found\n";
        let of = |kind| {
            let found = listed_of(kind, listed).into_iter();
            found.map(|one| (one.hash, one.name)).collect::<Vec<_>>()
        };
        let one = |hash: &str, name: &str| (hash.to_owned(), name.to_owned());
        assert_eq!(
            of("Apple Development"),
            [
                one(
                    "5E1F0A7C3B9D2846E0C7A15F9B3D6824AC70E51B",
                    "Apple Development: Some Body (ABCDE12345)"
                ),
                one(
                    "2C96E3F4180B75DA94C1E86F3702BD5A6E9F0817",
                    "Apple Development: Some Body (KLMNO13579)"
                ),
            ]
        );
        assert_eq!(of("Developer ID Application").len(), 1);
        assert_eq!(of("Apple"), []);
    }
}

//! The tasks of an app's `cargo xtask`: the same words in every repository, and build output that stays warm and small.
//!
//! ```no_run
//! use std::process::ExitCode;
//!
//! use jeopseon_tasks::Tasks;
//!
//! fn main() -> ExitCode {
//!     Tasks::new("The app's developer commands.")
//!         .always(&["--features", "app/frame-times"])
//!         .limit(12 << 30)
//!         .task("dev", "[--release]", "Builds the app and opens it.", |tasks, _words| {
//!             tasks.build(&["-p", "app"])?;
//!             tasks.program("open", &["target/debug/App.app"])?;
//!             Ok(())
//!         })
//!         .main()
//! }
//! ```
//!
//! with the alias in `.cargo/config.toml` that makes it `cargo xtask`, and in `Cargo.toml` a profile that keeps the tasks
//! apart from what they build, so that a task starts while another cargo compiles:
//!
//! ```toml
//! [alias]
//! xtask = "run --quiet --locked --profile xtask --package xtask --"
//!
//! [profile.xtask]
//! inherits = "dev"
//! debug = false
//! incremental = false
//! ```
//!
//! # The words
//!
//! | Word | What it does |
//! | --- | --- |
//! | `check [-p <crate>]...` | Clippy on the code and its tests, warnings as errors, also on those that are not run because they say `test = false`. `cargo check` finds nothing more, and compiles the workspace a second time |
//! | `test [-p <crate>]... [-- <filter>...]` | The tests, through nextest |
//! | `verify` | The one check before a commit: formatting, cargo-deny, `check` here and for the [other targets](Tasks::also_for), `test`, the examples in the documentation, and what the repository adds, [always](Tasks::verified_by) or [when asked](Tasks::verified_when_asked) |
//! | `clean` | Deletes everything cargo built. What the app keeps in its target folder, a bundle or pictures, stays |
//!
//! A repository adds words of its own, and one with a shared name takes its place: a `test` that first starts a database
//! for [`Tasks::test`]. These mean the same wherever they are: `dev` builds the app and opens it, `dist` makes what is
//! given to people, `site` builds the homepage, `preview` draws the screens as they are, `compare` draws them before and
//! after a change.
//!
//! # One build of everything
//!
//! Cargo compiles a dependency again for every set of features it is asked for, and the set depends on which crates are
//! selected. So every task [passes the same](Tasks::always), and `-p` alone does not select a crate: `test -p` builds with
//! the whole workspace's features and picks the tests, and `check -p` checks everything, which costs only what changed. In a
//! workspace so large that this is too much, [a crate with everybody's features](Tasks::features_from) lets `-p` build
//! the named crates and nothing more. What two tasks build each for itself all the same is
//! named after the task, with the reason: a feature, or a setting of the profile. A feature the tests need belongs in the
//! dependency and not in the dev-dependency, unless the app is worse for it.
//!
//! The profile in `Cargo.toml` belongs to it. This one is quick to build again and small on disk:
//!
//! ```toml
//! # A backtrace shows the lines of our libraries, and a debugger their variables with `--config profile.dev.debug=2`. For
//! # what is in the program or the test itself macOS needs `--config 'profile.dev.split-debuginfo="unpacked"'` as well.
//! [profile.dev]
//! debug = "line-tables-only"
//! # On macOS every compilation leaves its object files behind, under new names (rust-lang/rust#161824). They are in units
//! # that are in use, so no sweep takes them.
//! split-debuginfo = "off"
//!
//! # Left to itself cargo gives build scripts and macros debug info in some commands and not in others, and builds them
//! # twice.
//! [profile.dev.build-override]
//! debug = false
//!
//! [profile.dev.package."*"]
//! debug = false
//! ```
//!
//! On macOS a crate that is a program and nothing else loses nothing with a `[profile.dev.package.<name>]` of its own that
//! says `debug = false`.
//!
//! An app that has its own crates optimised while it is developed turns thin-local LTO off, which would optimise such a
//! crate again as a whole after every edit. It does so in `.cargo/config.toml`:
//!
//! ```toml
//! [build]
//! rustflags = ["-C", "lto=off"]
//! ```
//!
//! and not with `lto = "off"` in the profile. What cargo makes of that depends, for a crate that macros use and the program
//! too, on which crates are selected and whether they are built or checked: it is built again for each. The flags hold for
//! every unit alike. They have a price of their own:
//!
//! - They come after what the profile says, in every profile. A task whose profile has `lto` on, as that of a `dist`, runs
//!   without them: `tasks.with_env("RUSTFLAGS", "", |tasks| tasks.build(&["--release"]))`.
//! - Where `rustflags` stand under `[target.…]` for the target that is built, cargo reads no others. There the flag is said
//!   once more.
//! - With `--target` they do not reach build scripts and macros: what those depend on is built once more, for all [other
//!   targets](Tasks::also_for) together.
//!
//! What no task uses any more goes when a task has succeeded. [`Builds`] says how, and does it for a program that runs
//! cargo itself. An editor that checks the code by itself is to do so in a folder of its own, outside the target folder.
//! Going back and forth between two sets of dependencies builds what differs each time: only the last one is kept.
//! When a repository changes the words that a task passes to cargo, what the old ones used stays until others have run three
//! days later or the limit needs the room. `clean` takes it at once, and everything else with it.
//!
//! A task that is over the [limit](Tasks::limit) says so after its sweep. Then the limit is too low for what is done within
//! an hour, and the target folder is that much larger until the hour is over: raise it.
//!
//! # An app for a Mac
//!
//! What cargo builds is a program. The module [`mac`] makes an app of it for `dev` and `dist`: put together beside the
//! place it goes to, signed, and put there once the one that ran has quit. It opens as it does from the Dock, without the
//! environment of the shell or the agent that ran the task.
//!
//! # What it is
//!
//! A Rust implementation written here, over the command lines of cargo and nextest (0.9.123 or later). No crate does it for this cargo:
//! `cargo-sweep` 0.8 removes nothing from its build directory (holmgr/cargo-sweep#150). It knows the build directory as
//! cargo 1.101 lays it out, which cargo calls internal: with a cargo that lays it out otherwise nothing is found and
//! nothing is removed. When cargo collects its own garbage (rust-lang/cargo#5026), that part has no more reason to be.

#![forbid(unsafe_code)]

mod builds;
#[cfg(unix)]
mod ending;
pub mod mac;
mod tasks;

use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

pub use builds::{Builds, Run, Skipped, Swept, Twice};
pub use tasks::{Outcome, Tasks};

/// Why a task did not come to a good end.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A program ran and failed. It has said why on stderr.
    #[error("`{command}` failed ({status})")]
    Failed {
        /// The program and its words.
        command: String,
        /// How it ended.
        status: ExitStatus,
    },
    /// A program could not be started, or a file of the build directory could not be read, written or moved.
    #[error("cannot {what}: {source}")]
    Io {
        /// What was tried.
        what: String,
        /// What the system said.
        source: io::Error,
    },
    /// The folder is in no cargo workspace, or cargo does not say where it builds.
    #[error("cargo names no build directory for {}", .0.display())]
    NoWorkspace(PathBuf),
    /// Another command is building, or about to, where something was to be deleted.
    #[error("another command is building: nothing was deleted")]
    Busy,
    /// The workspace has no crate of this name.
    #[error("there is no crate {0} in the workspace")]
    NoCrate(String),
    /// These crates have no tests.
    #[error("no tests in {0}")]
    NoTests(String),
    /// An app was asked to quit and is still there after the time it was given.
    #[error("{} still runs (process {process})", app.display())]
    StillRuns {
        /// The bundle it was opened from.
        app: PathBuf,
        /// Its process.
        process: String,
    },
    /// Only a Mac makes an app for a Mac: [`mac`] does nothing on another system.
    #[error("only a Mac makes an app for a Mac")]
    Unsupported,
    /// The words of a task are not ones it knows. It holds what the task takes.
    #[error("usage: cargo xtask {0}")]
    Usage(String),
}

/// A program that a task starts. `cargo run`, which started the task, gave it its name, version and folder in the
/// environment, and there they end: a build script that watches one of them, as ring's does, would run again each time
/// cargo is called from a shell or an editor in between, and all that stands on it would be compiled again.
fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    for (name, _) in env::vars_os() {
        let told = name.to_str().is_some_and(|name| {
            name.starts_with("CARGO_PKG_")
                || name.starts_with("CARGO_MANIFEST_")
                || name == "OUT_DIR"
        });
        if told {
            command.env_remove(name);
        }
    }
    command
}

/// For `map_err`: what was tried, with what the system said.
fn failed(what: impl Into<String>) -> impl FnOnce(io::Error) -> Error {
    move |source| Error::Io {
        what: what.into(),
        source,
    }
}

/// The same for a file or folder.
fn failed_at(what: &str, path: impl AsRef<OsStr>) -> impl FnOnce(io::Error) -> Error {
    failed(format!("{what} {}", path.as_ref().display()))
}

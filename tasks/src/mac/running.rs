//! The app that runs, asked to quit.

use std::path::{self, Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use super::{on_a_mac, run};
use crate::tasks::say;
use crate::{Error, command, failed};

/// Between two looks whether an app has ended.
const PACE: Duration = Duration::from_millis(100);

/// Writes a line for each: the process and the bundle.
const FIND: &str = r"function run([id]) {
  ObjC.import('AppKit');
  const apps = ObjC.unwrap($.NSRunningApplication.runningApplicationsWithBundleIdentifier(id));
  return apps.map(app => app.processIdentifier + ' ' + ObjC.unwrap(app.bundleURL.path)).join('\n');
}";

/// One that has ended since is nil, and nothing is asked of it.
const QUIT: &str = r"function run(ids) {
  ObjC.import('AppKit');
  for (const id of ids) $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(id)).terminate;
}";

/// An app that ran when it was asked for, with a process for each copy that was opened.
#[derive(Debug)]
#[must_use = "it runs on until it is asked to quit"]
pub struct Running {
    /// The process, and the bundle it was opened from.
    apps: Vec<(String, PathBuf)>,
}

impl Running {
    /// The app with this bundle identifier, wherever its copies were opened from.
    ///
    /// # Errors
    ///
    /// When macOS does not say what runs.
    pub fn of(identifier: &str) -> Result<Self, Error> {
        on_a_mac()?;
        let found = run(script(FIND).arg(identifier))?;
        let found = String::from_utf8_lossy(&found.stdout);
        let apps = found.lines().filter_map(|line| line.split_once(' '));
        Ok(Self {
            apps: apps
                .map(|(process, bundle)| (process.to_owned(), bundle.into()))
                .collect(),
        })
    }

    /// Only what was opened from the app at `place`. A copy that another folder has built goes on.
    pub fn opened_from(mut self, place: impl AsRef<Path>) -> Self {
        let place = real(place.as_ref());
        self.apps
            .retain(|(_, bundle)| place.is_some() && real(bundle) == place);
        self
    }

    /// Whether nothing ran.
    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// Asks the app to quit, as the Quit in its menu does, and [waits](Self::wait) until it has.
    ///
    /// # Errors
    ///
    /// [`Error::StillRuns`] when it has not ended after `patience`: it may be asking the person something.
    pub fn quit(&self, patience: Duration) -> Result<(), Error> {
        let left = self.left()?;
        if left.is_empty() {
            return Ok(());
        }
        let mut quit = script(QUIT);
        for (process, bundle) in left {
            let bundle = bundle.display();
            say(&format!("asking {bundle} to quit (process {process})"));
            quit.arg(process);
        }
        run(&mut quit)?;
        self.wait(patience)
    }

    /// Waits until the app has ended, when it was told to in a way of its own.
    ///
    /// # Errors
    ///
    /// [`Error::StillRuns`] when it has not ended after `patience`.
    pub fn wait(&self, patience: Duration) -> Result<(), Error> {
        let start = Instant::now();
        while let Some((process, bundle)) = self.left()?.first() {
            if start.elapsed() >= patience {
                return Err(Error::StillRuns {
                    app: bundle.clone(),
                    process: process.clone(),
                });
            }
            thread::sleep(PACE);
        }
        Ok(())
    }

    /// What has not ended since.
    fn left(&self) -> Result<Vec<&(String, PathBuf)>, Error> {
        let processes: Vec<&str> = self.apps.iter().map(|(process, _)| &**process).collect();
        if processes.is_empty() {
            return Ok(Vec::new());
        }
        let mut ps = command("/bin/ps");
        // It fails when none of them is left.
        let shown = ps
            .args(["-o", "pid=", "-p", &processes.join(",")])
            .output()
            .map_err(failed("run /bin/ps"))?;
        let shown = String::from_utf8_lossy(&shown.stdout);
        let alive: Vec<&str> = shown.lines().map(str::trim).collect();
        let left = self.apps.iter();
        Ok(left
            .filter(|(process, _)| alive.contains(&&**process))
            .collect())
    }
}

/// The path as macOS tells it, without links on the way. The app itself can be gone while it runs.
fn real(app: &Path) -> Option<PathBuf> {
    let app = path::absolute(app).ok()?;
    let folder = app.parent()?.canonicalize().ok()?;
    Some(folder.join(app.file_name()?))
}

fn script(text: &str) -> Command {
    let mut osascript = command("/usr/bin/osascript");
    osascript.args(["-l", "JavaScript", "-e", text]);
    osascript
}

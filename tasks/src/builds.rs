//! Running cargo in one workspace, and what is left in its build directory afterwards.

mod folder;
mod message;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use message::Used;
use serde_json::Value;

use crate::{Error, command, failed};

/// The build output of one workspace.
///
/// A unit is one compilation of one crate, a folder under `build/` in cargo's build directory. What units a command
/// used is written down beside them, by the command's words before `--`: what picks tests goes after it. Once a command
/// has succeeded,
///
/// - what it used the time before and not this time goes, unless another command uses it;
/// - a command lets go of its units when others have run three days after it did, so that a pause costs nothing;
/// - a unit no command here ever used was built by a cargo that ran without this crate, an editor's for example. It goes
///   a day after the same crate was built anew;
/// - an incremental folder goes with the unit it belongs to.
///
/// What a command built that did not compile to the end is kept for the next try, in the place of what the try before
/// left. What the command used before stays as well, as the change may be taken back.
///
/// Over the [limit](Builds::limit) more goes, in this order and as far as it takes:
///
/// 1. a unit that nobody has used since a newer one of the same crate was built for a command here;
/// 2. what no command here ever used, an hour after it was built;
/// 3. what no command has used for longest, but nothing that one used within the last hour. That would be built again at
///    once, and for as long as such work goes on the limit is exceeded. [`Swept::over`] says by how much.
///
/// Nothing else is touched: no finished program, no document, no file an app keeps in its target folder. What another
/// command here still runs stays, such as the programs of its tests. Cargo's build lock is held while units are taken out:
/// when another cargo holds it, everything stays as it is until the next run.
#[derive(Debug, Clone)]
pub struct Builds {
    workspace: PathBuf,
    /// The crates of the workspace, as `cargo metadata` tells them.
    crates: Value,
    /// Where cargo keeps its units: `build.build-dir`, which is the target directory unless it is set.
    build: PathBuf,
    /// Where cargo puts what it finished.
    target: PathBuf,
    limit: u64,
    env: Vec<(String, OsString)>,
}

impl Builds {
    /// The builds of the workspace `folder` is in, where cargo's configuration puts them.
    ///
    /// # Errors
    ///
    /// When cargo cannot be started or finds no workspace there.
    pub fn of(folder: impl AsRef<Path>) -> Result<Self, Error> {
        let folder = folder.as_ref();
        let output = command("cargo")
            .args(["metadata", "--no-deps", "--format-version=1"])
            .current_dir(folder)
            .stderr(Stdio::inherit())
            .output()
            .map_err(failed("start cargo"))?;
        let mut metadata: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        let path = |name: &str| metadata[name].as_str().map(PathBuf::from);
        match (
            path("workspace_root"),
            path("build_directory"),
            path("target_directory"),
        ) {
            (Some(workspace), Some(build), Some(target)) => Ok(Self {
                crates: metadata["packages"].take(),
                workspace,
                build,
                target,
                limit: u64::MAX,
                env: Vec::new(),
            }),
            _ => Err(Error::NoWorkspace(folder.to_owned())),
        }
    }

    /// The root of the workspace.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    fn packages(&self) -> impl Iterator<Item = &Value> {
        self.crates.as_array().into_iter().flatten()
    }

    /// The crate of this name.
    pub(crate) fn find(&self, name: &str) -> Result<&Value, Error> {
        let mut packages = self.packages();
        let package = packages.find(|package| package["name"] == name);
        package.ok_or_else(|| Error::NoCrate(name.to_owned()))
    }

    /// The words that select the tests of these crates, as `--lib --test wire`. Cargo selects targets by name and not by
    /// crate, so others of the same name come along, and a library that is named is built for its tests even when it says
    /// `test = false`. Where these are more programs than the workspace has tests, it is `--tests`: those and no others.
    pub(crate) fn tests_of(
        &self,
        crates: &[&str],
        all_features: bool,
    ) -> Result<Vec<String>, Error> {
        let can_be_built = |target: &Value| all_features || !needs_features(target);
        let is_tested = |target: &&Value| target["test"] == true && can_be_built(target);
        let mut names: Vec<Vec<String>> = Vec::new();
        for name in crates {
            for target in targets(self.find(name)?).filter(is_tested) {
                names.extend(named(target).filter(|named| !names.contains(named)));
            }
        }
        if names.is_empty() {
            return Err(Error::NoTests(crates.join(", ")));
        }
        let all = || self.packages().flat_map(targets);
        let selected = |target: &&Value| named(target).is_some_and(|name| names.contains(&name));
        // Cargo passes over a target whose features are off, but not when it is named.
        let refused = all().filter(selected).any(|target| !can_be_built(target));
        if refused || all().filter(is_tested).count() <= all().filter(selected).count() {
            return Ok(vec!["--tests".to_owned()]);
        }
        Ok(names.concat())
    }

    /// The words that select every target there is. `--all-targets` has cargo compile a crate that says `test = false` once
    /// more, as if it had benches.
    pub(crate) fn every_target(&self) -> Vec<&'static str> {
        let targets = self.packages().flat_map(targets);
        let kinds: BTreeSet<&str> = targets
            .filter_map(|target| target["kind"][0].as_str())
            .collect();
        if kinds.contains("bench") {
            return vec!["--all-targets"];
        }
        let library = |kind: &&str| !["bin", "test", "example", "custom-build"].contains(kind);
        let mut words = vec!["--bins", "--tests", "--examples"];
        // Cargo refuses it when there is none.
        if kinds.iter().any(library) {
            words.insert(0, "--lib");
        }
        words
    }

    /// The words that name the integration tests `--tests` passes over, because they say `test = false`: what they need is not
    /// always there, but they are to compile. Those of these crates, or of all when it names none. It takes a call of its
    /// own, as cargo looks at no name beside `--tests`. One whose features are off is not among them, nor another of its
    /// name: cargo refuses to be asked for it.
    pub(crate) fn tests_passed_over(&self, crates: &[&str], all_features: bool) -> Vec<String> {
        let asked_for = |package: &&Value| {
            let name = package["name"].as_str();
            crates.is_empty() || name.is_some_and(|name| crates.contains(&name))
        };
        let packages = self.packages().filter(asked_for).flat_map(targets);
        let tests: Vec<&Value> = packages
            .filter(|target| target["kind"][0] == "test")
            .collect();
        let refused = |name: &Value| {
            let mut same = tests.iter().filter(|test| test["name"] == *name);
            !all_features && same.any(|test| needs_features(test))
        };
        let passed_over = tests
            .iter()
            .filter(|test| test["test"] == false && !refused(&test["name"]));
        let names: BTreeSet<Vec<String>> = passed_over.filter_map(|test| named(test)).collect();
        names.into_iter().flatten().collect()
    }

    /// The names of the workspace's crates.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.packages()
            .filter_map(|package| package["name"].as_str())
    }

    /// Whether a library of the workspace has a code block in its documentation.
    pub(crate) fn has_examples_in_documentation(&self) -> bool {
        self.packages()
            .flat_map(targets)
            .filter(|target| target["doctest"] == true)
            .filter_map(|target| Path::new(target["src_path"].as_str()?).parent())
            .any(has_examples)
    }

    /// Keeps the units and incremental folders together under `bytes`, as long as what is used within an hour needs less.
    /// Give it well over what the commands of a day use together, or they take each other's units in turn.
    #[must_use]
    pub fn limit(self, bytes: u64) -> Self {
        Self {
            limit: bytes,
            ..self
        }
    }

    /// Gives this variable to every cargo that [`Builds::cargo`] runs, and so to the tests.
    #[must_use]
    pub fn env(mut self, name: impl Into<String>, value: impl Into<OsString>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    /// Runs `cargo` with these words in the workspace, then sweeps. Cargo's messages for people and what the command
    /// itself writes go where they would without this crate.
    ///
    /// The command is one that builds: `build`, `check`, `clippy`, `test`, `doc`, `bench` or `nextest run`. To run a
    /// program, build it here first.
    ///
    /// # Errors
    ///
    /// When cargo cannot be started or fails, and when its output cannot be swept.
    pub fn cargo<S: AsRef<str>>(&self, words: &[S]) -> Result<Swept, Error> {
        self.follow(self.run(words), words)
    }

    /// The same for a command that builds a part of what the command `whole` does, with the same features: the tests of
    /// one crate for example. What the rest of `whole` uses stays.
    ///
    /// # Errors
    ///
    /// As [`Builds::cargo`].
    pub fn cargo_for_part<S: AsRef<str>>(&self, words: &[S], whole: &[S]) -> Result<Swept, Error> {
        let mut run = self.run(whole);
        run.part = true;
        self.follow(run, words)
    }

    fn follow<S: AsRef<str>>(&self, mut run: Run<'_>, words: &[S]) -> Result<Swept, Error> {
        let words: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
        let mut cargo = self
            .command(&words)
            .spawn()
            .map_err(failed("start cargo"))?;
        let written = cargo.stdout.take();
        let mut out = io::stdout().lock();
        for line in written
            .into_iter()
            .flat_map(|written| BufReader::new(written).split(b'\n'))
        {
            let line = line.map_err(failed("read what cargo writes"))?;
            if !run.read(&line) {
                // Nobody reads any more: cargo still has to come to its end.
                let _ = out.write_all(&line).and_then(|()| out.write_all(b"\n"));
            }
        }
        drop(out);
        let status = cargo.wait().map_err(failed("wait for cargo"))?;
        // When only a test failed, everything it needs is known all the same.
        let swept = run.sweep();
        if !status.success() {
            return Err(Error::Failed {
                command: format!("cargo {}", words.join(" ")),
                status,
            });
        }
        swept
    }

    /// Removes everything cargo built: units, incremental folders, examples and finished programs. What an app keeps in
    /// the target folder itself stays, such as a bundle or pictures.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] when another command builds, is about to, or still runs what it built, and when a file cannot be
    /// moved.
    pub fn clean(&self) -> Result<Swept, Error> {
        folder::clean(&self.build, &self.target)
    }

    /// The command that [`Builds::cargo`] runs for these words, for a caller that starts it itself, as one does that
    /// copies a program as soon as cargo names it. What it writes to stdout is for the [`Run`] of the same words.
    ///
    /// Its environment is without what would have the same code built a second time: `CARGO_INCREMENTAL`, and what `cargo
    /// run` tells a program about itself (`CARGO_PKG_*`, `CARGO_MANIFEST_*`, `OUT_DIR`).
    pub fn command<S: AsRef<str>>(&self, words: &[S]) -> Command {
        let mut cargo = command("cargo");
        cargo
            .args(with_messages(words))
            .current_dir(&self.workspace)
            // It is part of what tells units apart, so a shell that sets it would have everything built a second time.
            // The profile says what is compiled incrementally.
            .env_remove("CARGO_INCREMENTAL")
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            // The task is in the background of its terminal: a program that asked there would be stopped.
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        cargo
    }

    /// Follows the [`command`](Builds::command) of these words, which the caller runs. Keep the `Run` until it has ended:
    /// others sweep nothing until everything is built, and then nothing that this command uses.
    pub fn run<S: AsRef<str>>(&self, words: &[S]) -> Run<'_> {
        let words: Vec<&str> = words
            .iter()
            .map(AsRef::as_ref)
            .take_while(|&word| word != "--")
            .collect();
        Run {
            builds: self,
            command: words.join(" "),
            part: false,
            used: BTreeSet::new(),
            starting: folder::hold(&self.build),
            at_work: None,
            finished: None,
            noted: Ok(()),
        }
    }
}

fn targets(package: &Value) -> impl Iterator<Item = &Value> {
    package["targets"].as_array().into_iter().flatten()
}

fn needs_features(target: &Value) -> bool {
    let features = target["required-features"].as_array();
    features.is_some_and(|features| !features.is_empty())
}

/// The words that select this target, and those of the same name; none for a build script.
fn named(target: &Value) -> Option<Vec<String>> {
    match target["kind"][0].as_str()? {
        "custom-build" => None,
        kind @ ("bin" | "test" | "example" | "bench") => {
            let name = target["name"].as_str()?;
            Some(vec![format!("--{kind}"), name.to_owned()])
        }
        _ => Some(vec!["--lib".to_owned()]),
    }
}

/// Whether a source file in `folder` or below has a code block in a documentation comment, or takes its documentation
/// from another file.
fn has_examples(folder: &Path) -> bool {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return has_examples(&path);
            }
            path.extension().is_some_and(|extension| extension == "rs")
                && fs::read_to_string(&path).is_ok_and(|text| {
                    text.lines().map(str::trim_start).any(|line| {
                        let comment = line.starts_with("///") || line.starts_with("//!");
                        (comment && (line.contains("```") || line.contains("~~~")))
                            || (line.contains("doc") && line.contains("include_str!"))
                    })
                })
        })
}

/// `words` with the option that makes cargo, or nextest for it, write its messages to stdout as JSON. What it has to say
/// to people still goes to stderr.
fn with_messages<S: AsRef<str>>(words: &[S]) -> Vec<String> {
    let mut words: Vec<String> = words.iter().map(|word| word.as_ref().to_owned()).collect();
    let (place, option) = if words.first().is_some_and(|word| word == "nextest") {
        (2, "--cargo-message-format=json-render-diagnostics")
    } else {
        (1, "--message-format=json-render-diagnostics")
    };
    words.insert(place.min(words.len()), option.to_owned());
    words
}

/// A cargo command under way: which units it has used so far.
#[derive(Debug)]
#[must_use = "nothing is swept until `sweep` is called"]
pub struct Run<'a> {
    builds: &'a Builds,
    /// The words that decide what is built.
    command: String,
    /// It builds only a part of what the command does.
    part: bool,
    used: BTreeSet<Used>,
    /// Held until it is written down what the command uses: no sweep removes anything meanwhile.
    starting: Option<File>,
    /// Held from then on: no sweep removes what the command uses, which it may run now.
    at_work: Option<File>,
    /// Whether everything was built, once cargo has said so.
    finished: Option<bool>,
    noted: Result<(), Error>,
}

impl Run<'_> {
    /// Takes one line the command wrote to stdout, and says whether it was a message of cargo's. Any other line is the
    /// command's own.
    pub fn read(&mut self, line: impl AsRef<[u8]>) -> bool {
        let Some(message) = message::parse(line.as_ref()) else {
            return false;
        };
        let builds = self.builds;
        if self.finished.is_none() && self.starting.is_none() {
            // Before the first build there was no folder to hold.
            self.starting = folder::hold(&builds.build);
        }
        self.used
            .extend(message.used(&builds.build, &builds.target));
        if let Some(finished) = message.finished() {
            self.finished = Some(finished);
            if !self.used.is_empty() {
                self.noted = folder::write_down(&builds.build, &self.as_command());
            }
            if finished {
                self.at_work = folder::hold_used(&builds.build, &self.as_command());
            }
            self.starting = None;
        }
        true
    }

    /// Removes what no command uses any more. Call it when the command has ended, also when its tests failed. Nothing goes
    /// when something did not compile, or cargo did not say what it used.
    ///
    /// # Errors
    ///
    /// When a file of the build directory cannot be read, written or moved.
    pub fn sweep(mut self) -> Result<Swept, Error> {
        self.starting = None;
        self.at_work = None;
        std::mem::replace(&mut self.noted, Ok(()))?;
        if self.finished != Some(true) {
            return Ok(Swept::skipped(Skipped::NotBuilt));
        }
        if self.used.is_empty() {
            return Ok(Swept::skipped(Skipped::Unknown));
        }
        folder::sweep(&self.builds.build, &self.as_command(), self.builds.limit)
    }

    fn as_command(&self) -> folder::Command<'_> {
        folder::Command {
            workspace: &self.builds.workspace,
            words: &self.command,
            part: self.part,
            built: self.finished == Some(true),
            used: &self.used,
            members: self.builds.names().collect(),
        }
    }
}

/// What a sweep did. It reads as one line for people.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Swept {
    /// The units that went.
    pub units: usize,
    /// The bytes that went, incremental folders included.
    pub removed: u64,
    /// The bytes of the units and incremental folders that stay.
    pub kept: u64,
    /// The bytes of these over the [limit](Builds::limit). All of it was used within the last hour, or still is.
    pub over: u64,
    /// Why nothing was looked at, if nothing was.
    pub skipped: Option<Skipped>,
    /// What went out of cargo's way but could not be deleted. The next sweep tries again.
    pub stuck: Vec<PathBuf>,
    /// The other commands that build some of the same crates again, because they ask for them with other features or
    /// another profile. It is known of those that have run since this one began to use what it uses now. The build
    /// scripts and macros of the workspace are left out where one of the two is Clippy, which always builds its own.
    pub twice: Vec<Twice>,
}

impl Swept {
    fn skipped(why: Skipped) -> Self {
        Self {
            skipped: Some(why),
            ..Self::default()
        }
    }
}

/// Why a sweep looked at nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Skipped {
    /// Another command was building. What is to go is written down, and the next sweep takes it.
    Busy,
    /// Something did not compile, so not everything the command needs is known.
    NotBuilt,
    /// Cargo named no build units, or in a way this crate does not know.
    Unknown,
}

/// Two commands that do not share what they build. It reads as one line for people.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Twice {
    /// The other command, without `cargo`.
    pub command: String,
    /// How many crates both build, each its own.
    pub crates: usize,
    /// The bytes of them that the command that just ran uses.
    pub bytes: u64,
    /// The crates that start it, the largest first, with what only one of the two asks for: features, and settings of
    /// the profile as `debug=2`. All the others are built again because one of these is.
    pub causes: Vec<(String, Vec<String>)>,
}

impl fmt::Display for Twice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (bytes, unit) = readable(self.bytes);
        write!(
            f,
            "{} crates, {bytes:.1} {unit}, are built again for `cargo {}`",
            self.crates, self.command
        )?;
        for (place, (name, asked)) in self.causes.iter().take(5).enumerate() {
            let before = if place == 0 { ": " } else { ", " };
            write!(f, "{before}{name} ({})", asked.join(" "))?;
        }
        match self.causes.len().checked_sub(5) {
            Some(more) if more > 0 => write!(f, " and {more} more"),
            _ => Ok(()),
        }
    }
}

impl fmt::Display for Swept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.skipped {
            Some(Skipped::Busy) => {
                return f.write_str("not swept yet: another command is building");
            }
            Some(Skipped::NotBuilt) => return f.write_str("not swept: not everything was built"),
            Some(Skipped::Unknown) => return f.write_str("not swept: cargo named no build units"),
            None => {}
        }
        let (kept, unit) = readable(self.kept);
        if self.removed == 0 && self.units == 0 {
            write!(f, "nothing to sweep; {kept:.1} {unit} in use")?;
        } else {
            let (removed, removed_unit) = readable(self.removed);
            write!(
                f,
                "swept {} builds, {removed:.1} {removed_unit}; {kept:.1} {unit} in use",
                self.units
            )?;
        }
        if self.over > 0 {
            let (over, unit) = readable(self.over);
            write!(
                f,
                ", {over:.1} {unit} over the limit: the commands of the last hour use that much, so it is too low for them"
            )?;
        }
        for left in &self.stuck {
            write!(f, "; could not delete {}", left.display())?;
        }
        Ok(())
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "one digit after the point is shown"
)]
fn readable(bytes: u64) -> (f64, &'static str) {
    let megabytes = bytes as f64 / 1e6;
    if megabytes < 1000.0 {
        (megabytes, "MB")
    } else {
        (megabytes / 1000.0, "GB")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The kind of a target, its name, and whether it has tests.
    type Target = (&'static str, &'static str, bool);

    /// A workspace of these crates.
    fn workspace(crates: &[(&str, &[Target])]) -> Builds {
        let target =
            |&(kind, name, test): &Target| json!({ "kind": [kind], "name": name, "test": test });
        let package = |&(name, targets): &(&str, &[Target])| json!({ "name": name, "targets": targets.iter().map(target).collect::<Vec<_>>() });
        Builds {
            workspace: PathBuf::new(),
            crates: crates.iter().map(package).collect(),
            build: PathBuf::new(),
            target: PathBuf::new(),
            limit: u64::MAX,
            env: Vec::new(),
        }
    }

    #[test]
    fn the_tests_of_a_crate_are_named_when_that_builds_fewer_than_all() -> Result<(), Error> {
        let (model, wire) = (("lib", "model", true), ("test", "wire", true));
        let script = ("custom-build", "build-script-build", false);
        let (net, ui) = (("lib", "net", true), ("proc-macro", "marks", true));
        let others = [
            ("test", "a", true),
            ("test", "b", true),
            ("bin", "net", true),
        ];
        let builds = workspace(&[
            ("model", &[model, wire, script]),
            ("net", &[&[net][..], &others].concat()),
            ("marks", &[ui]),
        ]);
        // All three libraries come along, and four other tests do not.
        assert_eq!(
            builds.tests_of(&["model"], false)?,
            ["--lib", "--test", "wire"]
        );
        assert_eq!(builds.tests_of(&["marks"], false)?, ["--lib"]);
        assert_eq!(
            builds.tests_of(&["marks", "model"], false)?,
            ["--lib", "--test", "wire"]
        );
        assert!(matches!(
            builds.tests_of(&["nobody"], false),
            Err(Error::NoCrate(_))
        ));
        Ok(())
    }

    #[test]
    fn a_library_without_tests_does_not_come_along() -> Result<(), Error> {
        let builds = workspace(&[
            ("model", &[("lib", "model", true)]),
            ("net", &[("lib", "net", true)]),
            ("ui", &[("lib", "ui", false)]),
            ("app", &[("lib", "app", false), ("bin", "app", false)]),
        ]);
        // `--lib` would build all four for their tests.
        assert_eq!(builds.tests_of(&["model"], false)?, ["--tests"]);
        assert!(matches!(
            builds.tests_of(&["ui"], false),
            Err(Error::NoTests(_))
        ));
        Ok(())
    }

    #[test]
    fn a_test_whose_features_are_off_is_not_named() -> Result<(), Error> {
        let (one, two) = (("test", "wire", true), ("test", "b", true));
        let mut builds = workspace(&[("model", &[one]), ("net", &[one, two, ("test", "c", true)])]);
        builds.crates[1]["targets"][0]["required-features"] = json!(["net"]);
        assert_eq!(builds.tests_of(&["model"], false)?, ["--tests"]);
        assert_eq!(builds.tests_of(&["model"], true)?, ["--test", "wire"]);
        Ok(())
    }

    #[test]
    fn a_test_that_cargo_passes_over_is_named_by_itself() {
        let mut builds = workspace(&[
            ("model", &[("lib", "model", false), ("test", "wire", true)]),
            ("net", &[("test", "server", false), ("bin", "tool", false)]),
            (
                "ui",
                &[("test", "server", false), ("test", "screen", false)],
            ),
        ]);
        let all = ["--test", "screen", "--test", "server"];
        assert_eq!(builds.tests_passed_over(&[], false), all);
        assert_eq!(builds.tests_passed_over(&["model"], false), [""; 0]);
        assert_eq!(
            builds.tests_passed_over(&["model", "net"], false),
            ["--test", "server"]
        );
        // Cargo would refuse to build the one of the other crate.
        builds.crates[2]["targets"][0]["required-features"] = json!(["server"]);
        assert_eq!(builds.tests_passed_over(&[], false), ["--test", "screen"]);
        assert_eq!(builds.tests_passed_over(&[], true), all);
    }

    #[test]
    fn the_message_option_goes_before_what_is_for_the_command() {
        assert_eq!(
            with_messages(&["clippy", "--workspace", "--", "-D", "warnings"]),
            [
                "clippy",
                "--message-format=json-render-diagnostics",
                "--workspace",
                "--",
                "-D",
                "warnings"
            ]
        );
        assert_eq!(
            with_messages(&["nextest", "run", "-p", "app"]),
            [
                "nextest",
                "run",
                "--cargo-message-format=json-render-diagnostics",
                "-p",
                "app"
            ]
        );
    }

    #[test]
    fn an_example_in_the_documentation_is_found_wherever_it_is() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let inner = folder.path().join("inner");
        fs::create_dir(&inner)?;
        fs::write(
            folder.path().join("lib.rs"),
            "//! No example.\nconst FENCE: &str = \"```\";\n",
        )?;
        assert!(!has_examples(folder.path()));
        fs::write(
            inner.join("deep.rs"),
            "    /// ```\n    /// one();\n    /// ```\n    fn one() {}\n",
        )?;
        assert!(has_examples(folder.path()));
        fs::write(
            inner.join("deep.rs"),
            "#![doc = include_str!(\"../README.md\")]\n",
        )?;
        assert!(has_examples(folder.path()));
        Ok(())
    }

    #[test]
    fn a_sweep_reads_as_one_line() {
        let swept = Swept {
            units: 214,
            removed: 5_120_000_000,
            kept: 6_300_000_000,
            ..Swept::default()
        };
        assert_eq!(swept.to_string(), "swept 214 builds, 5.1 GB; 6.3 GB in use");
        let nothing = Swept {
            kept: 81_400_000,
            ..Swept::default()
        };
        assert_eq!(nothing.to_string(), "nothing to sweep; 81.4 MB in use");
        let over = Swept {
            kept: 13_400_000_000,
            over: 515_000_000,
            ..Swept::default()
        };
        assert_eq!(
            over.to_string(),
            "nothing to sweep; 13.4 GB in use, 515.0 MB over the limit: the commands of the last hour use that much, so it is \
             too low for them"
        );
    }

    #[test]
    fn what_is_built_twice_reads_as_one_line() {
        let cause = |name: &str| (name.to_owned(), vec!["test-support".to_owned()]);
        let twice = Twice {
            command: "build -p app".to_owned(),
            crates: 96,
            bytes: 2_100_000_000,
            causes: ["ui", "a", "b", "c", "d", "e", "f"].map(cause).to_vec(),
        };
        assert_eq!(
            twice.to_string(),
            "96 crates, 2.1 GB, are built again for `cargo build -p app`: ui (test-support), a (test-support), \
             b (test-support), c (test-support), d (test-support) and 2 more"
        );
    }
}

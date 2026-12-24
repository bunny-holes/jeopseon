//! The words of `cargo xtask`, and what each does.

use std::env;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use crate::{Builds, Error, Swept, failed};

/// How a task of the repository's own ended. Any error will do; it is shown to the person who ran the task.
pub type Outcome = Result<(), Box<dyn std::error::Error>>;

type Action = Box<dyn Fn(&Tasks, &[&str]) -> Outcome>;

/// The tasks of one repository.
#[must_use = "nothing runs until `main` is called"]
pub struct Tasks {
    about: String,
    always: Vec<String>,
    others: Vec<String>,
    limit: u64,
    own: Vec<Task>,
    verified_by: Vec<(String, Action)>,
}

struct Task {
    name: String,
    /// What it takes, as `[--release]`.
    takes: String,
    help: String,
    action: Action,
}

/// The words every repository has: name, what it takes, help.
const SHARED: [(&str, &str, &str); 4] = [
    (
        "check",
        "[-p <crate>]...",
        "Clippy on the code and its tests, warnings as errors.",
    ),
    (
        "test",
        "[-p <crate>]... [-- <filter>...]",
        "The tests, through nextest.",
    ),
    (
        "verify",
        "",
        "The one check before a commit: formatting, cargo-deny, check, test, the examples in the documentation.",
    ),
    ("clean", "", "Deletes the build output, all of it."),
];

impl Tasks {
    /// The tasks every repository has. `about` heads what `cargo xtask` says without a task.
    pub fn new(about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            always: Vec::new(),
            others: Vec::new(),
            limit: u64::MAX,
            own: Vec::new(),
            verified_by: Vec::new(),
        }
    }

    /// What every task that builds passes to cargo: the features, as `--all-features` or `--features app/frame-times`.
    /// Name those the app has while it is developed. A task that asks for others compiles everything that depends on
    /// them a second time.
    pub fn always(mut self, words: &[&str]) -> Self {
        self.always = words.iter().map(|&word| word.to_owned()).collect();
        self
    }

    /// Other targets whose code `verify` checks with Clippy from here, as `x86_64-pc-windows-msvc`, and the crates that
    /// have such code, or none for the whole workspace. The rest is the same code everywhere.
    pub fn also_for(mut self, targets: &[&str], crates: &[&str]) -> Self {
        let crates = crates.iter().flat_map(|name| ["-p", name]);
        let targets = targets.iter().flat_map(|target| ["--target", target]);
        self.others = targets.chain(crates).map(str::to_owned).collect();
        self
    }

    /// See [`Builds::limit`].
    pub fn limit(self, bytes: u64) -> Self {
        Self {
            limit: bytes,
            ..self
        }
    }

    /// A task of the repository's own: its name, what it takes, what it does, and doing it. The action gets the words
    /// after the name. One with the name of a shared task takes its place.
    pub fn task(
        mut self,
        name: impl Into<String>,
        takes: impl Into<String>,
        help: impl Into<String>,
        action: impl Fn(&Self, &[&str]) -> Outcome + 'static,
    ) -> Self {
        self.own.push(Task {
            name: name.into(),
            takes: takes.into(),
            help: help.into(),
            action: Box::new(action),
        });
        self
    }

    /// What `verify` does after its own checks, with a few words that say what it is.
    pub fn verified_by(
        mut self,
        what: impl Into<String>,
        action: impl Fn(&Self) -> Outcome + 'static,
    ) -> Self {
        let action: Action = Box::new(move |tasks, _| action(tasks));
        self.verified_by.push((what.into(), action));
        self
    }

    /// Runs the task the command line names, from the root of the workspace. Without one it says which there are.
    pub fn main(self) -> ExitCode {
        let words: Vec<String> = env::args().skip(1).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match self.run(&words) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                say(&error.to_string());
                ExitCode::FAILURE
            }
        }
    }

    fn run(&self, words: &[&str]) -> Outcome {
        let Some((&name, words)) = words.split_first() else {
            say(&self.usage());
            return Ok(());
        };
        if ["help", "--help", "-h"].contains(&name) {
            say(&self.usage());
            return Ok(());
        }
        enter_workspace()?;
        if let Some(task) = self.own.iter().find(|task| task.name == name) {
            return (task.action)(self, words);
        }
        match name {
            "check" => self.check(words)?,
            "test" => self.test(words)?,
            "verify" if words.is_empty() => self.verify()?,
            "clean" if words.is_empty() => self.program("cargo", &["clean"])?,
            _ => return Err(Error::Usage(self.takes(name)).into()),
        }
        Ok(())
    }

    /// Clippy on the selected crates, all of them when `select` is empty, with their tests, examples and benches.
    ///
    /// # Errors
    ///
    /// When Clippy finds something or cannot be run.
    pub fn check(&self, select: &[&str]) -> Result<(), Error> {
        self.clippy(select, &[])
    }

    fn clippy(&self, select: &[&str], targets: &[&str]) -> Result<(), Error> {
        let select = self.selected("check", select)?;
        let warnings = ["--all-targets", "--", "-D", "warnings"];
        self.cargo(&[&["clippy"], targets, &select, &warnings].concat())
    }

    /// The tests of the selected crates, all of them when `words` is empty. What follows `--` picks tests by name.
    ///
    /// # Errors
    ///
    /// When a test fails, does not compile or cannot be run.
    pub fn test(&self, words: &[&str]) -> Result<(), Error> {
        let at = words
            .iter()
            .position(|&word| word == "--")
            .unwrap_or(words.len());
        let (select, filter) = words.split_at(at);
        self.selected("test", select)?;
        let run = ["nextest", "run"];
        let whole = [&run[..], &self.selected("test", &[])?].concat();
        if select.is_empty() {
            return self.cargo(&[&whole, filter].concat());
        }
        // Which crates are selected decides the features of all they depend on. So it is always the whole workspace, and
        // only its targets are fewer.
        let crates: Vec<&str> = select
            .iter()
            .copied()
            .filter(|&word| word != "-p")
            .collect();
        let builds = self.builds()?;
        let targets = builds.tests_of(&crates)?;
        let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
        let only: Vec<String> = crates
            .iter()
            .map(|name| format!("package(={name})"))
            .collect();
        let only = only.join(" | ");
        let words = [&whole, &*targets, &["-E", &only], filter].concat();
        show("cargo", &words);
        tell(&builds.cargo_for_part(&words, &whole)?);
        Ok(())
    }

    /// The one check before a commit.
    fn verify(&self) -> Outcome {
        self.program("cargo", &["fmt", "--all", "--check"])?;
        if Path::new("deny.toml").exists() {
            self.program("cargo", &["deny", "--workspace", "--locked", "check"])?;
        }
        self.check(&[])?;
        if !self.others.is_empty() {
            let others: Vec<&str> = self.others.iter().map(String::as_str).collect();
            let at = others
                .iter()
                .position(|&word| word == "-p")
                .unwrap_or(others.len());
            let (targets, crates) = others.split_at(at);
            self.clippy(crates, targets)?;
        }
        self.test(&[])?;
        self.cargo(&[&["test", "--doc"], &*self.selected("test", &[])?].concat())?;
        for (what, action) in &self.verified_by {
            say(&format!("$ {what}"));
            action(self, &[])?;
        }
        Ok(())
    }

    /// `cargo build` with these words and what every task passes.
    ///
    /// # Errors
    ///
    /// When it does not compile or cargo cannot be run.
    pub fn build(&self, words: &[&str]) -> Result<(), Error> {
        let always: Vec<&str> = self.always.iter().map(String::as_str).collect();
        self.cargo(&[&["build", "--locked"], &*always, words].concat())
    }

    /// Runs cargo with these words and sweeps after it, as [`Builds::cargo`] does. It shows the command, what the sweep
    /// did and what was built twice.
    ///
    /// # Errors
    ///
    /// When cargo fails or cannot be run, or its output cannot be swept.
    pub fn cargo(&self, words: &[&str]) -> Result<(), Error> {
        show("cargo", words);
        tell(&self.builds()?.cargo(words)?);
        Ok(())
    }

    fn builds(&self) -> Result<Builds, Error> {
        Ok(Builds::of(".")?.limit(self.limit))
    }

    /// Runs any other program with these words, and shows them.
    ///
    /// # Errors
    ///
    /// When it fails or cannot be run.
    pub fn program(&self, program: &str, words: &[&str]) -> Result<(), Error> {
        show(program, words);
        let status = Command::new(program)
            .args(words)
            .stdin(Stdio::null())
            .status()
            .map_err(failed(format!("run {program}")))?;
        if status.success() {
            Ok(())
        } else {
            let command = [&[program], words].concat().join(" ");
            Err(Error::Failed { command, status })
        }
    }

    /// The words that select what is built: the crates named with `-p`, or the workspace, and what every task passes.
    fn selected<'a>(&'a self, task: &str, words: &[&'a str]) -> Result<Vec<&'a str>, Error> {
        let named = words.chunks(2).all(|pair| matches!(pair, ["-p", _]));
        if !named {
            return Err(Error::Usage(self.takes(task)));
        }
        let mut selected = if words.is_empty() {
            vec!["--workspace"]
        } else {
            words.to_vec()
        };
        selected.push("--locked");
        selected.extend(self.always.iter().map(String::as_str));
        Ok(selected)
    }

    /// The tasks with what they take and what they do: the repository's own first, then the shared ones.
    fn list(&self) -> Vec<(&str, &str, &str)> {
        let own = self
            .own
            .iter()
            .map(|task| (&*task.name, &*task.takes, &*task.help));
        let shared = SHARED
            .into_iter()
            .filter(|(name, ..)| self.own.iter().all(|task| task.name != *name));
        own.chain(shared).collect()
    }

    /// How the task `name` is used, or all of them when there is none of that name.
    fn takes(&self, name: &str) -> String {
        let list = self.list();
        if let Some((name, takes, _)) = list.iter().find(|(task, ..)| *task == name) {
            return format!("{name} {takes}").trim_end().to_owned();
        }
        let names: Vec<&str> = list.iter().map(|(name, ..)| *name).collect();
        format!("<{}>", names.join("|"))
    }

    fn usage(&self) -> String {
        let mut usage = format!("{}\n", self.about);
        for (name, takes, help) in self.list() {
            let _ = write!(usage, "\n  cargo xtask {name}");
            if !takes.is_empty() {
                let _ = write!(usage, " {takes}");
            }
            let _ = write!(usage, "\n      {help}");
        }
        for (what, _) in &self.verified_by {
            let _ = write!(usage, "\n  verify also runs: {what}");
        }
        usage
    }
}

/// Goes to the root of the workspace, wherever in it cargo was run.
fn enter_workspace() -> Result<(), Error> {
    let builds = Builds::of(".")?;
    env::set_current_dir(builds.workspace()).map_err(failed("enter the workspace"))
}

/// A program about to run, as a shell takes it.
fn show(program: &str, words: &[&str]) {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:,@%+=".contains(c);
    let mut line = format!("$ {program}");
    for word in words {
        if !word.is_empty() && word.chars().all(plain) {
            let _ = write!(line, " {word}");
        } else {
            let _ = write!(line, " '{}'", word.replace('\'', r"'\''"));
        }
    }
    say(&line);
}

fn tell(swept: &Swept) {
    say(&swept.to_string());
    for twice in &swept.twice {
        say(&format!("  {twice}"));
    }
}

/// One line for the person who ran the task. Stdout belongs to the programs that run.
fn say(line: &str) {
    // Nobody is left to tell when stderr is gone.
    let _ = writeln!(io::stderr().lock(), "{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks() -> Tasks {
        Tasks::new("The app's developer commands.")
            .always(&["--features", "app/frame-times"])
            .task(
                "dev",
                "[--release]",
                "Builds the app and opens it.",
                |_, _| Ok(()),
            )
    }

    #[test]
    fn every_task_passes_the_same() -> Result<(), Error> {
        let tasks = tasks();
        assert_eq!(
            tasks.selected("check", &[])?,
            ["--workspace", "--locked", "--features", "app/frame-times"]
        );
        assert_eq!(
            tasks.selected("test", &["-p", "app", "-p", "core"])?,
            [
                "-p",
                "app",
                "-p",
                "core",
                "--locked",
                "--features",
                "app/frame-times"
            ]
        );
        Ok(())
    }

    #[test]
    fn unknown_words_are_answered_with_what_the_task_takes() {
        let usage = |words: &[&str]| match tasks().selected("check", words) {
            Err(error) => error.to_string(),
            Ok(selected) => format!("{selected:?}"),
        };
        assert_eq!(
            usage(&["--release"]),
            "usage: cargo xtask check [-p <crate>]..."
        );
        assert_eq!(usage(&["-p"]), "usage: cargo xtask check [-p <crate>]...");
        assert_eq!(tasks().takes("bild"), "<dev|check|test|verify|clean>");
    }

    #[test]
    fn a_task_of_the_repository_takes_the_place_of_a_shared_one() {
        let tasks = tasks().task("clean", "", "Puts everything in order.", |_, _| Ok(()));
        let list = tasks.list();
        let names: Vec<&str> = list.iter().map(|(name, ..)| *name).collect();
        assert_eq!(names, ["dev", "clean", "check", "test", "verify"]);
    }

    #[test]
    fn the_usage_names_every_task() {
        let usage = tasks().usage();
        for line in [
            "cargo xtask dev [--release]",
            "cargo xtask verify",
            "Builds the app and opens it.",
        ] {
            assert!(usage.contains(line), "{usage}");
        }
    }
}

//! The words of `cargo xtask`, and what each does.

use std::cell::RefCell;
use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{ExitCode, Stdio};

use crate::{Builds, Error, Swept, command, failed};

/// How a task of the repository's own ended. Any error will do; it is shown to the person who ran the task.
pub type Outcome = Result<(), Box<dyn std::error::Error>>;

type Action = Box<dyn Fn(&Tasks, &[&str]) -> Outcome>;

/// The tasks of one repository.
#[must_use = "nothing runs until `main` is called"]
pub struct Tasks {
    about: String,
    always: Vec<String>,
    others: Vec<String>,
    everybodys: Option<String>,
    limit: u64,
    own: Vec<Task>,
    verified_by: Vec<Check>,
    /// What the programs get that are started now.
    env: RefCell<Vec<(String, OsString)>>,
}

/// What a repository adds to `verify`.
struct Check {
    /// The word that asks for it; without one it always runs.
    flag: Option<String>,
    what: String,
    action: Action,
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
    (
        "clean",
        "",
        "Deletes everything cargo built. What the app keeps in its target folder stays.",
    ),
];

impl Tasks {
    /// The tasks every repository has. `about` heads what `cargo xtask` says without a task.
    pub fn new(about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            always: Vec::new(),
            others: Vec::new(),
            everybodys: None,
            limit: u64::MAX,
            own: Vec::new(),
            verified_by: Vec::new(),
            env: RefCell::default(),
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

    /// A crate of the workspace that asks for every feature the others ask for of what they depend on, in its dependencies
    /// and its dev-dependencies, and does nothing else. With it `-p` builds the named crates and nothing more, and what they
    /// depend on is what the whole workspace builds: cargo gives a dependency the features of all selected crates.
    pub fn features_from(mut self, name: &str) -> Self {
        self.everybodys = Some(name.to_owned());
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
    /// after the name. One with the name of a shared task takes its place, in `verify` too, and can still use it: `test`
    /// for example is [`Tasks::test`].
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
    pub fn verified_by(self, what: &str, action: impl Fn(&Self) -> Outcome + 'static) -> Self {
        self.check_of_its_own(None, what, action)
    }

    /// The same for what takes long or needs what is not always there: only `verify` with this word does it, as
    /// `verify --reference`.
    pub fn verified_when_asked(
        self,
        flag: &str,
        what: &str,
        action: impl Fn(&Self) -> Outcome + 'static,
    ) -> Self {
        self.check_of_its_own(Some(flag.to_owned()), what, action)
    }

    fn check_of_its_own(
        mut self,
        flag: Option<String>,
        what: &str,
        action: impl Fn(&Self) -> Outcome + 'static,
    ) -> Self {
        self.verified_by.push(Check {
            flag,
            what: what.to_owned(),
            action: Box::new(move |tasks, _| action(tasks)),
        });
        self
    }

    /// Does `action` with this variable in the environment of every program it starts: the address of a database for the
    /// tests, for example. A program cannot change its own environment safely.
    pub fn with_env<T>(
        &self,
        name: &str,
        value: impl Into<OsString>,
        action: impl FnOnce(&Self) -> T,
    ) -> T {
        self.env.borrow_mut().push((name.to_owned(), value.into()));
        let done = action(self);
        self.env.borrow_mut().pop();
        done
    }

    /// Runs the task the command line names, from the root of the workspace. Without one it says which there are.
    ///
    /// On Unix a task that is told to end, by Ctrl-C, `kill` or a closed terminal, ends with everything it started.
    pub fn main(self) -> ExitCode {
        #[cfg(unix)]
        return crate::ending::with_all_it_starts(|| self.obey());
        #[cfg(not(unix))]
        self.obey()
    }

    /// Does what the command line says.
    fn obey(&self) -> ExitCode {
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
        self.perform(name, words)
    }

    /// The repository's own task of this name, or the shared one.
    fn perform(&self, name: &str, words: &[&str]) -> Outcome {
        if let Some(task) = self.own.iter().find(|task| task.name == name) {
            return (task.action)(self, words);
        }
        match name {
            "check" => self.check(words)?,
            "test" => self.test(words)?,
            "verify" => self.verify(words)?,
            "clean" if words.is_empty() => tell(&self.builds()?.clean()?),
            _ => return Err(Error::Usage(self.takes(name)).into()),
        }
        Ok(())
    }

    /// Clippy on the crates named with `-p`, all of them when `select` is empty, with their tests, examples and benches, the
    /// tests that say `test = false` too. Without [`Tasks::features_from`] it is always all of them: that is never wrong, and
    /// only what changed is looked at.
    ///
    /// # Errors
    ///
    /// When Clippy finds something or cannot be run.
    pub fn check(&self, select: &[&str]) -> Result<(), Error> {
        let crates = self.named("check", select)?;
        let builds = self.builds()?;
        // One that is not there is an error, whatever is checked.
        for name in &crates {
            builds.find(name)?;
        }
        let select = self.with_everybodys(&crates).unwrap_or_default();
        self.clippy(&builds, &[], &select)
    }

    /// Clippy on every target there is, for the systems that `targets` names and in the crates that `select` names.
    fn clippy(&self, builds: &Builds, targets: &[&str], select: &[&str]) -> Result<(), Error> {
        let selected = self.selected(select);
        let warnings = ["--", "-D", "warnings"];
        let on = |what: &[&str]| {
            self.cargo(&[&["clippy"], targets, &*selected, what, &warnings].concat())
        };
        on(&builds.every_target())?;
        let crates: Vec<&str> = select
            .iter()
            .copied()
            .filter(|word| *word != "-p")
            .collect();
        let passed_over = builds.tests_passed_over(&crates, self.has_all_features());
        if passed_over.is_empty() {
            return Ok(());
        }
        on(&passed_over.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn has_all_features(&self) -> bool {
        self.always.iter().any(|word| word == "--all-features")
    }

    /// The tests of the crates named with `-p`, all of them when `words` names none. What follows `--` picks tests by name.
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
        let crates = self.named("test", select)?;
        let run = ["nextest", "run"];
        let whole = [&run[..], &self.selected(&[])].concat();
        if crates.is_empty() {
            return self.cargo(&[&whole, filter].concat());
        }
        let builds = self.builds()?;
        let targets = builds.tests_of(&crates, self.has_all_features())?;
        let only: Vec<String> = crates
            .iter()
            .map(|name| format!("package(={name})"))
            .collect();
        let only = only.join(" | ");
        let only = ["-E", &only];
        if let Some(select) = self.with_everybodys(&crates) {
            return self.cargo(&[&run, &*self.selected(&select), &only, filter].concat());
        }
        // Which crates are selected decides the features of all they depend on. So it is the whole workspace, with fewer
        // targets. Cargo knows those by name only: the unit tests of all libraries that changed are built, and not run.
        let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
        let words = [&whole, &*targets, &only, filter].concat();
        show("cargo", &words);
        tell(&builds.cargo_for_part(&words, &whole)?);
        Ok(())
    }

    /// The one check before a commit.
    fn verify(&self, words: &[&str]) -> Outcome {
        let asked =
            |flag: &Option<String>| flag.as_deref().is_none_or(|flag| words.contains(&flag));
        let known = |word: &&str| {
            self.verified_by
                .iter()
                .any(|check| check.flag.as_deref() == Some(*word))
        };
        if !words.iter().all(known) {
            return Err(Error::Usage(self.takes("verify")).into());
        }
        // `--all` would look at the crates outside the repository too that it depends on by their path.
        let builds = self.builds()?;
        let ours = builds.names().flat_map(|name| ["-p", name]);
        self.program(
            "cargo",
            &[&["fmt", "--check"], &*ours.collect::<Vec<_>>()].concat(),
        )?;
        if Path::new("deny.toml").exists() {
            // Its warnings on duplicate versions run to thousands of lines. What fails is still said.
            let quiet = [
                "deny",
                "--workspace",
                "--log-level",
                "error",
                "--locked",
                "check",
            ];
            self.program("cargo", &quiet)?;
        }
        self.perform("check", &[])?;
        if !self.others.is_empty() {
            let others: Vec<&str> = self.others.iter().map(String::as_str).collect();
            let at = others
                .iter()
                .position(|&word| word == "-p")
                .unwrap_or(others.len());
            let (targets, select) = others.split_at(at);
            self.clippy(&self.builds()?, targets, select)?;
        }
        self.perform("test", &[])?;
        // Cargo starts rustdoc for every library, whether it has examples or not.
        if self.builds()?.has_examples_in_documentation() {
            self.cargo(&[&["test", "--doc"], &*self.selected(&[])].concat())?;
        }
        for check in self.verified_by.iter().filter(|check| asked(&check.flag)) {
            say(&format!("$ {}", check.what));
            (check.action)(self, &[])?;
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
        let builds = Builds::of(".")?.limit(self.limit);
        let env = self.env.borrow();
        Ok(env
            .iter()
            .cloned()
            .fold(builds, |builds, (name, value)| builds.env(name, value)))
    }

    /// Runs any other program with these words, and shows them.
    ///
    /// # Errors
    ///
    /// When it fails or cannot be run.
    pub fn program(&self, program: &str, words: &[&str]) -> Result<(), Error> {
        show(program, words);
        let status = command(program)
            .args(words)
            .envs(self.env.borrow().iter().cloned())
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

    /// The crates `words` name, each with a `-p`.
    fn named<'a>(&self, task: &str, words: &[&'a str]) -> Result<Vec<&'a str>, Error> {
        let named = words.chunks(2).map(|pair| match pair {
            ["-p", name] => Ok(*name),
            _ => Err(Error::Usage(self.takes(task))),
        });
        named.collect()
    }

    /// The words that select `crates` and the crate that has everybody's features, if there is one.
    fn with_everybodys<'a>(&'a self, crates: &[&'a str]) -> Option<Vec<&'a str>> {
        let everybodys = self.everybodys.as_deref().filter(|_| !crates.is_empty())?;
        let mut crates = crates.to_vec();
        crates.push(everybodys);
        Some(crates.into_iter().flat_map(|name| ["-p", name]).collect())
    }

    /// The words that select what is built: `select`, or the workspace when it is empty, and what every task passes.
    fn selected<'a>(&'a self, select: &[&'a str]) -> Vec<&'a str> {
        let mut selected = if select.is_empty() {
            vec!["--workspace"]
        } else {
            select.to_vec()
        };
        selected.push("--locked");
        // Cargo refuses a feature of a crate that is not selected.
        let mut always = self.always.iter().map(String::as_str);
        while let Some(word) = always.next() {
            if !["--features", "-F"].contains(&word) || selected.contains(&"--workspace") {
                selected.push(word);
                continue;
            }
            let features = always.next().unwrap_or_default().split([',', ' ']);
            for feature in features.filter(|feature| !feature.is_empty()) {
                if feature
                    .split_once('/')
                    .is_none_or(|(name, _)| select.contains(&name))
                {
                    selected.extend([word, feature]);
                }
            }
        }
        selected
    }

    /// The tasks with what they take and what they do: the repository's own first, then the shared ones.
    fn list(&self) -> Vec<(&str, String, &str)> {
        let own = self
            .own
            .iter()
            .map(|task| (&*task.name, task.takes.clone(), &*task.help));
        let flags = self
            .verified_by
            .iter()
            .filter_map(|check| check.flag.as_ref());
        let flags: Vec<String> = flags.map(|flag| format!("[{flag}]")).collect();
        let shared = SHARED
            .into_iter()
            .filter(|(name, ..)| self.own.iter().all(|task| task.name != *name))
            .map(move |(name, takes, help)| match name {
                "verify" => (name, flags.join(" "), help),
                _ => (name, takes.to_owned(), help),
            });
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
        for check in &self.verified_by {
            let flag = check
                .flag
                .as_ref()
                .map_or_else(String::new, |flag| format!(" {flag}"));
            let _ = write!(usage, "\n  verify{flag} also runs: {}", check.what);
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
pub(crate) fn show(program: &str, words: &[&str]) {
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
pub(crate) fn say(line: &str) {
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
    fn every_task_passes_the_same() {
        let tasks = tasks();
        assert_eq!(
            tasks.selected(&[]),
            ["--workspace", "--locked", "--features", "app/frame-times"]
        );
        // Cargo refuses a feature of a crate that is not selected.
        assert_eq!(tasks.selected(&["-p", "core"]), ["-p", "core", "--locked"]);
        assert_eq!(
            tasks.selected(&["-p", "app"]),
            ["-p", "app", "--locked", "--features", "app/frame-times"]
        );
    }

    #[test]
    fn named_crates_come_with_the_one_that_has_everybodys_features() {
        let tasks = tasks().features_from("app-features");
        assert_eq!(
            tasks.with_everybodys(&["core"]),
            Some(vec!["-p", "core", "-p", "app-features"])
        );
        assert_eq!(tasks.with_everybodys(&[]), None);
    }

    #[test]
    fn unknown_words_are_answered_with_what_the_task_takes() {
        let tasks = tasks();
        let usage = |words: &[&str]| match tasks.named("check", words) {
            Err(error) => error.to_string(),
            Ok(named) => format!("{named:?}"),
        };
        let takes = "usage: cargo xtask check [-p <crate>]...";
        assert_eq!(usage(&["--release"]), takes);
        assert_eq!(usage(&["-p"]), takes);
        assert_eq!(usage(&["-p", "app", "-p", "core"]), r#"["app", "core"]"#);
        assert_eq!(tasks.takes("bild"), "<dev|check|test|verify|clean>");
    }

    #[test]
    fn a_task_of_the_repository_takes_the_place_of_a_shared_one() {
        let tasks = tasks().task("clean", "", "Puts everything in order.", |_, _| Ok(()));
        let list = tasks.list();
        let names: Vec<&str> = list.iter().map(|(name, ..)| *name).collect();
        assert_eq!(names, ["dev", "clean", "check", "test", "verify"]);
    }

    #[test]
    fn verify_takes_the_words_of_what_is_only_done_when_asked() {
        let tasks = tasks()
            .verified_by("the pictures", |_| Ok(()))
            .verified_when_asked("--reference", "the reference server", |_| Ok(()));
        assert_eq!(tasks.takes("verify"), "verify [--reference]");
        let refused = tasks
            .verify(&["--refrence"])
            .map_err(|error| error.to_string());
        assert_eq!(
            refused,
            Err("usage: cargo xtask verify [--reference]".to_owned())
        );
        let usage = tasks.usage();
        assert!(usage.contains("verify also runs: the pictures"), "{usage}");
        assert!(
            usage.contains("verify --reference also runs: the reference server"),
            "{usage}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_variable_is_there_for_what_the_action_starts_and_gone_after_it() {
        let tasks = tasks();
        let seen = |tasks: &Tasks| {
            tasks
                .program("sh", &["-c", "test \"$PLACE\" = here"])
                .is_ok()
        };
        assert!(tasks.with_env("PLACE", "here", seen));
        assert!(!seen(&tasks));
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

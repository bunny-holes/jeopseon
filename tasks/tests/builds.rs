//! What stays and what goes, with the cargo that runs these tests, on a small workspace made for each.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use jeopseon_tasks::{Builds, Error, Swept};

/// A program on a library on another, with a build script, a macro crate and a test: every kind of unit.
struct Workspace {
    folder: tempfile::TempDir,
    builds: Builds,
}

impl Workspace {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder for the test");
        let file = |path: &str, text: &str| {
            let path = folder.path().join(path);
            fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("a folder");
            fs::write(path, text).expect("a file");
        };
        file(
            "Cargo.toml",
            "[workspace]\nmembers = [\"app\", \"base\", \"marks\"]\nresolver = \"3\"\n\
             [profile.dev.build-override]\ndebug = false\n",
        );
        file(
            "app/Cargo.toml",
            "[package]\nname = \"the-app\"\nedition = \"2024\"\n[features]\nextra = [\"base/extra\"]\n\
             [dependencies]\nbase = { path = \"../base\" }\nmarks = { path = \"../marks\" }\n",
        );
        file(
            "app/build.rs",
            "fn main() { println!(\"cargo::rerun-if-changed=build.rs\"); }",
        );
        file("app/src/lib.rs", "pub fn one() -> u8 { base::one() }");
        file(
            "app/src/main.rs",
            "fn main() { marks::none!(); println!(\"{}\", the_app::one()); }",
        );
        file(
            "app/tests/one.rs",
            "#[test] fn one() { assert_eq!(the_app::one(), 1); }",
        );
        file(
            "base/Cargo.toml",
            "[package]\nname = \"base\"\nedition = \"2024\"\n[features]\nextra = []\n",
        );
        file("base/src/lib.rs", "pub fn one() -> u8 { 1 }");
        file(
            "marks/Cargo.toml",
            "[package]\nname = \"marks\"\nedition = \"2024\"\n[lib]\nproc-macro = true\n",
        );
        file(
            "marks/src/lib.rs",
            "#[proc_macro] pub fn none(_: proc_macro::TokenStream) -> proc_macro::TokenStream { Default::default() }",
        );
        let builds = Builds::of(folder.path()).expect("cargo knows the workspace");
        Self { folder, builds }
    }

    fn cargo(&self, words: &str) -> Swept {
        let words: Vec<&str> = words.split(' ').collect();
        self.builds.cargo(&words).expect("cargo succeeds")
    }

    /// What cargo compiles for these words now, and compiles.
    fn compiled(&self, words: &str) -> Vec<String> {
        let output = Command::new("cargo")
            .args(words.split(' '))
            .current_dir(self.folder.path())
            .env("CARGO_TERM_COLOR", "never")
            .output()
            .expect("cargo starts");
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{said}");
        said.lines()
            .filter_map(|line| line.trim().strip_prefix("Compiling "))
            .chain(
                said.lines()
                    .filter_map(|line| line.trim().strip_prefix("Checking ")),
            )
            .map(|line| line.split(' ').next().unwrap_or(line).to_owned())
            .collect()
    }

    fn target(&self) -> PathBuf {
        self.folder.path().join("target")
    }

    /// The units on disk that hold anything, as `base/0123456789abcdef`.
    fn units(&self) -> Vec<String> {
        let build = self.target().join("debug/build");
        let mut units = Vec::new();
        for package in names(&build) {
            for unit in names(&build.join(&package)) {
                if build
                    .join(&package)
                    .join(&unit)
                    .join("fingerprint")
                    .exists()
                {
                    units.push(format!("{package}/{unit}"));
                }
            }
        }
        units.sort();
        units
    }

    fn incremental(&self) -> Vec<String> {
        names(&self.target().join("debug/incremental"))
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Sets everything under `path` back in time, folders after what is in them.
fn age(path: &Path, by: Duration) {
    if path.is_dir() {
        for inner in fs::read_dir(path).expect("a folder").flatten() {
            age(&inner.path(), by);
        }
    }
    let file = File::open(path).expect("a file or folder");
    let then = SystemTime::now() - by;
    file.set_times(FileTimes::new().set_modified(then).set_accessed(then))
        .expect("the time is set");
}

#[test]
fn what_an_earlier_feature_set_built_goes_and_the_rest_is_still_fresh() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let (units, incremental) = (workspace.units(), workspace.incremental());

    // The same command in a changed project: here the program now always asks for the feature.
    let manifest = workspace.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("[features]\n", "[features]\ndefault = [\"extra\"]\n"),
    )
    .expect("the manifest is changed");
    let swept = workspace.cargo("build --workspace");

    assert!(swept.units > 0 && swept.removed > 0, "{swept}");
    assert_eq!(workspace.units().len(), units.len());
    assert_ne!(workspace.units(), units);
    assert_eq!(workspace.incremental().len(), incremental.len());
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn commands_keep_what_each_of_them_uses() {
    let workspace = Workspace::new();
    let commands = [
        "build --workspace",
        "check --workspace --all-targets",
        "test --workspace --no-run",
        "build --workspace --features extra",
    ];
    for words in commands {
        workspace.cargo(words);
    }
    for words in commands {
        let swept = workspace.cargo(words);
        assert_eq!((swept.units, swept.removed), (0, 0), "{words}: {swept}");
        assert_eq!(workspace.compiled(words), [""; 0], "{words}");
    }
}

#[test]
fn what_two_commands_build_each_for_itself_is_named_with_the_reason() {
    let workspace = Workspace::new();
    let why = |swept: &Swept| -> Vec<(String, String)> {
        let twice = swept
            .twice
            .iter()
            .find(|twice| twice.command == "build --workspace");
        let causes = twice.map_or_else(Vec::new, |twice| twice.causes.clone());
        causes
            .into_iter()
            .map(|(name, asked)| (name, asked.join(" ")))
            .collect()
    };
    workspace.cargo("build --workspace");
    let same = workspace.cargo("test --workspace --no-run");
    assert_eq!(why(&same), []);

    let mut causes = why(&workspace.cargo("test --workspace --no-run --features extra"));
    causes.sort();
    assert_eq!(
        causes,
        ["base", "the-app"].map(|name| (name.to_owned(), "extra".to_owned()))
    );

    // Left to itself, cargo gives a macro crate debug info in one of the two only.
    let manifest = workspace.folder.path().join("Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    let (text, _) = text.split_once("[profile").expect("a profile");
    fs::write(&manifest, text).expect("the manifest is changed");
    workspace.cargo("build --workspace");
    let causes = why(&workspace.cargo("test --workspace --no-run"));
    assert!(
        causes
            .iter()
            .any(|(name, asked)| name == "marks" && asked.contains("debug=")),
        "{causes:?}"
    );
}

#[test]
fn a_change_of_code_is_compiled_over_the_old_and_leaves_nothing() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let units = workspace.units();
    let incremental = workspace.incremental();
    for value in 2..5 {
        fs::write(
            workspace.folder.path().join("base/src/lib.rs"),
            format!("pub fn one() -> u8 {{ {value} }}"),
        )
        .expect("the code is changed");
        workspace.cargo("build --workspace");
    }
    assert_eq!(workspace.units(), units);
    assert_eq!(workspace.incremental(), incremental);
}

#[test]
fn what_a_cargo_without_us_built_stays_for_a_day() {
    let workspace = Workspace::new();
    workspace.compiled("build --workspace --features extra");
    let theirs = workspace.units().len();

    workspace.cargo("build --workspace");
    assert!(workspace.units().len() > theirs);

    age(
        &workspace.target().join("debug/build"),
        Duration::from_hours(25),
    );
    let swept = workspace.cargo("build --workspace");
    assert!(swept.units > 0, "{swept}");
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn a_command_not_run_for_days_lets_go() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    workspace.cargo("build --workspace");
    let both = workspace.units().len();
    for note in names(&workspace.target().join("sweep")) {
        age(
            &workspace.target().join("sweep").join(note),
            Duration::from_hours(73),
        );
    }
    age(
        &workspace.target().join("debug/build"),
        Duration::from_hours(73),
    );

    workspace.cargo("build --workspace");

    assert!(workspace.units().len() < both);
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn over_the_limit_only_what_ran_last_is_sure_to_stay() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    let tight = workspace.builds.clone().limit(1);
    let swept = tight
        .cargo(&["build", "--workspace"])
        .expect("cargo succeeds");
    assert!(swept.units > 0 && swept.kept > 1, "{swept}");
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn nothing_is_touched_while_another_cargo_is_at_work() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    let mut run = workspace.builds.run(&["build", "--workspace"]);
    assert!(!run.read("a line of the program"));
    let lock = File::open(workspace.target().join("debug/.cargo-build-lock")).expect("the lock");
    lock.lock().expect("it is free");
    let units = workspace.units();

    let swept = run.sweep().expect("a sweep");

    assert!(swept.busy);
    assert_eq!(workspace.units(), units);
}

#[test]
fn only_units_and_incremental_folders_are_ever_removed() {
    let workspace = Workspace::new();
    let picture = workspace.target().join("preview/main.png");
    fs::create_dir_all(picture.parent().expect("a folder")).expect("a folder");
    fs::write(&picture, "a picture").expect("a file");
    workspace.cargo("build --workspace");
    age(
        &workspace.target().join("preview"),
        Duration::from_hours(1000),
    );

    workspace
        .builds
        .clone()
        .limit(1)
        .cargo(&["check", "--workspace"])
        .expect("cargo succeeds");

    assert!(picture.exists());
    assert!(workspace.target().join("debug/the-app").exists());
}

#[test]
fn a_command_that_fails_says_so_and_sweeps_nothing() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let units = workspace.units();
    fs::write(workspace.folder.path().join("base/src/lib.rs"), "not rust").expect("a file");

    let failed = workspace.builds.cargo(&["build", "--workspace"]);

    assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
    assert_eq!(workspace.units(), units);
}

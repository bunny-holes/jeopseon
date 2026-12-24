//! What stays and what goes, with the cargo that runs these tests, on a small workspace made for each.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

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

/// Moves everything under `path` back in time, as if nothing had happened for so long. What was newer stays newer.
fn age(path: &Path, by: Duration) {
    let found = path.symlink_metadata().expect("a file or folder");
    if found.is_dir() {
        for inner in fs::read_dir(path).expect("a folder").flatten() {
            age(&inner.path(), by);
        }
    }
    let then = found.modified().expect("a time") - by;
    let file = File::open(path).expect("a file or folder");
    file.set_times(FileTimes::new().set_modified(then))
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
    // Builds the program, then what `words` say, and gives what those build again and why.
    let again = |words: &str| -> Vec<String> {
        workspace.cargo("build --workspace");
        let swept = workspace.cargo(words);
        let mut twice = swept.twice.iter();
        let causes = twice
            .find(|twice| twice.command == "build --workspace")
            .map_or_else(Vec::new, |twice| twice.causes.clone());
        let mut causes: Vec<String> = causes
            .into_iter()
            .map(|(name, asked)| format!("{name} {}", asked.join(" ")))
            .collect();
        causes.sort();
        causes
    };
    let (same, other) = (
        "test --workspace --no-run",
        "test --workspace --no-run --features extra",
    );
    again(same);
    assert_eq!(again(same), [""; 0]);

    again(other);
    assert_eq!(again(other), ["base extra", "the-app extra"]);

    // Left to itself, cargo gives a macro crate debug info in one of the two only.
    let manifest = workspace.folder.path().join("Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    let (text, _) = text.split_once("[profile").expect("a profile");
    fs::write(&manifest, text).expect("the manifest is changed");
    assert_eq!(again(same), [""; 0], "the tests have not run with it yet");
    let causes = again(same);
    assert!(
        causes.iter().any(|cause| cause.starts_with("marks debug=")),
        "{causes:?}"
    );
}

#[test]
fn a_crate_for_the_build_script_and_for_the_program_is_not_a_second_build() {
    let workspace = Workspace::new();
    let manifest = workspace.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    let script = "[build-dependencies]\nbase = { path = \"../base\", features = [\"extra\"] }\n";
    fs::write(&manifest, format!("{text}{script}")).expect("the manifest is changed");
    let commands = ["check --workspace", "build --workspace"];
    for words in commands.repeat(2) {
        workspace.cargo(words);
    }
    for words in commands {
        let swept = workspace.cargo(words);
        assert_eq!(swept.twice, [], "{words}");
    }
}

#[test]
fn a_shell_that_turns_incremental_off_does_not_get_a_build_of_its_own() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let units = workspace.units();
    let here = std::env::current_exe().expect("this test");
    let output = Command::new(here)
        .args(["--exact", "build_where_the_environment_says", "--ignored"])
        .env("CARGO_INCREMENTAL", "0")
        .env("WORKSPACE", workspace.folder.path())
        .output()
        .expect("the test starts itself");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(workspace.units(), units);
}

#[test]
#[ignore = "started by the test above, in another environment"]
fn build_where_the_environment_says() {
    let folder = std::env::var_os("WORKSPACE").expect("the test above says where");
    let builds = Builds::of(folder).expect("cargo knows the workspace");
    builds
        .cargo(&["build", "--workspace"])
        .expect("cargo succeeds");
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
fn what_a_cargo_without_us_built_stays_until_it_was_built_anew() {
    let workspace = Workspace::new();
    let theirs = "build --package base --features extra";
    workspace.compiled(theirs);

    // However long ago that was: a check is another thing than a build.
    age(workspace.folder.path(), Duration::from_hours(1000));
    workspace.cargo("check --package base");
    assert_eq!(workspace.compiled(theirs), [""; 0]);

    // The same crate without the feature, more than a day after it.
    let swept = workspace.cargo("build --package base");
    assert_eq!(swept.units, 1, "{swept}");
    assert_eq!(workspace.compiled("build --package base"), [""; 0]);
    assert_eq!(workspace.compiled(theirs), ["base"]);
}

#[test]
fn a_command_lets_go_when_others_ran_days_after_it() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    age(workspace.folder.path(), Duration::from_hours(73));
    // It is known only now that days went by, and the next run acts on it.
    workspace.cargo("build --workspace");
    let both = workspace.units().len();

    let swept = workspace.cargo("build --workspace");

    assert!(swept.units > 0 && workspace.units().len() < both, "{swept}");
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn a_pause_of_days_costs_nothing() {
    let workspace = Workspace::new();
    let commands = [
        "check --workspace --all-targets",
        "test --workspace --no-run",
    ];
    for words in commands {
        workspace.cargo(words);
    }
    age(workspace.folder.path(), Duration::from_hours(1000));

    for words in commands {
        let swept = workspace.cargo(words);
        assert_eq!((swept.units, swept.removed), (0, 0), "{words}: {swept}");
    }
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
fn nothing_goes_while_another_cargo_is_at_work_and_the_next_sweep_makes_up_for_it() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let before = workspace.units();
    let manifest = workspace.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("[features]\n", "[features]\ndefault = [\"extra\"]\n"),
    )
    .expect("the manifest is changed");
    let words = ["build", "--workspace"];
    let output = Command::new("cargo")
        .args(jeopseon_tasks::with_messages(&words))
        .current_dir(workspace.folder.path())
        .output()
        .expect("cargo starts");
    let mut run = workspace.builds.run(&words);
    assert!(!run.read("a line of the program"));
    for line in output.stdout.split(|&byte| byte == b'\n') {
        run.read(line);
    }
    let lock = File::open(workspace.target().join("debug/.cargo-build-lock")).expect("the lock");
    lock.lock().expect("it is free");
    let both = workspace.units();

    let swept = run.sweep().expect("a sweep");

    assert!(swept.busy);
    assert_eq!(workspace.units(), both);
    drop(lock);
    // Days later both are old, and it is known which of them are in use.
    age(workspace.folder.path(), Duration::from_hours(48));
    let swept = workspace.cargo("build --workspace");
    assert!(swept.units > 0, "{swept}");
    assert_eq!(workspace.units().len(), before.len());
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn nothing_goes_while_another_command_runs_what_it_built() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    let tests = workspace.builds.run(&["nextest", "run"]);
    let tight = workspace.builds.clone().limit(1);
    let words = ["build", "--workspace"];

    assert!(tight.cargo(&words).expect("cargo succeeds").busy);

    drop(tests);
    assert!(tight.cargo(&words).expect("cargo succeeds").units > 0);
}

#[test]
fn a_part_of_a_command_leaves_what_the_rest_of_it_uses() {
    let workspace = Workspace::new();
    let whole = ["test", "--workspace", "--no-run"];
    let part = ["test", "--workspace", "--no-run", "--lib"];
    workspace.builds.cargo(&whole).expect("cargo succeeds");
    let units = workspace.units();

    let swept = workspace
        .builds
        .cargo_for_part(&part, &whole)
        .expect("cargo succeeds");
    assert_eq!((swept.units, swept.removed), (0, 0), "{swept}");
    assert_eq!(workspace.units(), units);

    // What the part builds anew goes, though the whole has not run since.
    let manifest = workspace.folder.path().join("base/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("extra = []", "extra = []\ndefault = [\"extra\"]"),
    )
    .expect("the manifest is changed");
    let swept = workspace
        .builds
        .cargo_for_part(&part, &whole)
        .expect("cargo succeeds");
    assert!(swept.units > 0, "{swept}");
    assert!(workspace.units().iter().any(|unit| units.contains(unit)));
    let swept = workspace.builds.cargo(&whole).expect("cargo succeeds");
    assert!(swept.units > 0, "{swept}");
    assert_eq!(workspace.units().len(), units.len());
}

#[test]
fn only_units_and_incremental_folders_are_ever_removed() {
    let workspace = Workspace::new();
    let picture = workspace.target().join("preview/main.png");
    fs::create_dir_all(picture.parent().expect("a folder")).expect("a folder");
    fs::write(&picture, "a picture").expect("a file");
    workspace.cargo("build --workspace");
    age(workspace.folder.path(), Duration::from_hours(1000));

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

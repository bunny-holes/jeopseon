//! What stays and what goes, with the cargo that runs these tests, on a small workspace made for each.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use jeopseon_tasks::{Builds, Error, Run, Skipped, Swept};
use serde_json::Value;

/// A program on a library on another, with a build script, a macro crate and a test: every kind of unit.
struct Workspace {
    folder: tempfile::TempDir,
    builds: Builds,
}

impl Workspace {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder for the test");
        let file = |path: &str, text: &str| write(&folder.path().join(path), text);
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
        let workspace = Self { folder, builds };
        workspace.builds_in_its_own_folder();
        workspace
    }

    /// Some of these tests delete what cargo has built. A variable such as `CARGO_TARGET_DIR`, or the configuration of
    /// whoever runs them, could say that this is in a folder with other builds.
    fn builds_in_its_own_folder(&self) {
        let own = self.folder.path().canonicalize().expect("it is there");
        let output = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version=1"])
            .current_dir(&own)
            .output()
            .expect("cargo starts");
        let metadata: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        for name in ["target_directory", "build_directory"] {
            let folder = Path::new(metadata[name].as_str().expect("a folder"));
            assert!(folder.starts_with(&own), "{name} is {}", folder.display());
        }
    }

    fn cargo(&self, words: &str) -> Swept {
        let words: Vec<&str> = words.split(' ').collect();
        self.builds.cargo(&words).expect("cargo succeeds")
    }

    /// What cargo compiles for these words now, and compiles, when it is called from a shell.
    fn compiled(&self, words: &str) -> Vec<String> {
        let said = self.said(words);
        [named(&said, "Compiling "), named(&said, "Checking ")].concat()
    }

    /// What a cargo that is called from a shell says to people while it does this. There it hears nothing of what the cargo
    /// above this test told it.
    fn said(&self, words: &str) -> String {
        let output = Command::new("cargo")
            .args(words.split(' '))
            .current_dir(self.folder.path())
            .env("CARGO_TERM_COLOR", "never")
            .env_remove("CARGO_PKG_NAME")
            .env_remove("CARGO_MANIFEST_DIR")
            .output()
            .expect("cargo starts");
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{said}");
        said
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

    /// Gives these crates of the workspace a new dependency outside of it, as one from crates.io is, and the folder it is in.
    fn depend_on(&self, name: &str, users: &[&str]) -> tempfile::TempDir {
        let outside = tempfile::tempdir().expect("a folder for the test");
        let package = format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n[workspace]\n");
        write(&outside.path().join("Cargo.toml"), &package);
        let code = "pub fn one() -> u8 { 1 }";
        write(&outside.path().join("src/lib.rs"), code);
        // A text in quotes, as TOML has it.
        let place = outside.path().display().to_string();
        let dependency = format!("[dependencies.{name}]\npath = {place:?}\n");
        for user in users {
            let manifest = self.folder.path().join(user).join("Cargo.toml");
            let text = fs::read_to_string(&manifest).expect("the manifest");
            write(&manifest, &(text + &dependency));
        }
        outside
    }

    /// Makes `base` another version, and with it every unit that stands on it another one.
    fn set_version(&self, version: u8) {
        let manifest = self.folder.path().join("base/Cargo.toml");
        let text = fs::read_to_string(&manifest).expect("the manifest");
        let rest = text.lines().filter(|line| !line.starts_with("version"));
        let rest: Vec<&str> = rest.filter(|line| *line != "[package]").collect();
        let text = format!(
            "[package]\nversion = \"0.0.{version}\"\n{}\n",
            rest.join("\n")
        );
        write(&manifest, &text);
    }

    /// Leaves a file in each of these units: it is gone when the unit was built again.
    fn mark(&self, units: &[String]) {
        for unit in units {
            write(
                &self.target().join("debug/build").join(unit).join("mark"),
                "",
            );
        }
    }

    fn unmarked(&self, units: &[String]) -> Vec<String> {
        let build = self.target().join("debug/build");
        let is_unmarked = |unit: &&String| !build.join(unit).join("mark").exists();
        units.iter().filter(is_unmarked).cloned().collect()
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

/// The crates that cargo named after `word`.
fn named(said: &str, word: &str) -> Vec<String> {
    let lines = said
        .lines()
        .filter_map(|line| line.trim().strip_prefix(word));
    let names = lines.filter_map(|line| line.split(' ').next());
    names.map(str::to_owned).collect()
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
fn a_command_that_has_only_failed_since_builds_nothing_twice() {
    let workspace = Workspace::new();
    let (build, test) = ("build --workspace", "test --workspace --no-run --lib");
    for words in [build, test, build, test] {
        workspace.cargo(words);
    }
    ask_for_more(&workspace);
    workspace.cargo(test);
    let program = workspace.folder.path().join("app/src/main.rs");
    write(&program, "not rust");
    let failed = workspace.builds.cargo(&["build", "--workspace"]);
    assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
    assert_eq!(workspace.cargo(test).twice, []);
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
fn what_clippy_always_builds_for_itself_is_not_told() {
    let workspace = Workspace::new();
    // One setting for the macro crate, whether it is built for itself or for the program.
    let manifest = workspace.folder.path().join("Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    write(&manifest, &format!("{text}[profile.dev]\ndebug = false\n"));
    // Both build the macro crate, and the build script of the program.
    let commands = ["clippy --workspace --all-targets", "build --workspace"];
    for words in commands.repeat(2) {
        workspace.cargo(words);
    }
    for words in commands {
        assert_eq!(workspace.cargo(words).twice, [], "{words}");
    }

    // Another feature is still a reason.
    let other = "clippy --workspace --all-targets --features extra";
    workspace.cargo(other);
    workspace.cargo(commands[1]);
    let twice = workspace.cargo(other).twice;
    let build = twice.iter().find(|twice| twice.command == commands[1]);
    let causes = build.map(|twice| (twice.crates, twice.causes.clone()));
    let extra = |name: &str| (name.to_owned(), vec!["extra".to_owned()]);
    assert_eq!(causes, Some((1, vec![extra("the-app")])));
}

/// The flags are those the documentation of the crate gives an app that has its crates optimised.
#[test]
fn with_thin_local_lto_off_in_the_flags_a_part_or_a_check_builds_no_dependency_again() {
    let workspace = Workspace::new();
    // For the macros, and for one crate of the program too, as syn can be.
    let _shared = workspace.depend_on("shared", &["base", "marks"]);
    let flags = "[build]\nrustflags = [\"-C\", \"lto=off\"]\n";
    write(&workspace.folder.path().join(".cargo/config.toml"), flags);

    workspace.cargo("build --workspace");
    let part = workspace.said("build -p marks");
    assert_eq!(named(&part, "Compiling "), [""; 0]);
    // To be checked is another thing, but what the macros are built from is there.
    let check = workspace.said("check --workspace");
    assert_eq!(named(&check, "Compiling "), [""; 0]);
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
fn a_build_script_that_watches_what_cargo_calls_it_stays_fresh_in_a_shell() {
    let workspace = Workspace::new();
    fs::write(
        workspace.folder.path().join("app/build.rs"),
        "fn main() {\n    println!(\"cargo::rerun-if-env-changed=CARGO_PKG_NAME\");\n    \
         println!(\"cargo::rerun-if-env-changed=CARGO_MANIFEST_DIR\");\n}\n",
    )
    .expect("a file");
    // This test was given a name and a folder, as `cargo run` gives them to a task.
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
    workspace.cargo("build --workspace");
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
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
fn what_only_a_forgotten_command_used_goes_though_nobody_built_it_again() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --release");
    age(workspace.folder.path(), Duration::from_hours(73));
    workspace.cargo("check --workspace");
    assert_ne!(names(&workspace.target().join("release/build")), [""; 0]);

    let swept = workspace.cargo("check --workspace");

    assert!(swept.units > 0, "{swept}");
    let left = names(&workspace.target().join("release/build"));
    assert_eq!(left, [""; 0]);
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

/// As it goes when dependencies are added to our crates one after the other, by several commands at a time: each time the
/// crates that stand on them are other units, and what is outside stays as it is.
#[test]
fn over_the_limit_old_builds_of_ours_go_and_nothing_from_outside_is_built_again() {
    let workspace = Workspace::new();
    let outside = ["first", "second"].map(|name| workspace.depend_on(name, &["base"]));
    workspace.cargo("build --workspace");
    let mut theirs = workspace.units();
    theirs.retain(|unit| unit.starts_with("first/") || unit.starts_with("second/"));
    assert_eq!(theirs.len(), 2);
    workspace.mark(&theirs);
    // Nobody has built them since.
    for folder in [&outside[0], &outside[1], &workspace.folder] {
        age(folder.path(), Duration::from_hours(2));
    }
    let limit = 3 * workspace.cargo("build --workspace").kept;
    let tight = workspace.builds.clone().limit(limit);

    let mut gone = 0;
    for version in 1..=10 {
        workspace.set_version(version);
        // Each is a command of its own, and has built another version than the others when it is done.
        let jobs = version.to_string();
        let words = ["build", "--workspace", "--jobs", &jobs];
        let swept = tight.cargo(&words).expect("cargo succeeds");
        assert!(swept.kept <= limit && swept.over == 0, "{swept}");
        gone += swept.units;
        // This one needs nothing that is outside, nor what is between.
        let words = ["build", "--package", "marks"];
        let swept = tight.cargo(&words).expect("cargo succeeds");
        assert!(swept.kept <= limit && swept.over == 0, "{swept}");
        gone += swept.units;
    }

    assert!(gone >= 7, "{gone} went");
    assert_eq!(workspace.unmarked(&theirs), [""; 0]);
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn over_the_limit_what_was_used_within_the_hour_stays_and_the_sweep_says_how_much_that_is() {
    let workspace = Workspace::new();
    let tight = workspace.builds.clone().limit(1);
    workspace.cargo("check --workspace");
    let checked = workspace.units();
    // By a cargo that ran without us, which may be running the program.
    workspace.compiled("build --workspace --features extra");
    let program = |unit: &String| {
        let fingerprint = workspace.target().join("debug/build").join(unit);
        names(&fingerprint.join("fingerprint")).contains(&"bin-the-app".to_owned())
            && !checked.contains(unit)
    };
    let programs = || workspace.units().into_iter().filter(program);
    let theirs: Vec<String> = programs().collect();
    assert_eq!(theirs.len(), 1);

    let words = ["build", "--workspace"];
    let swept = tight.cargo(&words).expect("cargo succeeds");
    assert_eq!(swept.over, swept.kept - 1);
    assert!(swept.to_string().contains("over the limit"), "{swept}");
    assert!(checked.iter().all(|unit| workspace.units().contains(unit)));
    assert!(programs().any(|unit| unit == theirs[0]));

    age(workspace.folder.path(), Duration::from_hours(2));
    let swept = tight.cargo(&words).expect("cargo succeeds");
    assert!(swept.units > 0 && swept.kept > 1, "{swept}");
    assert_eq!(programs().count(), 1);
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn over_the_limit_what_nobody_used_for_longest_goes_first() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --release");
    age(workspace.folder.path(), Duration::from_hours(1));
    workspace.cargo("check --workspace");
    age(workspace.folder.path(), Duration::from_hours(2));
    let checked = workspace.units();
    let all = workspace.cargo("build --workspace").kept;

    let tight = workspace.builds.clone().limit(all - 1);
    let swept = tight.cargo(&["build", "--workspace"]);

    let swept = swept.expect("cargo succeeds");
    assert!(swept.units > 0 && swept.over == 0, "{swept}");
    let left = names(&workspace.target().join("release/build"));
    assert_eq!(left, [""; 0]);
    assert!(checked.iter().all(|unit| workspace.units().contains(unit)));
}

#[test]
fn over_the_limit_two_builds_of_a_crate_that_are_both_in_use_stay() {
    let workspace = Workspace::new();
    // Two commands that ask for other features, one after the other and again.
    let commands = [
        "build --workspace",
        "build --workspace --features extra",
        "build --workspace",
    ];
    for words in commands {
        workspace.cargo(words);
    }
    let units = workspace.units();
    let tight = workspace.builds.clone().limit(1);
    tight
        .cargo(&["build", "--package", "marks"])
        .expect("cargo succeeds");
    assert_eq!(workspace.units(), units);
}

#[test]
fn what_a_failed_try_built_takes_the_place_of_the_try_before_and_of_nothing_else() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let good = workspace.units();
    let base = || -> Vec<String> {
        let units = workspace.units().into_iter();
        units.filter(|unit| unit.starts_with("base/")).collect()
    };
    assert_eq!(base().len(), 1);
    let program = workspace.folder.path().join("app/src/main.rs");
    let code = fs::read_to_string(&program).expect("the program");
    write(&program, "not rust");
    for version in 1..=3 {
        workspace.set_version(version);
        let tried = ["build", "--workspace", "--jobs", "2"];
        let failed = workspace.builds.cargo(&tried);
        assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
    }
    assert_eq!(base().len(), 4);

    // Whoever sweeps next, and one that has no room to spare.
    let other = ["build", "--package", "marks"];
    workspace.builds.cargo(&other).expect("cargo succeeds");
    let left = base();
    assert_eq!(left.len(), 2);
    let tight = workspace.builds.clone().limit(1);
    tight.cargo(&other).expect("cargo succeeds");
    assert_eq!(base(), left);
    assert!(good.iter().all(|unit| workspace.units().contains(unit)));
    let mut last = left;
    last.retain(|unit| !good.contains(unit));

    // The change is good after all: what is there is used, and what was before goes.
    workspace.mark(&last);
    write(&program, &code);
    workspace.cargo("build --workspace");
    assert_eq!(workspace.unmarked(&last), [""; 0]);
    assert_eq!(base(), last);
}

#[test]
fn what_is_not_laid_out_as_cargo_does_now_stays() {
    let mut workspace = Workspace::new();
    workspace.cargo("build --workspace");
    workspace.builds = workspace.builds.limit(1);
    let target = workspace.target();
    let others = [
        // Of a cargo before 1.100.
        "debug/build/serde-0123456789abcdef/out/lib.rs",
        // Of an editor that has a target folder of its own in here.
        "rust-analyzer/debug/build/serde/0123456789abcdef/fingerprint/lib-serde",
    ];
    for path in others {
        fs::create_dir_all(target.join(path).parent().expect("a folder")).expect("a folder");
        fs::write(target.join(path), "").expect("a file");
    }
    fs::write(target.join("rust-analyzer/debug/.cargo-build-lock"), "").expect("a file");
    fs::write(target.join("rust-analyzer/.rustc_info.json"), "{}").expect("a file");
    age(workspace.folder.path(), Duration::from_hours(1000));

    workspace.cargo("check --workspace");

    for path in others {
        assert!(target.join(path).exists(), "{path}");
    }
}

/// Runs cargo as a program does that starts it itself, and gives the `Run` as it is when cargo has built everything. For
/// `nextest run` that is when the tests begin.
fn built<'a>(workspace: &'a Workspace, words: &[&str]) -> Run<'a> {
    let mut cargo = workspace.builds.command(words);
    let output = cargo.output().expect("cargo starts");
    let mut run = workspace.builds.run(words);
    assert!(!run.read("a line of the program"));
    for line in output.stdout.split(|&byte| byte == b'\n') {
        run.read(line);
    }
    run
}

/// From now on the app always asks for the feature of its library.
fn ask_for_more(workspace: &Workspace) {
    let manifest = workspace.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("[features]\n", "[features]\ndefault = [\"extra\"]\n"),
    )
    .expect("the manifest is changed");
}

#[test]
fn nothing_goes_while_another_cargo_is_at_work_and_the_next_sweep_makes_up_for_it() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let before = workspace.units();
    ask_for_more(&workspace);
    let run = built(&workspace, &["build", "--workspace"]);
    let lock = File::open(workspace.target().join("debug/.cargo-build-lock")).expect("the lock");
    lock.lock().expect("it is free");
    let both = workspace.units();

    let swept = run.sweep().expect("a sweep");

    assert_eq!(swept.skipped, Some(Skipped::Busy));
    assert_eq!(workspace.units(), both);
    drop(lock);
    // Whoever sweeps next, a day later too.
    age(workspace.folder.path(), Duration::from_hours(48));
    let swept = workspace.cargo("check --workspace");
    assert!(swept.units > 0, "{swept}");
    let gone: Vec<&String> = before
        .iter()
        .filter(|unit| !workspace.units().contains(unit))
        .collect();
    assert_eq!(gone.len(), swept.units);
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn nothing_goes_while_another_command_has_not_said_yet_what_it_uses() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    ask_for_more(&workspace);
    let starting = workspace.builds.run(&["nextest", "run"]);
    let words = ["build", "--workspace"];

    let swept = workspace.builds.cargo(&words).expect("cargo succeeds");
    assert_eq!(swept.skipped, Some(Skipped::Busy));

    drop(starting);
    let swept = workspace.builds.cargo(&words).expect("cargo succeeds");
    assert!(swept.units > 0, "{swept}");
}

#[test]
fn others_sweep_while_tests_run_and_leave_what_those_run() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace --features extra");
    let before = workspace.units();
    // The tests are built, and run for as long as `testing` is there.
    let testing = built(&workspace, &["nextest", "run", "--workspace"]);
    let mut run = workspace.units();
    run.retain(|unit| !before.contains(unit));
    workspace.mark(&run);
    let tight = workspace.builds.clone().limit(1);
    let words = ["check", "--workspace"];
    // They take long.
    age(workspace.folder.path(), Duration::from_hours(100));

    for words in [words, words] {
        let swept = tight.cargo(&words).expect("cargo succeeds");
        assert_eq!(swept.skipped, None);
        assert_eq!(workspace.unmarked(&run), [""; 0], "{swept}");
    }
    assert!(!before.iter().all(|unit| workspace.units().contains(unit)));
    assert!(matches!(workspace.builds.clean(), Err(Error::Busy)));

    drop(testing);
    tight.cargo(&words).expect("cargo succeeds");
    assert_ne!(workspace.unmarked(&run), [""; 0]);
}

#[test]
fn a_command_that_runs_again_leaves_what_its_first_run_still_uses() {
    let workspace = Workspace::new();
    let words = "nextest run --workspace";
    let testing = built(&workspace, &words.split(' ').collect::<Vec<_>>());
    let run = workspace.units();
    workspace.mark(&run);
    ask_for_more(&workspace);

    let swept = workspace.cargo(words);

    assert_eq!((swept.units, swept.skipped), (0, None), "{swept}");
    assert_eq!(workspace.unmarked(&run), [""; 0]);
    drop(testing);
    assert!(workspace.cargo(words).units > 0);
}

#[test]
fn a_test_that_fails_leaves_the_builds_in_order() {
    let workspace = Workspace::new();
    workspace.cargo("nextest run --workspace");
    let units = workspace.units().len();
    ask_for_more(&workspace);
    let test = workspace.folder.path().join("app/tests/one.rs");
    fs::write(test, "#[test] fn one() { assert_eq!(the_app::one(), 2); }")
        .expect("the test is changed");

    let failed = workspace.builds.cargo(&["nextest", "run", "--workspace"]);

    assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
    assert_eq!(workspace.units().len(), units);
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

    // Another feature may be what only the part builds with. It is known when the whole has run.
    let manifest = workspace.folder.path().join("base/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("extra = []", "extra = []\ndefault = [\"extra\"]"),
    )
    .expect("the manifest is changed");
    workspace
        .builds
        .cargo_for_part(&part, &whole)
        .expect("cargo succeeds");
    let swept = workspace.builds.cargo(&whole).expect("cargo succeeds");
    assert!(swept.units > 0, "{swept}");
    assert_eq!(workspace.units().len(), units.len());
}

#[test]
fn a_part_keeps_the_other_build_of_a_crate_it_uses_one_of() {
    let workspace = Workspace::new();
    // The library is there twice: with the feature for the build script, and without it for the program.
    let manifest = workspace.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    let script = "[build-dependencies]\nbase = { path = \"../base\", features = [\"extra\"] }\n";
    fs::write(&manifest, format!("{text}{script}")).expect("the manifest is changed");
    let whole = ["build", "--workspace"];
    workspace.builds.cargo(&whole).expect("cargo succeeds");

    let part = ["build", "--package", "base"];
    let swept = workspace
        .builds
        .cargo_for_part(&part, &whole)
        .expect("cargo succeeds");

    assert_eq!(swept.units, 0, "{swept}");
    assert_eq!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn messages_nobody_understands_remove_nothing() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let units = workspace.units();
    let mut run = workspace.builds.run(&["build", "--workspace"]);
    assert!(run.read(r#"{"reason":"compiler-artifact","paths":["/somewhere/else"]}"#));
    assert!(run.read(r#"{"reason":"build-finished","success":true}"#));

    let swept = run.sweep().expect("a sweep");

    assert_eq!(swept.skipped, Some(Skipped::Unknown));
    assert_eq!(workspace.units(), units);
    assert_eq!(workspace.cargo("build --workspace").units, 0);
}

#[test]
fn two_checkouts_that_build_in_one_folder_keep_out_of_each_others_way() {
    let (one, two) = (Workspace::new(), Workspace::new());
    let shared = tempfile::tempdir().expect("a folder for both");
    let config = format!("[build]\ntarget-dir = {:?}\n", shared.path().join("target"));
    let builds = [&one, &two].map(|workspace| {
        let folder = workspace.folder.path().join(".cargo");
        fs::create_dir(&folder).expect("a folder");
        fs::write(folder.join("config.toml"), &config).expect("the setting");
        Builds::of(workspace.folder.path()).expect("cargo knows the workspace")
    });
    let manifest = two.folder.path().join("app/Cargo.toml");
    let text = fs::read_to_string(&manifest).expect("the manifest");
    fs::write(
        &manifest,
        text.replace("[features]\n", "[features]\ndefault = [\"extra\"]\n"),
    )
    .expect("the manifest is changed");
    let words = ["build", "--workspace"];
    for builds in &builds {
        builds.cargo(&words).expect("cargo succeeds");
    }
    for builds in &builds {
        let swept = builds.cargo(&words).expect("cargo succeeds");
        assert_eq!(swept.units, 0, "{swept}");
    }
}

#[test]
fn a_clock_that_was_ahead_costs_nobody_anything() {
    let workspace = Workspace::new();
    let commands = ["check --workspace", "build --workspace"];
    for words in commands {
        workspace.cargo(words);
    }
    let notes = workspace.target().join("sweep");
    let ahead = SystemTime::now() + Duration::from_hours(4 * 24);
    for note in names(&notes)
        .iter()
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|end| end == "units")
        })
        .take(1)
    {
        let note = File::open(notes.join(note)).expect("a note");
        note.set_times(FileTimes::new().set_modified(ahead))
            .expect("the time is set");
    }
    for words in commands.repeat(2) {
        assert_eq!(workspace.cargo(words).units, 0, "{words}");
    }
}

#[cfg(unix)]
#[test]
fn a_folder_nobody_may_write_to_is_deleted_too() {
    use std::os::unix::fs::PermissionsExt as _;

    let workspace = Workspace::new();
    let script = workspace.folder.path().join("app/build.rs");
    let text = "fn main() {\n    let folder = std::path::Path::new(&std::env::var_os(\"OUT_DIR\").unwrap()).join(\"sealed\");\n    \
                std::fs::create_dir_all(&folder).unwrap();\n    std::fs::write(folder.join(\"file\"), \"\").unwrap();\n    \
                use std::os::unix::fs::PermissionsExt;\n    \
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();\n}\n";
    fs::write(script, text).expect("the build script is changed");
    workspace.cargo("build --workspace");
    ask_for_more(&workspace);

    let swept = workspace.cargo("build --workspace");

    assert!(swept.units > 0 && swept.stuck.is_empty(), "{swept}");
    let left: Vec<String> = names(&workspace.target().join("sweep"));
    assert!(
        !left.iter().any(|name| name.starts_with("gone-")),
        "{left:?}"
    );
    // For the folder of the test itself.
    for package in names(&workspace.target().join("debug/build")) {
        for unit in names(&workspace.target().join("debug/build").join(&package)) {
            let sealed = workspace
                .target()
                .join("debug/build")
                .join(&package)
                .join(unit)
                .join("out/sealed");
            if sealed.exists() {
                fs::set_permissions(sealed, fs::Permissions::from_mode(0o700)).expect("it is ours");
            }
        }
    }
}

#[test]
fn everything_cargo_built_goes_when_asked_and_nothing_else() {
    let workspace = Workspace::new();
    workspace.cargo("build --workspace");
    let target = workspace.target();
    for path in ["preview/main.png", "debug/App.app/Contents/program"] {
        fs::create_dir_all(target.join(path).parent().expect("a folder")).expect("a folder");
        fs::write(target.join(path), "the app's own").expect("a file");
    }

    let testing = workspace.builds.run(&["nextest", "run"]);
    assert!(matches!(workspace.builds.clean(), Err(Error::Busy)));
    assert_ne!(workspace.units(), [""; 0]);
    drop(testing);

    let swept = workspace.builds.clean().expect("nobody is at work");
    assert!(swept.removed > 0, "{swept}");
    assert_eq!(workspace.units(), [""; 0]);
    assert!(!target.join("debug/the-app").exists());
    assert!(target.join("preview/main.png").exists());
    assert!(target.join("debug/App.app/Contents/program").exists());
    assert_ne!(workspace.compiled("build --workspace"), [""; 0]);
}

#[test]
fn only_units_and_incremental_folders_are_ever_removed() {
    let workspace = Workspace::new();
    let picture = workspace.target().join("preview/main.png");
    fs::create_dir_all(picture.parent().expect("a folder")).expect("a folder");
    fs::write(&picture, "a picture").expect("a file");
    workspace.cargo("build --workspace");
    age(workspace.folder.path(), Duration::from_hours(1000));

    let tight = workspace.builds.clone().limit(1);
    tight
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

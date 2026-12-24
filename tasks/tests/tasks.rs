//! What the shared tasks do in a workspace, started as a person starts them.

use std::fs;
use std::path::Path;
use std::process::Command;

mod shared;
use shared::here;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

/// The crates that have a program with tests in `target`: cargo names what it knows of such a unit `test-lib-model`.
fn tested(target: &Path) -> Vec<String> {
    let inside = |folder: &Path| -> Vec<_> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect()
    };
    let packages = inside(&target.join("debug/build"));
    let mut tested: Vec<String> = packages
        .iter()
        .filter(|package| {
            let units = inside(package);
            let files = units
                .iter()
                .flat_map(|unit| inside(&unit.join("fingerprint")));
            files
                .filter_map(|file| file.file_name()?.to_str().map(str::to_owned))
                .any(|name| name.starts_with("test-"))
        })
        .filter_map(|package| package.file_name()?.to_str().map(str::to_owned))
        .collect();
    tested.sort();
    tested
}

#[test]
fn the_tests_of_one_crate_are_built_without_those_of_crates_that_have_none() {
    let folder = tempfile::tempdir().expect("a folder for the test");
    let file = |path: &str, text: &str| write(&folder.path().join(path), text);
    file(
        "Cargo.toml",
        "[workspace]\nmembers = [\"model\", \"window\", \"panel\"]\nresolver = \"3\"\n",
    );
    file(
        "model/Cargo.toml",
        "[package]\nname = \"model\"\nedition = \"2024\"\n",
    );
    file("model/src/lib.rs", "#[test] fn one() { assert_eq!(1, 1); }");
    // They take long to compile, and say that they have no tests.
    for name in ["window", "panel"] {
        let manifest =
            format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n[lib]\ntest = false\n");
        file(&format!("{name}/Cargo.toml"), &manifest);
        file(&format!("{name}/src/lib.rs"), "pub fn draw() {}");
    }
    let run = |program: &Path, words: &[&str]| {
        let mut command = Command::new(program);
        command
            .args(words)
            .current_dir(folder.path())
            .output()
            .expect("it starts")
    };
    assert!(
        run(Path::new("cargo"), &["generate-lockfile"])
            .status
            .success()
    );

    let test = run(&here(), &["test", "-p", "model"]);
    let said = String::from_utf8_lossy(&test.stderr).into_owned();
    assert!(test.status.success(), "{said}");
    assert!(said.contains("1 test run: 1 passed"), "{said}");
    assert_eq!(tested(&folder.path().join("target")), ["model"]);

    let none = run(&here(), &["test", "-p", "window"]);
    let said = String::from_utf8_lossy(&none.stderr).into_owned();
    assert!(
        !none.status.success() && said.contains("no tests in window"),
        "{said}"
    );
}

//! A task that is told to end leaves nothing running.

#![cfg(unix)]

use std::fs;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use jeopseon_tasks::Builds;

/// The example `here`, which cargo builds with the tests.
fn here() -> PathBuf {
    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version=1"])
        .output()
        .expect("cargo starts");
    let text = String::from_utf8(output.stdout).expect("JSON");
    let (_, rest) = text
        .split_once("\"target_directory\":\"")
        .expect("a target directory");
    let (target, _) = rest.split_once('"').expect("the end of it");
    let program = Path::new(target).join("debug/examples/here");
    assert!(
        program.exists(),
        "{} is built with the tests",
        program.display()
    );
    program
}

fn alive(pid: &str) -> bool {
    let asked = Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status();
    asked.is_ok_and(|status| status.success())
}

/// Waits until `done` gives something, for as long as a busy computer may take.
fn wait<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = done() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "waited too long for {what}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_task_told_to_end_takes_cargo_and_what_that_started_with_it() {
    let folder = tempfile::tempdir().expect("a folder for the test");
    let file = |path: &str| folder.path().join(path);
    fs::create_dir(file("src")).expect("a folder");
    fs::write(
        file("Cargo.toml"),
        "[package]\nname = \"slow\"\nedition = \"2024\"\n[workspace]\n",
    )
    .expect("a file");
    fs::write(file("src/lib.rs"), "").expect("a file");
    // It says who it is and who started it, which is cargo, and then takes its time.
    fs::write(
        file("build.rs"),
        "fn main() {\n    let ids = format!(\"{} {}\", std::process::id(), std::os::unix::process::parent_id());\n    \
         std::fs::write(\"ids.new\", ids).unwrap();\n    std::fs::rename(\"ids.new\", \"ids\").unwrap();\n    \
         std::thread::sleep(std::time::Duration::from_secs(120));\n}\n",
    )
    .expect("a file");
    let made = Command::new("cargo")
        .arg("generate-lockfile")
        .current_dir(folder.path())
        .output()
        .expect("cargo starts");
    assert!(made.status.success());

    let mut task = Command::new(here())
        .arg("check")
        .current_dir(folder.path())
        .process_group(0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the task starts");
    let ids = wait("the build script", || fs::read_to_string(file("ids")).ok());
    let started: Vec<&str> = ids.split(' ').collect();
    assert!(started.iter().all(|pid| alive(pid)));

    // To the task alone, as a tool does that gives up on a command.
    let told = Command::new("kill")
        .args(["-s", "TERM", &task.id().to_string()])
        .status();
    assert!(told.is_ok_and(|status| status.success()));

    let status = task.wait().expect("the task ends");
    assert_eq!(status.code(), Some(128 + 15));
    for pid in started {
        wait("what it started to end", || (!alive(pid)).then_some(()));
    }
    // Cargo's lock went with it.
    assert!(Builds::of(folder.path()).is_ok());
}

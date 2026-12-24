//! For the tests that start tasks as a person does.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The example `here`, which cargo builds with the tests.
pub(crate) fn here() -> PathBuf {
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

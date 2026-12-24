//! What an app finds on Windows, where the ending of a file says whether it is a program.

#![cfg(windows)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "started by the test below, with a `PATH` of its own"]
fn app() {
    let tools = PathBuf::from(env::var_os("TOOLS").expect("the test says where"));
    let found = jeopseon_programs::find("tool").expect("it is on the path");
    let called = found.to_string_lossy().to_lowercase();
    let program = tools.join("tool.cmd").to_string_lossy().to_lowercase();
    assert_eq!(called, program, "not the script for Unix beside it");
    assert_eq!(
        jeopseon_programs::find("tool.cmd"),
        Some(tools.join("tool.cmd"))
    );
    assert_eq!(jeopseon_programs::find("notes"), None);

    let output = jeopseon_programs::command("tool").arg("you").output();
    let output = output.expect("a script of Windows starts too");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello you");
    let missing = jeopseon_programs::command("no-such-tool").output();
    let missing = missing.map_err(|error| error.kind());
    assert_eq!(missing.err(), Some(std::io::ErrorKind::NotFound));
}

#[test]
fn a_program_is_known_by_its_ending() {
    let tools = tempfile::tempdir().expect("a folder for the test");
    for (name, text) in [
        ("tool", "#!/bin/sh\necho 'for a shell of Unix'\n"),
        ("tool.cmd", "@echo hello %1\r\n"),
        ("notes", "no program"),
    ] {
        fs::write(tools.path().join(name), text).expect("a file");
    }
    let output = Command::new(env::current_exe().expect("this test is a program"))
        .args(["--exact", "app", "--ignored", "--nocapture"])
        .env("PATH", tools.path())
        .env("TOOLS", tools.path())
        .output()
        .expect("the test starts itself");
    assert!(output.status.success(), "{output:?}");
}

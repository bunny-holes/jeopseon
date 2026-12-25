//! What another system answers that is asked for an app for a Mac.

#![cfg(not(target_os = "macos"))]

use jeopseon_tasks::Error;
use jeopseon_tasks::mac::{self, App, Running};

#[test]
fn nothing_is_made_and_nothing_is_run() {
    let folder = tempfile::tempdir().expect("a folder for the test");
    let place = folder.path().join("built/App.app");
    let refused = [
        App::beside(&place).map(drop),
        Running::of("org.example.app").map(drop),
        mac::identities("Apple Development").map(drop),
        mac::open(&place, &[]),
    ];
    for answer in refused {
        assert!(matches!(answer, Err(Error::Unsupported)), "{answer:?}");
    }
    let there = std::fs::read_dir(folder.path()).expect("a folder").count();
    assert_eq!(there, 0);
}

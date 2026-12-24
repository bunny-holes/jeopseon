//! What is there while a file is replaced, and what is left when that fails.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use jeopseon_files::{replace, replace_quickly, replace_unsynced};

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("a folder").flatten();
    let mut names: Vec<_> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_file_is_made_with_its_folder_and_then_replaced() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("app/settings.json");
    replace(&path, "one")?;
    assert_eq!(fs::read_to_string(&path)?, "one");
    replace(&path, "another")?;
    assert_eq!(fs::read_to_string(&path)?, "another");
    for text in ["quickly", "and once more"] {
        replace_quickly(&path, text)?;
        assert_eq!(fs::read_to_string(&path)?, text, "it is there on return");
    }
    replace_unsynced(&path, "")?;
    assert_eq!(fs::read_to_string(&path)?, "");
    assert_eq!(names(&folder.path().join("app")), ["settings.json"]);
    Ok(())
}

#[test]
fn who_reads_it_finds_all_of_one() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("settings.json");
    let whole = |letter: &str| letter.repeat(200_000);
    replace(&path, whole("a"))?;
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let writers: Vec<_> = ["b", "c", "d"]
            .into_iter()
            .map(|letter| {
                scope.spawn(|| {
                    let text = whole(letter);
                    (0..60).try_for_each(|_| replace_unsynced(&path, &text))
                })
            })
            .collect();
        let reader = scope.spawn(|| -> io::Result<()> {
            while !done.load(Ordering::Relaxed) {
                let text = fs::read(&path)?;
                assert_eq!(text.len(), 200_000);
                assert!(text.iter().all(|&byte| byte == text[0]), "it is mixed");
            }
            Ok(())
        });
        let written: io::Result<()> = writers
            .into_iter()
            .try_for_each(|writer| writer.join().expect("it does not panic"));
        done.store(true, Ordering::Relaxed);
        reader.join().expect("every reading was whole")?;
        written
    })?;
    assert_eq!(names(folder.path()), ["settings.json"]);
    Ok(())
}

#[test]
fn what_cannot_be_replaced_stays_and_nothing_is_left_beside_it() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("folder");
    fs::create_dir(&path)?;
    fs::write(path.join("in it"), "text")?;
    assert!(replace(&path, "text").is_err());
    assert_eq!(names(folder.path()), ["folder"]);
    assert_eq!(names(&path), ["in it"]);

    fs::create_dir(path.join("inner"))?;
    assert!(replace(path.join("inner/.."), "text").is_err());
    assert_eq!(names(folder.path()), ["folder"]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn it_is_for_its_owner_alone_and_a_link_to_it_stays() -> io::Result<()> {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let folder = tempfile::tempdir()?;
    let (own, app) = (folder.path().join("dotfiles"), folder.path().join("app"));
    fs::create_dir(&own)?;
    fs::create_dir(&app)?;
    let (kept, link) = (own.join("settings.json"), app.join("settings.json"));
    symlink("../dotfiles/settings.json", &link)?;
    replace(&link, "one")?;
    assert_eq!(fs::read_to_string(&kept)?, "one", "it was not there yet");
    fs::set_permissions(&kept, fs::Permissions::from_mode(0o644))?;

    replace(&link, "another")?;

    assert!(link.symlink_metadata()?.is_symlink());
    assert_eq!(fs::read_to_string(&kept)?, "another");
    assert_eq!(kept.metadata()?.permissions().mode() & 0o777, 0o600);
    assert_eq!(
        (names(&own), names(&app)),
        (
            vec!["settings.json".to_owned()],
            vec!["settings.json".to_owned()]
        )
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_program_that_holds_the_file_for_a_moment_is_waited_for() -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt as _;

    let folder = tempfile::tempdir()?;
    let path = folder.path().join("settings.json");
    replace(&path, "one")?;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)?;
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(std::time::Duration::from_millis(200));
            drop(held);
        });
        replace(&path, "another")
    })?;
    assert_eq!(fs::read_to_string(&path)?, "another");

    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)?;
    let refused = replace(&path, "a third").map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::PermissionDenied));
    assert_eq!(names(folder.path()), ["settings.json"]);
    Ok(())
}

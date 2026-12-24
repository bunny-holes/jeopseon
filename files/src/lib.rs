//! Replaces a file whole: whoever reads it finds the old one or the new one, whatever ends the app or the computer.
//!
//! `std::fs::write` empties a file before it fills it. When the app is ended in between, half of the person's settings
//! are left, or nothing. [`replace`] writes a new file beside the old one, and gives it the name once it is whole.
//!
//! | | Waits for the disk | After a power cut |
//! | --- | --- | --- |
//! | [`replace`] | Yes: some milliseconds, more on a disk that has much to do | The old file or the new one |
//! | [`replace_quickly`], for the thread that draws | No, a thread behind does | The same, but for a cut within that moment |
//! | [`replace_unsynced`], for what can be made again | Nobody does | The file can be empty or broken |
//!
//! Whichever it is, who reads the file afterwards finds the new one, and what ends the app alone breaks nothing.
//!
//! ```no_run
//! jeopseon_files::replace("settings.json", r#"{ "language": "ko" }"#)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # What the new file is
//!
//! - For its owner alone on Unix, from its first byte on, whatever the old one was. On Windows the folder says who may
//!   read it. So this is for what belongs to the app: settings, tokens, what it remembers. A file of the person's,
//!   such as a source file, has permissions and tags to keep.
//! - In the folder of the old one. A folder that is not there is made.
//! - Where the path is a link, what it leads to is replaced or made, and the link stays. Some people keep the settings
//!   of their apps in a folder of their own and link to them.
//!
//! # Of several at once
//!
//! Each writes a file of its own, and the last to finish counts. An app that reads a file, changes it and writes it
//! back needs a lock besides, or two such changes lose one.
//!
//! # When another program has the file open
//!
//! On Unix that is no matter. On Windows a program can open a file so that nobody replaces it meanwhile, as some virus
//! scanners do for a moment. Then this tries again for a second before it fails.
//!
//! # What it is
//!
//! A Rust implementation written here, on the standard library.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{self, Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Puts `contents` in the place of the file at `path`.
///
/// They are on the disk before they get the name of the old file, so after a power cut too it is the old one or the
/// new one. That takes its time: for the thread that draws there is [`replace_quickly`].
///
/// # Errors
///
/// When the new file cannot be written or cannot take the place. The old one is as it was, and nothing is left beside
/// it.
pub fn replace(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), |new| {
        new.write_all(contents.as_ref())?;
        new.sync_all()
    })
}

/// The same without waiting for the disk: the file is replaced on return, and a thread behind sees to it that it gets
/// there. For the settings that an app saves from the thread that draws.
///
/// # Errors
///
/// As [`replace`].
pub fn replace_quickly(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    // The app may go to another folder before the thread is at it.
    let path = path::absolute(path)?;
    replace_unsynced(&path, contents)?;
    sync_behind(path);
    Ok(())
}

/// The same for what can be made again, as a cache: nobody waits for the disk. After a power cut, and only then, the
/// file can be empty or broken.
///
/// # Errors
///
/// As [`replace`].
pub fn replace_unsynced(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), |new| new.write_all(contents.as_ref()))
}

fn put(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let path = end_of_links(path);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let (mut new, beside) = beside(&path)?;
    let written = write(&mut new);
    drop(new);
    let done = written.and_then(|()| take_the_name(&beside, &path));
    if done.is_err() {
        // The error that counts is the one before.
        let _ = fs::remove_file(&beside);
    }
    done
}

/// Has the one thread that is there for it wait until the file is on the disk.
fn sync_behind(path: PathBuf) {
    static BEHIND: OnceLock<mpsc::Sender<PathBuf>> = OnceLock::new();
    let behind = BEHIND.get_or_init(|| {
        let (give, take) = mpsc::channel::<PathBuf>();
        thread::spawn(move || {
            for path in &take {
                // What was replaced several times meanwhile is waited for once.
                let mut paths = BTreeSet::from([path]);
                paths.extend(take.try_iter());
                for path in paths {
                    // Gone, or replaced once more, it is no matter any longer.
                    let _ = OpenOptions::new()
                        .write(true)
                        .open(path)
                        .and_then(|file| file.sync_all());
                }
            }
        });
        give
    });
    // The thread takes them as long as the app runs.
    let _ = behind.send(path);
}

/// Where the link at `path` leads in the end, or `path` itself. Nothing has to be there. The system is not asked for
/// the real path of the file: on Windows it gives another name for one that is replaced just then.
fn end_of_links(path: &Path) -> PathBuf {
    let mut path = path.to_owned();
    // Links can lead in a circle. The system follows no more than some forty either.
    for _ in 0..40 {
        let Ok(next) = fs::read_link(&path) else {
            break;
        };
        // One that is no whole path starts at the folder of the link.
        path = path.with_file_name(next);
    }
    path
}

fn take_the_name(new: &Path, old: &Path) -> io::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(1);
    let start = Instant::now();
    loop {
        match fs::rename(new, old) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == io::ErrorKind::PermissionDenied
                    && start.elapsed() < PATIENCE =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

/// A new, hidden file in the folder of `path`, for its owner alone.
fn beside(path: &Path) -> io::Result<(File, PathBuf)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = path.file_name().ok_or(io::ErrorKind::InvalidFilename)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    loop {
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let mut new = std::ffi::OsString::from(".");
        new.push(name);
        new.push(format!(".{}-{count}", process::id()));
        let new = path.with_file_name(new);
        match options.open(&new) {
            // An app that was ended has left it, and had the same number.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return Ok((opened?, new)),
        }
    }
}

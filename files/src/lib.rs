//! Replaces a file whole: whoever reads it finds the old one or the new one, whatever ends the app or the computer.
//!
//! `std::fs::write` empties a file before it fills it. When the app is ended in between, half of the person's settings
//! are left, or nothing. [`replace`] writes a new file beside the old one, and gives it the name once it is whole.
//!
//! | | Waits for the disk | After a power cut |
//! | --- | --- | --- |
//! | [`replace`] | Yes: some milliseconds, more on a disk that has much to do | The old file or the new one, and the new one once this has returned |
//! | [`replace_quickly`], for the thread that draws | No, a thread behind does | The new one once that thread is done. Before, the file can be the old one, empty or broken |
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
//! # What an app leaves that is ended while it writes
//!
//! The new file, hidden beside the old one, as `.settings.json.4711-0`. It can hold what the person takes back later,
//! such as a token. So whoever writes the same file next deletes it first. What another one is writing just then stays.
//!
//! For this the folder is looked through each time, which takes a tenth of a millisecond for every hundred files in it.
//! A cache of many thousands is better kept in several folders.
//!
//! # Of several at once
//!
//! Each writes a file of its own, and the last to finish counts. An app that reads a file, changes it and writes it
//! back needs a lock besides, or two such changes lose one.
//!
//! # When another program has the file open
//!
//! On Unix that is no matter. On Windows a program can open a file so that nobody replaces it meanwhile, as some virus
//! scanners do for a moment, with the new one too. Then this tries again for a second before it fails.
//!
//! # What it is
//!
//! A Rust implementation written here, on the standard library, and on Apple's systems on `nix` for one call of theirs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write as _};
use std::path::{self, Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Puts `contents` in the place of the file at `path`.
///
/// They get to the disk before they have the name of the old file, so after a power cut too it is the old one or the
/// new one. On return the name is on the disk as well, and it is the new one. That takes its time: for the thread that
/// draws there is [`replace_quickly`].
///
/// # Errors
///
/// When the new file cannot be written or cannot take the place. The old one is as it was, and nothing is left beside
/// it. Also when the disk fails after that: the new one is in the place then, and may be gone after a power cut.
pub fn replace(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let path = end_of_links(path.as_ref());
    let new = put(&path, contents.as_ref(), before_all_else)?;
    wait_for_the_disk(&new, &path)
}

/// The same without waiting for the disk: the file is replaced on return, and a thread behind sees to it that it gets
/// there. For the settings that an app saves from the thread that draws.
///
/// That thread ends with the app. What is saved while the app quits then gets to the disk when the system finds it
/// time, which can be half a minute later. There [`replace`] is the right one.
///
/// # Errors
///
/// As [`replace`].
pub fn replace_quickly(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    // The app may go to another folder before the thread is at it.
    let path = end_of_links(&path::absolute(path)?);
    put(&path, contents.as_ref(), |_| Ok(()))?;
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
    let path = end_of_links(path.as_ref());
    put(&path, contents.as_ref(), |_| Ok(())).map(drop)
}

/// Writes a new file and gives it the name, with `between` between the two.
fn put(
    path: &Path,
    contents: &[u8],
    between: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<File> {
    fs::create_dir_all(folder(path))?;
    delete_what_was_left(path);
    let (mut new, beside) = beside(path)?;
    let done = new
        .write_all(contents)
        .and_then(|()| between(&new))
        .and_then(|()| take_the_name(&beside, path));
    if let Err(error) = done {
        drop(new);
        // The error that counts is the one before.
        let _ = fs::remove_file(&beside);
        return Err(error);
    }
    Ok(new)
}

/// Sees to it that what is in the file gets to the disk before anything that is done after this.
fn before_all_else(file: &File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        use nix::errno::Errno;
        use nix::fcntl::{FcntlArg, fcntl};
        // The disk only has to keep the order. Once the file has its name, it is waited for in any case, and to wait
        // twice took 9 ms where this takes 6.
        match fcntl(file, FcntlArg::F_BARRIERFSYNC) {
            // Not every file system can.
            Err(Errno::ENOTSUP | Errno::ENOTTY | Errno::EINVAL | Errno::EINTR) => {}
            done => return done.map(drop).map_err(io::Error::from),
        }
    }
    file.sync_all()
}

/// Waits until a file is on the disk, and has there the name that it has here.
fn wait_for_the_disk(file: &File, path: &Path) -> io::Result<()> {
    file.sync_all()?;
    // That takes the name along on Apple's systems, and on Windows. Elsewhere the name belongs to the folder.
    if cfg!(all(unix, not(target_vendor = "apple"))) {
        match File::open(folder(path))?.sync_all() {
            // There are file systems that have no such call for a folder.
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
            done => done?,
        }
    }
    Ok(())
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
                        .open(&path)
                        .and_then(|file| wait_for_the_disk(&file, &path));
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

/// The folder of a file. The one that the app works in has no name in a path such as `settings.json`.
fn folder(path: &Path) -> &Path {
    let folder = path.parent().filter(|folder| *folder != Path::new(""));
    folder.unwrap_or(Path::new("."))
}

fn take_the_name(new: &Path, old: &Path) -> io::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(1);
    let start = Instant::now();
    loop {
        match fs::rename(new, old) {
            Err(error) if is_held(&error) && start.elapsed() < PATIENCE => {
                thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

/// Whether another program has one of the two files open, so that nobody renames it meanwhile. When it has the old one,
/// Windows says that access is denied, and when it has the new one, that this is a sharing violation. For that the
/// standard library has no name.
fn is_held(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied
            || error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// A new, hidden file in the folder of `path`, for its owner alone. As long as it is open, nobody takes it for one that
/// was left.
fn beside(path: &Path) -> io::Result<(File, PathBuf)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let start = start_of_hidden(path).ok_or(io::ErrorKind::InvalidFilename)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    loop {
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let mut new = start.clone();
        new.push(format!("{}-{count}", process::id()));
        let new = path.with_file_name(new);
        let file = match options.open(&new) {
            // An app that was ended has left it, had the same number, and it could not be deleted.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            opened => opened?,
        };
        // On Windows it is enough that it is open, and nobody could read what is locked there.
        if cfg!(windows) {
            return Ok((file, new));
        }
        match file.try_lock() {
            // Somebody was faster, takes it for one that was left, and deletes it.
            Err(TryLockError::WouldBlock) => {}
            // Where a file system knows no locks nobody deletes any.
            _ if new.exists() => return Ok((file, new)),
            _ => {}
        }
    }
}

/// What the hidden files beside this one begin with. Two numbers follow: that of the app and a count.
fn start_of_hidden(path: &Path) -> Option<OsString> {
    let mut start = OsString::from(".");
    start.push(path.file_name()?);
    start.push(".");
    Some(start)
}

/// Deletes the hidden files beside this one that nobody writes any more. One that cannot be deleted is no reason not to
/// write.
fn delete_what_was_left(path: &Path) {
    let (Some(start), Ok(there)) = (start_of_hidden(path), fs::read_dir(folder(path))) else {
        return;
    };
    for entry in there.flatten() {
        let name = entry.file_name();
        let rest = name.as_encoded_bytes();
        let rest = rest.strip_prefix(start.as_encoded_bytes());
        if rest.is_some_and(is_two_numbers) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            delete_if_left(&entry.path());
        }
    }
}

fn is_two_numbers(text: &[u8]) -> bool {
    let mut parts = text.split(|&byte| byte == b'-');
    let mut number = || {
        let part = parts.next().unwrap_or_default();
        !part.is_empty() && part.iter().all(u8::is_ascii_digit)
    };
    number() && number() && parts.next().is_none()
}

fn delete_if_left(file: &Path) {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // It is opened if nobody else has it open to write, and may be deleted meanwhile.
        const FILE_SHARE_DELETE: u32 = 4;
        options.share_mode(FILE_SHARE_DELETE);
    }
    // Whoever writes it has it locked, until the app ends. The number in its name would not tell: another program can
    // have that by now. It is deleted under the lock, so who has made it just now and locks it next sees that.
    if let Ok(left) = options.open(file)
        && (cfg!(windows) || left.try_lock().is_ok())
    {
        let _ = fs::remove_file(file);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::os::windows::fs::OpenOptionsExt as _;

    use super::*;

    /// As a virus scanner can do with every new file.
    #[test]
    fn a_program_that_has_the_new_file_open_is_waited_for() -> io::Result<()> {
        const READ_AND_WRITE: u32 = 1 | 2;
        let folder = tempfile::tempdir()?;
        let (new, old) = (folder.path().join("new"), folder.path().join("old"));
        fs::write(&new, "another")?;
        fs::write(&old, "one")?;
        let held = OpenOptions::new()
            .read(true)
            .share_mode(READ_AND_WRITE)
            .open(&new)?;
        thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            take_the_name(&new, &old)
        })?;
        assert_eq!(fs::read_to_string(&old)?, "another");
        Ok(())
    }
}

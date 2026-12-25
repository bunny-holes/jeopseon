//! Putting an app together beside the place it goes to.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{on_a_mac, run, show_and_run, well};
use crate::tasks::say;
use crate::{Error, command, failed, failed_at};

const CODESIGN: &str = "/usr/bin/codesign";

/// What the app that was in the place is called while the new one takes it.
const BEFORE: &str = "before";

/// An app that is being put together, in a hidden folder beside the place it goes to.
///
/// The folder goes away with it. What a task left there that was ended in the middle goes when the next one begins.
/// Another task that makes the same app waits until this one is done with it.
#[derive(Debug)]
pub struct App {
    place: PathBuf,
    folder: PathBuf,
    path: PathBuf,
    /// The folder, locked. The lock goes with the task, however that ends.
    _ours: File,
}

impl App {
    /// Begins the app that goes to `place`, as `target/debug/App.app`. There is nothing in it yet.
    ///
    /// # Errors
    ///
    /// When `place` has no name that ends in `.app`, or there can be no folder beside it.
    pub fn beside(place: impl Into<PathBuf>) -> Result<Self, Error> {
        on_a_mac()?;
        let place = place.into();
        // What is in the place goes as a whole: `Applications`, named by mistake, must not.
        let app = place.extension().is_some_and(|kind| kind == "app");
        let Some(name) = place.file_name().filter(|_| app) else {
            let no_app = io::ErrorKind::InvalidFilename.into();
            return Err(failed_at("put an app at", &place)(no_app));
        };
        let mut folder = OsString::from(".");
        folder.push(name);
        folder.push(".new");
        let folder = place.with_file_name(folder);
        let ours = take(&folder, &place).map_err(failed_at("put an app together in", &folder))?;
        Ok(Self {
            path: folder.join(name),
            place,
            folder,
            _ours: ours,
        })
    }

    /// Where the app is until it is in its place, for what is not copied or written here.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Copies the file `from` into the app, to `at`, as `Contents/MacOS/app`: what is in it, and whether it may be run.
    /// The tags that somebody gave it in Finder stay behind, because macOS signs no app that has some in it.
    ///
    /// # Errors
    ///
    /// When it cannot be read or written.
    pub fn copy(&self, from: impl AsRef<Path>, at: impl AsRef<Path>) -> Result<(), Error> {
        let to = self.room_for(at.as_ref())?;
        copy(from.as_ref(), &to).map_err(failed_at("copy", from.as_ref()))
    }

    /// Writes a file of the app, at `at`, as `Contents/Info.plist`.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    pub fn write(&self, at: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<(), Error> {
        let to = self.room_for(at.as_ref())?;
        fs::write(&to, contents).map_err(failed_at("write", &to))
    }

    /// Makes the app's icon at `at`, as `Contents/Resources/App.icns`, from one `drawing`: an SVG, or a picture of
    /// 1024 by 1024.
    ///
    /// # Errors
    ///
    /// When `drawing` is no picture that macOS can read.
    pub fn icon(&self, drawing: impl AsRef<Path>, at: impl AsRef<Path>) -> Result<(), Error> {
        let drawing = drawing.as_ref();
        // Without the file sips warns, and says that all went well.
        fs::metadata(drawing).map_err(failed_at("read", drawing))?;
        let to = self.room_for(at.as_ref())?;
        let set = self.folder.join("icon.iconset");
        fs::create_dir(&set).map_err(failed_at("make", &set))?;
        // All sizes at once: each takes a tenth of a second.
        let mut drawn = Vec::new();
        for side in [16, 32, 128, 256, 512] {
            for (times, more) in [(1, ""), (2, "@2x")] {
                let pixels = (side * times).to_string();
                let mut sips = command("/usr/bin/sips");
                sips.args(["-s", "format", "png", "-z", &pixels, &pixels])
                    .arg(drawing)
                    .arg("--out")
                    .arg(set.join(format!("icon_{side}x{side}{more}.png")))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped());
                let started = sips.spawn().map_err(failed("run /usr/bin/sips"))?;
                drawn.push((sips, started));
            }
        }
        // Each is waited for before one that failed is told.
        let drawn: Vec<_> = drawn
            .into_iter()
            .map(|(sips, started)| (sips, started.wait_with_output()))
            .collect();
        for (sips, ended) in drawn {
            well(&sips, ended)?;
        }
        let mut iconutil = command("/usr/bin/iconutil");
        run(iconutil.args(["-c", "icns"]).arg(&set).arg("-o").arg(&to))?;
        fs::remove_dir_all(&set).map_err(failed_at("remove", &set))
    }

    /// Signs the app with a certificate's [hash](super::Identity::hash), or with `-` without one: then macOS asks
    /// again after every build for all that a person had allowed it. Checks that the signature holds.
    ///
    /// `parts` are the other programs in the app, as `Contents/MacOS/helper`, with the identifier each is to have; an
    /// app within the app has its own, and takes `None`. They are signed first, in this order, because the app's
    /// signature covers theirs.
    ///
    /// # Errors
    ///
    /// When there is no such certificate, or what is there is no app.
    pub fn sign(&self, identity: &str, parts: &[(&str, Option<&str>)]) -> Result<(), Error> {
        let sign = |path: &Path, identifier: Option<&str>| {
            let mut codesign = command(CODESIGN);
            codesign.args(["--force", "--timestamp=none", "--sign", identity]);
            if let Some(identifier) = identifier {
                codesign.args(["--identifier", identifier]);
            }
            show_and_run(codesign.arg(path))
        };
        for (part, identifier) in parts {
            sign(&self.path.join(part), *identifier)?;
        }
        sign(&self.path, None)?;
        show_and_run(&mut verify(&self.path))
    }

    /// Whether the app that is in the place has the same programs and files as this one, signed for the same team, and
    /// has them whole. Then nothing has to be quit or replaced. It is known only once this one is signed.
    pub fn is_in_place(&self) -> bool {
        let this = seal(&self.path);
        // The seal says what was signed, and stays when a file is changed or lost since.
        let whole = || {
            verify(&self.place)
                .output()
                .is_ok_and(|told| told.status.success())
        };
        this.is_some() && this == seal(&self.place) && whole()
    }

    /// Puts the app in its place. What was there goes, or comes back when this one cannot take its place. A program
    /// that runs from it goes on.
    ///
    /// # Errors
    ///
    /// When the place cannot be written, or nothing was put together.
    pub fn put_in_place(self) -> Result<(), Error> {
        if self.place.symlink_metadata().is_ok() {
            let before = self.folder.join(BEFORE);
            fs::rename(&self.place, before).map_err(failed_at("replace", &self.place))?;
        }
        fs::rename(&self.path, &self.place).map_err(failed_at("put in place", &self.place))
    }

    /// The path of a file in the app, whose folder is there.
    fn room_for(&self, at: &Path) -> Result<PathBuf, Error> {
        let path = self.path.join(at);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(failed_at("make", folder))?;
        }
        Ok(path)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // While the lock is held: whoever waits for it looks whether the folder is still there.
        let gone =
            put_back(&self.folder, &self.place).and_then(|()| fs::remove_dir_all(&self.folder));
        if let Err(error) = gone {
            let folder = self.folder.display();
            say(&format!("{folder} could not be removed: {error}"));
        }
    }
}

/// Makes the folder for this task alone, or takes the one that a task has left when it was ended.
fn take(folder: &Path, place: &Path) -> io::Result<File> {
    let ours = lock(folder)?;
    put_back(folder, place)?;
    empty(folder)?;
    Ok(ours)
}

/// The app that was in the place goes back when none has taken it: the new one could not, or the task was ended just
/// then.
fn put_back(folder: &Path, place: &Path) -> io::Result<()> {
    let before = folder.join(BEFORE);
    if before.symlink_metadata().is_ok() && place.symlink_metadata().is_err() {
        fs::rename(before, place)?;
    }
    Ok(())
}

fn empty(folder: &Path) -> io::Result<()> {
    for left in fs::read_dir(folder)? {
        let left = left?;
        if left.file_type()?.is_dir() {
            fs::remove_dir_all(left.path())?;
        } else {
            fs::remove_file(left.path())?;
        }
    }
    Ok(())
}

/// The folder, there and locked. Another task that has it is waited for.
fn lock(folder: &Path) -> io::Result<File> {
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent)?;
    }
    loop {
        match fs::create_dir(folder) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        let ours = match File::open(folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            opened => opened?,
        };
        match ours.try_lock() {
            Ok(()) => {}
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) => {
                say("waiting for another task that makes the same app");
                ours.lock()?;
            }
        }
        // The other task took the folder away with it, and a third may have made one since, at another time.
        match folder.metadata() {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            Ok(now) if now.created()? == ours.metadata()?.created()? => return Ok(ours),
            _ => {}
        }
    }
}

/// Copies what is in a file, and whether it may be run. `fs::copy` takes its attributes along, and a tag of Finder's is
/// one. A program of 400 MB takes a fifth of a second, and two with the buffer that `io::copy` has of its own.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let mut from = File::open(from)?;
    let mut to = BufWriter::with_capacity(1 << 20, File::create(to)?);
    io::copy(&mut from, &mut to)?;
    to.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let may_run = from.metadata()?.permissions().mode() & 0o111 != 0;
        let mode = if may_run { 0o755 } else { 0o644 };
        to.get_ref()
            .set_permissions(fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Asks whether all that was signed is there, as it was then.
fn verify(app: &Path) -> Command {
    let mut codesign = command(CODESIGN);
    codesign.args(["--verify", "--deep", "--strict"]).arg(app);
    codesign
}

/// What a signature stands for: the hash of the hashes of all that is in the app, and of what it is known by. Not of
/// the time.
fn seal(app: &Path) -> Option<String> {
    let mut codesign = command(CODESIGN);
    let shown = codesign.args(["--display", "--verbose=3"]).arg(app);
    let shown = shown.output().ok()?.stderr;
    let shown = String::from_utf8_lossy(&shown);
    let hash = shown.lines().find_map(|line| line.strip_prefix("CDHash="));
    hash.map(str::to_owned)
}

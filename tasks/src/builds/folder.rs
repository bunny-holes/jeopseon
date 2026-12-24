//! The build directory on disk: what is in it, who uses it, and taking out what nobody does.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write as _;
use std::fs::{self, File, TryLockError};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{Duration, SystemTime};

use super::message::Used;
use super::{Skipped, Swept, Twice};
use crate::{Error, failed_at};

/// Where this crate keeps its own files, in the build directory: `cargo clean` takes them with the units they are about.
const NOTES: &str = "sweep";
/// Cargo holds it as long as it compiles, whether it checks or builds. A folder that has it is one of cargo's.
const LOCK: &str = ".cargo-build-lock";
/// Held, shared, by every command here from its start until it has written down what it uses.
const STARTING: &str = "running";

/// How long a unit that no command here has used stays once the same crate was built again. Nothing tells whether it
/// still is in use, and one command can need two.
const STRANGER: Duration = Duration::from_hours(24);
/// How long a command holds its units while others run. Days on which nobody works here do not count.
const REMEMBERED: Duration = Duration::from_hours(3 * 24);
/// What was built so lately stays whatever the limit says: a cargo that ran without this crate may be testing it.
const FRESH: Duration = Duration::from_hours(1);

/// A command whose build succeeded.
pub(crate) struct Command<'a> {
    /// Another checkout may build in the same directory.
    pub(crate) workspace: &'a Path,
    pub(crate) words: &'a str,
    /// It built only a part of what these words build.
    pub(crate) part: bool,
    pub(crate) used: &'a BTreeSet<Used>,
    /// The names of the workspace's crates.
    pub(crate) members: Vec<&'a str>,
}

impl Command<'_> {
    /// A file name for what it used: any will do that stays the same.
    fn note(&self, build: &Path) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        (self.workspace, self.words).hash(&mut hasher);
        build
            .join(NOTES)
            .join(format!("{:016x}.units", hasher.finish()))
    }
}

/// Keeps every sweep out for as long as the file is held. There is none before the first build: cargo has to make the
/// folder itself, to keep it out of backups.
pub(crate) fn hold(build: &Path) -> Option<File> {
    build.is_dir().then_some(())?;
    fs::create_dir_all(build.join(NOTES)).ok()?;
    let starting = open_lock(&build.join(NOTES).join(STARTING)).ok()?;
    starting.lock_shared().ok()?;
    Some(starting)
}

/// Not cut to nothing: on Windows that fails while another program holds it.
fn open_lock(path: &Path) -> io::Result<File> {
    let mut how = File::options();
    how.write(true).create(true).truncate(false).open(path)
}

/// Writes down what `command` uses, as soon as it is known. From then on no sweep takes it.
pub(crate) fn write_down(build: &Path, command: &Command<'_>) -> Result<(), Error> {
    let notes = build.join(NOTES);
    fs::create_dir_all(&notes).map_err(failed_at("make", &notes))?;
    let path = command.note(build);
    let last = Note::read(&path);
    let mut note = Note {
        command: command.words.to_owned(),
        since: SystemTime::now(),
        active: notes_in(&notes)
            .map(|(ran, _)| ran)
            .max()
            .unwrap_or(SystemTime::UNIX_EPOCH),
        units: command.used.iter().map(Built::of).collect(),
        given_up: last.given_up,
    };
    let new: Vec<(PathBuf, Built)> = note
        .units
        .iter()
        .filter(|(unit, _)| !last.units.contains_key(*unit))
        .map(|(unit, built)| (unit.clone(), built.clone()))
        .collect();
    let same = last.units.len() == note.units.len() && new.is_empty();
    for (unit, built) in last.units {
        if note.units.contains_key(&unit) {
            continue;
        }
        // Of what a part did not build it knows nothing, but where it built the like anew, that took its place.
        let replaced =
            |(other, like): &(PathBuf, Built)| other.parent() == unit.parent() && *like == built;
        if !command.part || new.iter().any(replaced) {
            note.given_up.insert(unit);
        } else {
            note.units.insert(unit, built);
        }
    }
    let units = &note.units;
    note.given_up
        .retain(|unit| !units.contains_key(unit) && build.join(unit).exists());
    if same || (command.part && new.is_empty()) {
        note.since = last.since;
    }
    note.write(&path)
}

/// Removes what no command uses any more.
pub(crate) fn sweep(build: &Path, command: &Command<'_>, limit: u64) -> Result<Swept, Error> {
    let profiles = profiles(build);
    let Some(locks) = lock(build, &profiles)? else {
        return Ok(Swept::skipped(Skipped::Busy));
    };
    let now = SystemTime::now();
    let own_path = command.note(build);
    let own = Note::read(&own_path);
    let mut others: Vec<(SystemTime, PathBuf, Note)> = notes_in(&build.join(NOTES))
        .filter(|(_, path)| *path != own_path)
        .map(|(ran, path)| (ran, path.clone(), Note::read(&path)))
        .collect();
    others.sort_by_key(|&(ran, ..)| std::cmp::Reverse(ran));
    let on_disk = Contents::read(build, &profiles);
    // One that has not run since this one began to use other units may well use the same when it does.
    let twice = others
        .iter()
        .filter(|(ran, ..)| *ran >= own.since)
        .filter_map(|(.., other)| twice(&on_disk, command, other))
        .collect();

    // What was somebody's and is nobody's now.
    let mut given_up = own.given_up.clone();
    let mut forgotten = Vec::new();
    let mut forget = |(_, path, note): (SystemTime, PathBuf, Note),
                      given_up: &mut BTreeSet<PathBuf>| {
        given_up.extend(note.units.into_keys());
        forgotten.push(path);
    };
    for other in others.extract_if(.., |(ran, ..)| *ran + REMEMBERED < own.active) {
        forget(other, &mut given_up);
    }
    for (.., other) in &others {
        given_up.extend(other.given_up.iter().cloned());
    }
    let mut strangers = on_disk.not_built_again();
    let (garbage, kept) = loop {
        let holds = |unit: &PathBuf, _: &Unit| {
            own.units.contains_key(unit)
                || others
                    .iter()
                    .any(|(.., note)| note.units.contains_key(unit))
                || (strangers.contains(unit) && !given_up.contains(unit))
        };
        let (garbage, kept) = on_disk.split(holds);
        if kept <= limit {
            break (garbage, kept);
        }
        // Over the limit, what counts least lets go first.
        let lately = |unit: &PathBuf| {
            on_disk
                .units
                .get(unit)
                .is_some_and(|unit| unit.built + FRESH > now)
        };
        let before = strangers.len();
        strangers.retain(lately);
        if strangers.len() < before {
            continue;
        }
        let Some(mut oldest) = others.pop() else {
            break (garbage, kept);
        };
        strangers.extend(
            oldest
                .2
                .units
                .extract_if(.., |unit, _| lately(unit))
                .map(|(unit, _)| unit),
        );
        forget(oldest, &mut given_up);
    };

    let mut swept = Swept {
        kept,
        twice,
        ..Swept::default()
    };
    let bin = Bin::new(build);
    for thing in garbage {
        // A program that still runs keeps its folder in place on Windows. The next sweep takes it.
        if !bin.take(&build.join(&thing.path))? {
            swept.kept += thing.bytes;
            continue;
        }
        swept.removed += thing.bytes;
        swept.units += usize::from(thing.unit);
        if let Some(package) = thing.path.parent().filter(|_| thing.unit) {
            // It stays when another unit of the package is in it.
            let _ = fs::remove_dir(build.join(package));
        }
    }
    for note in forgotten {
        // Left behind, it is read and passed over again the next time.
        let _ = fs::remove_file(note);
    }
    // Cargo may go on: what is out of its sight takes time to delete.
    drop(locks);
    swept.stuck = bin.empty();
    Ok(swept)
}

/// Removes everything cargo built: units, incremental folders, examples and finished programs. What else is in the
/// target folder is an app's own.
pub(crate) fn clean(build: &Path, target: &Path) -> Result<Swept, Error> {
    let mut profiles = profiles(build);
    // The task that runs is no part of what it builds.
    let running = env::current_exe().unwrap_or_default();
    profiles.retain(|profile| !running.starts_with(target.join(profile)));
    let Some(locks) = lock(build, &profiles)? else {
        return Err(Error::Busy);
    };
    let bin = Bin::new(build);
    let mut swept = Swept::default();
    let folders = profiles
        .iter()
        .flat_map(|profile| [build.join(profile), target.join(profile)]);
    for folder in folders.collect::<BTreeSet<_>>() {
        for path in entries(&folder) {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(".");
            let finished = path.symlink_metadata().is_ok_and(|found| found.is_file())
                && !name.starts_with('.');
            if !finished && !["build", "incremental", "examples"].contains(&name) {
                continue;
            }
            let bytes = size(&path);
            if bin.take(&path)? {
                swept.removed += bytes;
            }
        }
    }
    for (_, note) in notes_in(&build.join(NOTES)) {
        let _ = fs::remove_file(note);
    }
    drop(locks);
    swept.stuck = bin.empty();
    Ok(swept)
}

/// Where things go before they are deleted: a rename takes no time, so cargo's lock is held only for a moment.
struct Bin {
    notes: PathBuf,
    folder: PathBuf,
}

impl Bin {
    fn new(build: &Path) -> Self {
        let notes = build.join(NOTES);
        let folder = notes.join(format!("gone-{}", process::id()));
        Self { notes, folder }
    }

    /// Whether `path` could be moved here.
    fn take(&self, path: &Path) -> Result<bool, Error> {
        fs::create_dir_all(&self.folder).map_err(failed_at("make", &self.folder))?;
        let place = self.folder.join(entries(&self.folder).count().to_string());
        Ok(fs::rename(path, place).is_ok())
    }

    /// Deletes what is in it, and what an ended task left in another. Gives what the system does not let go.
    fn empty(self) -> Vec<PathBuf> {
        let left = entries(&self.notes).filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("gone-"))
        });
        left.filter(|folder| !delete(folder)).collect()
    }
}

/// Whether nothing is left of `folder`. A build script can leave a folder nobody may write to.
fn delete(folder: &Path) -> bool {
    let gone = |tried: io::Result<()>| tried.is_ok() || !folder.exists();
    if gone(fs::remove_dir_all(folder)) {
        return true;
    }
    open_up(folder);
    gone(fs::remove_dir_all(folder))
}

fn open_up(path: &Path) {
    let Ok(found) = path.symlink_metadata() else {
        return;
    };
    if found.is_symlink() {
        return;
    }
    #[cfg(unix)]
    let open = {
        use std::os::unix::fs::PermissionsExt as _;
        fs::Permissions::from_mode(0o700)
    };
    #[cfg(not(unix))]
    let open = {
        let mut open = found.permissions();
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "it opens a file to everybody on Unix only, and this is not Unix"
        )]
        open.set_readonly(false);
        open
    };
    let _ = fs::set_permissions(path, open);
    if found.is_dir() {
        entries(path).for_each(|inner| open_up(&inner));
    }
}

/// The folders cargo builds a profile in, from the build directory on: `debug`, `wasm32-wasip2/release`.
fn profiles(build: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();
    for folder in names(build) {
        if build.join(&folder).join(LOCK).is_file() {
            profiles.push(folder);
        } else if !build.join(&folder).join(".rustc_info.json").exists() {
            // With that file it is a target folder of its own, an editor's for example.
            profiles.extend(
                names(&build.join(&folder))
                    .map(|inner| folder.join(inner))
                    .filter(|inner| build.join(inner).join(LOCK).is_file()),
            );
        }
    }
    profiles
}

/// Cargo's locks on all of them, and the one of the commands here; none when somebody holds one.
fn lock(build: &Path, profiles: &[PathBuf]) -> Result<Option<Vec<File>>, Error> {
    let notes = build.join(NOTES);
    fs::create_dir_all(&notes).map_err(failed_at("make", &notes))?;
    let mut locks = Vec::new();
    let cargos = profiles
        .iter()
        .map(|profile| build.join(profile).join(LOCK));
    for path in std::iter::once(notes.join(STARTING)).chain(cargos) {
        let file = open_lock(&path).map_err(failed_at("open", &path))?;
        match file.try_lock() {
            Ok(()) => locks.push(file),
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(failed_at("lock", &path)(error)),
        }
    }
    Ok(Some(locks))
}

/// The units and incremental folders on disk.
struct Contents {
    units: BTreeMap<PathBuf, Unit>,
    incremental: Vec<Incremental>,
}

struct Unit {
    bytes: u64,
    /// What was compiled, as cargo names the fingerprint, and whether it was only checked.
    what: (String, bool),
    /// When a file or folder was last put in it.
    built: SystemTime,
    /// The profile it is in and the name of the crate, as rustc knows it.
    compiled: Option<(PathBuf, String)>,
    /// From when rustc was started to when cargo was done with it.
    from: SystemTime,
    to: SystemTime,
}

struct Incremental {
    path: PathBuf,
    bytes: u64,
    profile: PathBuf,
    crate_name: String,
    written: SystemTime,
}

/// What a sweep takes out.
struct Garbage {
    path: PathBuf,
    bytes: u64,
    unit: bool,
}

impl Contents {
    fn read(build: &Path, profiles: &[PathBuf]) -> Self {
        let mut units = BTreeMap::new();
        let mut incremental = Vec::new();
        for profile in profiles {
            let packages = profile.join("build");
            for package in names(&build.join(&packages)) {
                let package = packages.join(package);
                for unit in names(&build.join(&package)) {
                    let path = package.join(unit);
                    if is_unit(&path) && build.join(&path).join("fingerprint").is_dir() {
                        let unit = Unit::read(&build.join(&path), profile);
                        units.insert(path, unit);
                    }
                }
            }
            let folder = profile.join("incremental");
            for name in names(&build.join(&folder)) {
                let path = folder.join(&name);
                let Some((crate_name, _)) = name.to_str().and_then(|name| name.rsplit_once('-'))
                else {
                    continue;
                };
                incremental.push(Incremental {
                    bytes: size(&build.join(&path)),
                    written: modified(&build.join(&path)),
                    profile: profile.clone(),
                    crate_name: crate_name.to_owned(),
                    path,
                });
            }
        }
        Self { units, incremental }
    }

    /// The units of crates that were not built anew since, or only within the last while.
    fn not_built_again(&self) -> BTreeSet<PathBuf> {
        let mut newest: BTreeMap<_, SystemTime> = BTreeMap::new();
        for (path, unit) in &self.units {
            let built = newest
                .entry((path.parent(), &unit.what))
                .or_insert(unit.built);
            *built = unit.built.max(*built);
        }
        let stays = |(path, unit): &(&PathBuf, &Unit)| {
            newest
                .get(&(path.parent(), &unit.what))
                .is_none_or(|&built| built < unit.built + STRANGER)
        };
        let units = self.units.iter().filter(stays);
        units.map(|(path, _)| path.clone()).collect()
    }

    /// What goes when only the units that `holds` names stay, and the bytes of what stays.
    fn split(&self, holds: impl Fn(&PathBuf, &Unit) -> bool) -> (Vec<Garbage>, u64) {
        let mut garbage = Vec::new();
        let mut kept = 0;
        // An incremental folder does not say whose it is, but rustc writes it only while it compiles that crate.
        let mut compiled: BTreeMap<(&Path, &str), Vec<&Unit>> = BTreeMap::new();
        for (path, unit) in &self.units {
            if holds(path, unit) {
                kept += unit.bytes;
                if let Some((profile, name)) = &unit.compiled {
                    compiled.entry((profile, name)).or_default().push(unit);
                }
            } else {
                garbage.push(Garbage {
                    path: path.clone(),
                    bytes: unit.bytes,
                    unit: true,
                });
            }
        }
        for folder in &self.incremental {
            let wanted = compiled
                .get(&(folder.profile.as_path(), folder.crate_name.as_str()))
                .is_some_and(|units| units.iter().any(|unit| unit.wrote(folder.written)));
            if wanted {
                kept += folder.bytes;
            } else {
                garbage.push(Garbage {
                    path: folder.path.clone(),
                    bytes: folder.bytes,
                    unit: false,
                });
            }
        }
        (garbage, kept)
    }
}

impl Unit {
    fn read(path: &Path, profile: &Path) -> Self {
        let hash = path.file_name().unwrap_or_default().to_string_lossy();
        let fingerprint = path.join("fingerprint");
        let made: Vec<PathBuf> = entries(&path.join("out")).collect();
        let is = |file: &Path, extension: &str| file.extension().is_some_and(|it| it == extension);
        // The dep-info file of what it compiled: `out/serde-b93e9fe064d33eff.d`, or `out/app.d` for a program.
        let crate_name = made.iter().filter(|file| is(file, "d")).find_map(|file| {
            let name = file.file_stem()?.to_str()?;
            let name = name.strip_suffix(&*hash).unwrap_or(name);
            Some(name.trim_end_matches('-').to_owned())
        });
        // `lib-serde`, beside `lib-serde.json`, `dep-lib-serde`, `output-lib-serde` and `invoked.timestamp`.
        let name = entries(&fingerprint)
            .filter_map(|file| Some(file.file_name()?.to_str()?.to_owned()))
            .find(|name| {
                !name.contains('.') && !name.starts_with("dep-") && !name.starts_with("output-")
            });
        let checked = made.iter().all(|file| is(file, "d") || is(file, "rmeta"));
        Self {
            bytes: size(path),
            what: (name.unwrap_or_default(), checked),
            built: entries(path)
                .map(|inner| modified(&inner))
                .fold(modified(path), SystemTime::max),
            compiled: crate_name.map(|name| (profile.to_owned(), name)),
            from: modified(&fingerprint.join("invoked.timestamp")),
            to: entries(&fingerprint)
                .map(|file| modified(&file))
                .max()
                .unwrap_or(SystemTime::UNIX_EPOCH),
        }
    }

    /// Whether rustc can have written to its incremental folder at `time`. After a failed compilation cargo leaves the
    /// end of the one before, so any later time will do.
    fn wrote(&self, time: SystemTime) -> bool {
        time >= self.from && (time <= self.to || self.to <= self.from)
    }
}

/// Whether the last folder of `path` is named as cargo names a unit: by a hash of 16 digits.
pub(super) fn is_unit(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    name.len() == 16 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// What a command used the last time: on the first line the command, since when it has used just that, and when anybody
/// had run here before it; then a unit on each, with what it was made into and what was asked for; and on lines that begin
/// with `-` those it used earlier and that are still to be removed.
struct Note {
    command: String,
    since: SystemTime,
    active: SystemTime,
    units: BTreeMap<PathBuf, Built>,
    given_up: BTreeSet<PathBuf>,
}

#[derive(Clone, PartialEq, Eq)]
struct Built {
    made: String,
    asked: Vec<String>,
}

impl Built {
    fn of(used: &Used) -> (PathBuf, Self) {
        let built = Self {
            made: used.made.clone(),
            asked: used.asked.clone(),
        };
        (used.unit.clone(), built)
    }
}

impl Note {
    /// Nothing when there is no such note, or it is not one.
    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut lines = text.lines();
        let mut first = lines.next().unwrap_or_default().split('\t');
        let command = first.next().unwrap_or_default().to_owned();
        let mut time = || {
            let since = first
                .next()
                .and_then(|time| time.parse().ok())
                .unwrap_or_default();
            SystemTime::UNIX_EPOCH + Duration::from_millis(since)
        };
        let (since, active) = (time(), time());
        let (given_up, units): (Vec<&str>, Vec<&str>) =
            lines.partition(|line| line.starts_with('-'));
        let units = units.into_iter().filter_map(|line| {
            let mut parts = line.split('\t');
            let (unit, made, asked) = (parts.next()?, parts.next()?, parts.next()?);
            let asked = asked.split(' ').filter(|word| !word.is_empty());
            let built = Built {
                made: made.to_owned(),
                asked: asked.map(str::to_owned).collect(),
            };
            Some((unit.into(), built))
        });
        Self {
            command,
            since,
            active,
            units: units.collect(),
            given_up: given_up.into_iter().map(|line| line[1..].into()).collect(),
        }
    }

    /// In whole or not at all, whatever ends this program.
    fn write(&self, path: &Path) -> Result<(), Error> {
        let time = |time: SystemTime| {
            time.duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        };
        let mut text = format!(
            "{}\t{}\t{}\n",
            self.command,
            time(self.since),
            time(self.active)
        );
        for (unit, built) in &self.units {
            // Cargo names every folder of a unit itself, in ASCII.
            let unit = unit.display();
            let _ = writeln!(text, "{unit}\t{}\t{}", built.made, built.asked.join(" "));
        }
        for unit in &self.given_up {
            let _ = writeln!(text, "-{}", unit.display());
        }
        let new = path.with_extension(format!("new-{}", process::id()));
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, path))
            .map_err(failed_at("write", path))
    }
}

/// The notes in `folder`, each with when its command last ran. A clock that was ahead then does not count.
fn notes_in(folder: &Path) -> impl Iterator<Item = (SystemTime, PathBuf)> {
    let now = SystemTime::now();
    entries(folder)
        .filter(|note| {
            note.extension()
                .is_some_and(|extension| extension == "units")
        })
        .map(move |note| (modified(&note).min(now), note))
}

/// The crates that `command` and the one of `other` both build, each its own.
fn twice(on_disk: &Contents, command: &Command<'_>, other: &Note) -> Option<Twice> {
    let used = command.used;
    let clippy = |words: &str| words.split(' ').next() == Some("clippy");
    let one_is_clippy = clippy(command.words) != clippy(&other.command);
    // By package, for one profile and target, and what was made of it. One command can have more than one of these too,
    // for the program and for a build script.
    let mut theirs: BTreeMap<(&Path, &str), Vec<(&Path, &Built)>> = BTreeMap::new();
    for (unit, built) in &other.units {
        let same = theirs.entry((unit.parent()?, &built.made)).or_default();
        same.push((unit, built));
    }
    let mine: BTreeSet<&Path> = used.iter().map(|used| used.unit.as_path()).collect();
    let mut crates = BTreeSet::new();
    let mut bytes = 0;
    let mut causes: BTreeMap<&str, (u64, BTreeSet<&str>)> = BTreeMap::new();
    for ours in used {
        let package = ours.unit.parent()?;
        let same = theirs
            .get(&(package, &ours.made))
            .map_or(&[][..], Vec::as_slice);
        // Each has to have one the other does not. A crate that only one of them builds for the program, and both for
        // their build scripts, is no second build.
        let only_theirs = || same.iter().filter(|(unit, _)| !mine.contains(unit));
        if same.iter().any(|&(unit, _)| unit == ours.unit) || only_theirs().next().is_none() {
            continue;
        }
        let name = package.file_name()?.to_str()?;
        // What differs from the one it is closest to is why.
        let asked: BTreeSet<&str> = ours.asked.iter().map(String::as_str).collect();
        let why = only_theirs()
            .map(|(_, built)| {
                let theirs = built.asked.iter().map(String::as_str).collect();
                asked.symmetric_difference(&theirs).copied().collect()
            })
            .min_by_key(BTreeSet::len)?;
        if why.is_empty() && one_is_clippy && command.members.contains(&name) {
            // Clippy compiles the build scripts and macros of the workspace with a driver of its own, whatever is asked for.
            continue;
        }
        let size = on_disk.units.get(&ours.unit).map_or(0, |unit| unit.bytes);
        crates.insert(name);
        bytes += size;
        if !why.is_empty() {
            let cause = causes.entry(name).or_default();
            cause.0 += size;
            cause.1.extend(why);
        }
    }
    if crates.is_empty() {
        return None;
    }
    let mut causes: Vec<_> = causes.into_iter().collect();
    causes.sort_by_key(|(_, (size, _))| std::cmp::Reverse(*size));
    Some(Twice {
        command: other.command.clone(),
        crates: crates.len(),
        bytes,
        causes: causes
            .into_iter()
            .map(|(name, (_, asked))| {
                let asked = asked.into_iter().map(str::to_owned).collect();
                (name.to_owned(), asked)
            })
            .collect(),
    })
}

/// What is in `folder`; nothing when it is not there.
fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

/// The names of the folders in `folder`, links left out.
fn names(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().into())
}

fn modified(path: &Path) -> SystemTime {
    path.symlink_metadata()
        .and_then(|found| found.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The bytes of the files under `path`.
fn size(path: &Path) -> u64 {
    let Ok(found) = path.symlink_metadata() else {
        return 0;
    };
    if found.is_dir() {
        entries(path).map(|inner| size(&inner)).sum()
    } else {
        found.len()
    }
}

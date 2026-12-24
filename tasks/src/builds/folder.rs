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
use super::{Swept, Twice};
use crate::{Error, failed_at};

/// Where this crate keeps its own files, in the build directory: `cargo clean` takes them with the units they are about.
const NOTES: &str = "sweep";
/// Cargo holds it as long as it compiles, whether it checks or builds. A folder that has it is one of cargo's.
const LOCK: &str = ".cargo-build-lock";
/// Held, shared, by every command here while it runs.
const RUNNING: &str = "running";

/// How long a unit that no command here has used stays once the same crate was built again. Nothing tells whether it
/// still is in use, and one command can need two.
const STRANGER: Duration = Duration::from_hours(24);
/// How long a command holds its units while others run. Days on which nobody works here do not count.
const REMEMBERED: Duration = Duration::from_hours(3 * 24);

/// A command that succeeded.
pub(crate) struct Command<'a> {
    pub(crate) words: &'a str,
    /// It built only a part of what these words build.
    pub(crate) part: bool,
    pub(crate) used: &'a BTreeSet<Used>,
}

/// Keeps every sweep out for as long as the file is held. There is none before the first build: cargo has to make the
/// folder itself, to keep it out of backups.
pub(crate) fn hold(build: &Path) -> Option<File> {
    build.is_dir().then_some(())?;
    fs::create_dir_all(build.join(NOTES)).ok()?;
    let running = File::create(build.join(NOTES).join(RUNNING)).ok()?;
    running.lock_shared().ok()?;
    Some(running)
}

/// Writes down what `command` used, and removes what no command uses.
pub(crate) fn sweep(build: &Path, command: &Command<'_>, limit: u64) -> Result<Swept, Error> {
    let mut profiles = profiles(build);
    // The task that runs was built by the `cargo run` that started it, and no other command uses that.
    let running = env::current_exe().unwrap_or_default();
    profiles.retain(|profile| !running.starts_with(build.join(profile)));
    let notes = build.join(NOTES);
    fs::create_dir_all(&notes).map_err(failed_at("make", &notes))?;
    let own = notes.join(note_name(command.words));
    let last = Note::read(&own);
    let known: BTreeSet<PathBuf> = last.units.keys().cloned().collect();
    let mut before = last.units;
    let mut own_note = Note::new(command.words, command.used);
    if command.part {
        // Of what it did not build it knows nothing.
        let seen: BTreeSet<_> = own_note
            .units
            .iter()
            .map(|(path, unit)| (path.parent(), &unit.made))
            .collect();
        let rest = before.extract_if(.., |path, unit| {
            !seen.contains(&(path.parent(), &unit.made))
        });
        let rest: Vec<_> = rest.collect();
        own_note.units.extend(rest);
    }
    if own_note.units.keys().eq(&known) {
        own_note.since = last.since;
    }
    let Some(locks) = lock(build, &profiles)? else {
        // What it used before is still there. The sweep after its next run takes it.
        own_note.units.extend(before);
        own_note.write(&own)?;
        return Ok(Swept {
            busy: true,
            ..Swept::default()
        });
    };
    let mut commands = remembered(&notes, &own);
    own_note.write(&own)?;

    let on_disk = Contents::read(build, &profiles);
    // One that has not run since this one began to use other units may well use the same when it does.
    let twice = commands
        .iter()
        .filter(|(ran, _)| *ran >= own_note.since)
        .filter_map(|(_, other)| twice(&on_disk, command.used, other))
        .collect();
    let mut strangers = on_disk.not_built_again();
    strangers.retain(|unit| !before.contains_key(unit));

    // Over the limit, what counts least lets go first.
    let (garbage, kept) = loop {
        let holds = |unit: &PathBuf| {
            own_note.units.contains_key(unit)
                || strangers.contains(unit)
                || commands
                    .iter()
                    .any(|(_, note)| note.units.contains_key(unit))
        };
        let (garbage, kept) = on_disk.split(holds);
        if kept <= limit {
            break (garbage, kept);
        }
        if !strangers.is_empty() {
            strangers.clear();
        } else if commands.pop().is_none() {
            break (garbage, kept);
        }
    };

    let mut swept = Swept {
        kept,
        twice,
        ..Swept::default()
    };
    let gone = notes.join(format!("gone-{}", process::id()));
    for (place, thing) in garbage.iter().enumerate() {
        fs::create_dir_all(&gone).map_err(failed_at("make", &gone))?;
        // A program that still runs keeps its folder in place on Windows. The next sweep takes it.
        if fs::rename(build.join(&thing.path), gone.join(place.to_string())).is_err() {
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
    // Cargo may go on: what is out of its sight takes time to delete.
    drop(locks);
    for left in entries(&notes).filter(|path| is_gone(path)) {
        match fs::remove_dir_all(&left) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(folder = %left.display(), %error, "swept builds are not deleted yet");
            }
            _ => {}
        }
    }
    Ok(swept)
}

fn is_gone(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("gone-"))
}

/// The folders cargo builds a profile in, from the build directory on: `debug`, `wasm32-wasip2/release`.
fn profiles(build: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();
    for folder in names(build) {
        if build.join(&folder).join(LOCK).is_file() {
            profiles.push(folder);
        } else {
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
    let mut locks = Vec::new();
    let running = build.join(NOTES).join(RUNNING);
    let cargos = profiles
        .iter()
        .map(|profile| build.join(profile).join(LOCK));
    for path in std::iter::once(running).chain(cargos) {
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(failed_at("open", &path))?;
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
                    let unit = Unit::read(&build.join(&path), profile);
                    units.insert(path, unit);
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
    fn split(&self, holds: impl Fn(&PathBuf) -> bool) -> (Vec<Garbage>, u64) {
        let mut garbage = Vec::new();
        let mut kept = 0;
        // An incremental folder does not say whose it is, but rustc writes it only while it compiles that crate.
        let mut compiled: BTreeMap<(&Path, &str), Vec<&Unit>> = BTreeMap::new();
        for (path, unit) in &self.units {
            if holds(path) {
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

/// A file name for what `command` used: any will do that stays the same.
fn note_name(command: &str) -> String {
    let mut hasher = DefaultHasher::new();
    command.hash(&mut hasher);
    format!("{:016x}.units", hasher.finish())
}

/// What a command used the last time: on the first line the command and since when it has used just that, then a unit on
/// each, with what it was made into and what was asked for.
struct Note {
    command: String,
    since: SystemTime,
    units: BTreeMap<PathBuf, Built>,
}

struct Built {
    made: String,
    asked: Vec<String>,
}

impl Note {
    fn new(command: &str, used: &BTreeSet<Used>) -> Self {
        let units = used.iter().map(|used| {
            let built = Built {
                made: used.made.clone(),
                asked: used.asked.clone(),
            };
            (used.unit.clone(), built)
        });
        Self {
            command: command.to_owned(),
            since: SystemTime::now(),
            units: units.collect(),
        }
    }

    /// Nothing when there is no such note, or it is not one.
    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default();
        let (command, since) = first.split_once('\t').unwrap_or((first, "0"));
        let since = Duration::from_millis(since.parse().unwrap_or_default());
        let units = lines.filter_map(|line| {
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
            command: command.to_owned(),
            since: SystemTime::UNIX_EPOCH + since,
            units: units.collect(),
        }
    }

    /// In whole or not at all, whatever ends this program.
    fn write(&self, path: &Path) -> Result<(), Error> {
        let since = self.since.duration_since(SystemTime::UNIX_EPOCH);
        let since = since.unwrap_or_default().as_millis();
        let mut text = format!("{}\t{since}\n", self.command);
        for (unit, built) in &self.units {
            // Cargo names every folder of a unit itself, in ASCII.
            let unit = unit.display();
            let _ = writeln!(text, "{unit}\t{}\t{}", built.made, built.asked.join(" "));
        }
        let new = path.with_extension(format!("new-{}", process::id()));
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, path))
            .map_err(failed_at("write", path))
    }
}

/// What the other commands used, the one that ran last first. Forgets those that others ran days after. To be read before
/// the note of the command that just ran is written.
fn remembered(notes: &Path, own: &Path) -> Vec<(SystemTime, Note)> {
    let mut found: Vec<(SystemTime, PathBuf)> = entries(notes)
        .filter(|note| {
            note.extension()
                .is_some_and(|extension| extension == "units")
        })
        .map(|note| (modified(&note), note))
        .collect();
    found.sort();
    let last = found.last().map_or(SystemTime::UNIX_EPOCH, |&(ran, _)| ran);
    let mut commands = Vec::new();
    for (ran, note) in found.into_iter().rev().filter(|(_, note)| note != own) {
        if ran + REMEMBERED > last {
            commands.push((ran, Note::read(&note)));
        } else {
            // Left behind, it is read and passed over again the next time.
            let _ = fs::remove_file(&note);
        }
    }
    commands
}

/// The crates that `used` and the command of `other` both build, each its own.
fn twice(on_disk: &Contents, used: &BTreeSet<Used>, other: &Note) -> Option<Twice> {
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
        let size = on_disk.units.get(&ours.unit).map_or(0, |unit| unit.bytes);
        crates.insert(name);
        bytes += size;
        // What differs from the one it is closest to is why.
        let asked: BTreeSet<&str> = ours.asked.iter().map(String::as_str).collect();
        let why = only_theirs()
            .map(|(_, built)| {
                let theirs = built.asked.iter().map(String::as_str).collect();
                asked.symmetric_difference(&theirs).copied().collect()
            })
            .min_by_key(BTreeSet::len)?;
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

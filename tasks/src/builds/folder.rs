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
/// Beside the note of a command, and held, shared, from then until it has ended: its tests run what it built.
const AT_WORK: &str = "running";

/// How long a unit that no command here has used stays once the same crate was built again. Nothing tells whether it
/// still is in use, and one command can need two.
const STRANGER: Duration = Duration::from_hours(24);
/// How long a command holds its units while others run. Days on which nobody works here do not count.
const REMEMBERED: Duration = Duration::from_hours(3 * 24);
/// What was used so lately stays whatever the limit says: whoever used it is not done with it, and would build it again.
const LATELY: Duration = Duration::from_hours(1);

/// A command that has built what it could.
pub(crate) struct Command<'a> {
    /// Another checkout may build in the same directory.
    pub(crate) workspace: &'a Path,
    pub(crate) words: &'a str,
    /// It built only a part of what these words build.
    pub(crate) part: bool,
    /// Everything it was to build is built.
    pub(crate) built: bool,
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
    let used = command.used.iter().map(Built::of).collect();
    let mut note = if command.built {
        Note::read(&path).after_all_was_built(used, command.part)
    } else {
        Note::read(&path).after_a_try(used)
    };
    command.words.clone_into(&mut note.command);
    note.active = notes_in(&notes)
        .map(|(ran, _)| ran)
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let named = |unit: &PathBuf| note.units.contains_key(unit) || note.tried.contains_key(unit);
    note.given_up
        .retain(|unit| !named(unit) && build.join(unit).exists());
    note.write(&path)
}

/// Keeps every sweep from what `command` has used, for as long as the file is held.
pub(crate) fn hold_used(build: &Path, command: &Command<'_>) -> Option<File> {
    let at_work = open_lock(&command.note(build).with_extension(AT_WORK)).ok()?;
    at_work.lock_shared().ok()?;
    Some(at_work)
}

/// Whether somebody still runs what the command of this note built.
fn is_at_work(note: &Path) -> bool {
    File::open(note.with_extension(AT_WORK)).is_ok_and(|held| held.try_lock().is_err())
}

/// Removes what no command uses any more, and over the limit what counts least.
pub(crate) fn sweep(build: &Path, command: &Command<'_>, limit: u64) -> Result<Swept, Error> {
    let profiles = profiles(build);
    let Some(locks) = lock(build, &profiles)? else {
        return Ok(Swept::skipped(Skipped::Busy));
    };
    let on_disk = Contents::read(build, &profiles);
    let mut users = Users::read(build, command);
    let twice = users.twice(command, &on_disk);
    let forgotten = users.forget_those_of_long_ago();
    let mut held = users.held(&on_disk);
    let (mut garbage, mut kept) = on_disk.split(&held);
    if kept > limit {
        for least in on_disk.least_first(&held) {
            held.retain(|unit, _| !least.contains(unit));
            (garbage, kept) = on_disk.split(&held);
            if kept <= limit {
                break;
            }
        }
    }

    let mut swept = Swept {
        kept,
        over: kept.saturating_sub(limit),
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
        let _ = fs::remove_file(note.with_extension(AT_WORK));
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
    if notes_in(&build.join(NOTES)).any(|(_, note)| is_at_work(&note)) {
        return Err(Error::Busy);
    }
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
        let _ = fs::remove_file(note.with_extension(AT_WORK));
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

/// The commands that have run here, the last one first.
struct Users {
    commands: Vec<User>,
    /// What one of them used and does not use any more.
    given_up: BTreeSet<PathBuf>,
}

struct User {
    note: Note,
    path: PathBuf,
    /// When it last built what it could.
    ran: SystemTime,
    /// It is the one that just ran.
    is_own: bool,
    /// Somebody runs what it built.
    at_work: bool,
}

/// What is known of a unit that is to stay.
#[derive(Debug, Clone, Copy)]
struct Held {
    standing: Standing,
    /// When it was last of use: to the last one that ran of the commands that know it, or to whoever built it.
    used: SystemTime,
    /// The command that just ran uses it, or another one still runs it.
    in_use: bool,
}

/// What a unit is to the commands here, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// None knows it, but it may be of use to a cargo that ran without this crate.
    Stranger,
    /// It was built in a try that did not build everything.
    Tried,
    Used,
}

impl Users {
    fn read(build: &Path, command: &Command<'_>) -> Self {
        let own = command.note(build);
        let mut commands: Vec<User> = notes_in(&build.join(NOTES))
            .map(|(ran, path)| User {
                note: Note::read(&path),
                ran,
                is_own: path == own,
                at_work: is_at_work(&path),
                path,
            })
            .collect();
        commands.sort_by_key(|user| std::cmp::Reverse(user.ran));
        let given_up = commands.iter().flat_map(|user| &user.note.given_up);
        let given_up = given_up.cloned().collect();
        Self { commands, given_up }
    }

    fn own(&self) -> Option<&Note> {
        let own = self.commands.iter().find(|user| user.is_own);
        own.map(|user| &user.note)
    }

    /// The other commands that build some of the same crates again. One that has not run since this one began to use
    /// other units may well use the same when it does.
    fn twice(&self, command: &Command<'_>, on_disk: &Contents) -> Vec<Twice> {
        let Some(own) = self.own() else {
            return Vec::new();
        };
        let mut others: Vec<&User> = self.commands.iter().collect();
        others.retain(|user| !user.is_own && user.note.built >= own.since);
        let twice = others.iter();
        twice
            .filter_map(|user| twice_in(on_disk, command, &user.note))
            .collect()
    }

    /// Forgets the commands that have not run while others did, for days. Gives the paths of their notes.
    fn forget_those_of_long_ago(&mut self) -> Vec<PathBuf> {
        let Some(active) = self.own().map(|own| own.active) else {
            return Vec::new();
        };
        let long_ago =
            |user: &mut User| !user.is_own && !user.at_work && user.ran + REMEMBERED < active;
        let forgotten: Vec<User> = self.commands.extract_if(.., long_ago).collect();
        let mut paths = Vec::new();
        for User { note, path, .. } in forgotten {
            self.given_up.extend(note.units.into_keys());
            self.given_up.extend(note.tried.into_keys());
            paths.push(path);
        }
        paths
    }

    /// The units that stay when there is room.
    fn held<'a>(&'a self, on_disk: &'a Contents) -> BTreeMap<&'a Path, Held> {
        let mut held: BTreeMap<&Path, Held> = BTreeMap::new();
        for user in &self.commands {
            let in_use = user.is_own || user.at_work;
            let mut know = |unit: &'a Path, standing| {
                let Some(there) = on_disk.units.get(unit) else {
                    return;
                };
                let used = user.ran.max(there.built);
                let known = held.entry(unit).or_insert(Held {
                    standing,
                    used,
                    in_use,
                });
                known.standing = known.standing.max(standing);
                known.used = known.used.max(used);
                known.in_use |= in_use;
            };
            for unit in user.note.units.keys() {
                know(unit, Standing::Used);
            }
            for unit in user.note.tried.keys() {
                know(unit, Standing::Tried);
            }
            if user.at_work {
                // Another run of the same command has given up what the one that is at work still runs.
                for unit in &user.note.given_up {
                    know(unit, Standing::Used);
                }
            }
        }
        for (unit, there) in on_disk.not_built_again() {
            if !self.given_up.contains(unit) {
                held.entry(unit).or_insert(Held {
                    standing: Standing::Stranger,
                    used: there.built,
                    in_use: false,
                });
            }
        }
        held
    }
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
    fn not_built_again(&self) -> impl Iterator<Item = (&Path, &Unit)> {
        let mut newest: BTreeMap<_, SystemTime> = BTreeMap::new();
        for (path, unit) in &self.units {
            let built = newest.entry(unit.alike(path)).or_insert(unit.built);
            *built = unit.built.max(*built);
        }
        let units = self.units.iter().map(|(path, unit)| (path.as_path(), unit));
        units.filter(move |(path, unit)| newest[&unit.alike(path)] < unit.built + STRANGER)
    }

    /// What goes over the limit, what counts least first. Nothing is in it that is in use.
    ///
    /// 1. Those a newer one of the same crate took the place of, however new they are: nobody has used them since that
    ///    was built. Two that are used side by side are none of these, such as two versions of a crate, or one crate with
    ///    other features for another command. A newer one counts only if it is as good: what a try built that failed does
    ///    not take the place of what a command uses, as the change may be taken back.
    /// 2. What no command knows, but what was built lately.
    /// 3. What no command has used for longest, but what one used lately. What many commands share goes with the last.
    fn least_first<'a>(&'a self, held: &BTreeMap<&'a Path, Held>) -> Vec<BTreeSet<&'a Path>> {
        let now = SystemTime::now();
        // When the newest of a crate was built: of all, of those a command knows, and of those one uses.
        let mut newest: BTreeMap<_, [SystemTime; 3]> = BTreeMap::new();
        let there = || {
            held.iter()
                .map(|(&path, held)| (path, &self.units[path], held))
        };
        for (path, unit, held) in there() {
            let newest = newest
                .entry(unit.alike(path))
                .or_insert([SystemTime::UNIX_EPOCH; 3]);
            for newest in &mut newest[..=held.standing as usize] {
                *newest = unit.built.max(*newest);
            }
        }
        let (mut replaced, mut strangers) = (BTreeSet::new(), BTreeSet::new());
        let mut by_use: BTreeMap<SystemTime, BTreeSet<&Path>> = BTreeMap::new();
        for (path, unit, held) in there().filter(|(.., held)| !held.in_use) {
            let is_stranger = held.standing == Standing::Stranger;
            let lately = held.used + LATELY > now;
            // Nobody here knows whether that cargo still runs it.
            let may_run = is_stranger && unit.is_program() && lately;
            let newest = newest[&unit.alike(path)][held.standing as usize];
            let goes = if newest > held.used && !may_run {
                &mut replaced
            } else if lately {
                continue;
            } else if is_stranger {
                &mut strangers
            } else {
                by_use.entry(held.used).or_default()
            };
            goes.insert(path);
        }
        let first = [replaced, strangers].into_iter();
        first.chain(by_use.into_values()).collect()
    }

    /// What goes when only the units in `held` stay, and the bytes of what stays.
    fn split(&self, held: &BTreeMap<&Path, Held>) -> (Vec<Garbage>, u64) {
        let mut garbage = Vec::new();
        let mut kept = 0;
        // An incremental folder does not say whose it is, but rustc writes it only while it compiles that crate.
        let mut compiled: BTreeMap<(&Path, &str), Vec<&Unit>> = BTreeMap::new();
        for (path, unit) in &self.units {
            if held.contains_key(path.as_path()) {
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
            // A clock that was ahead then does not count.
            built: entries(path)
                .map(|inner| modified(&inner))
                .fold(modified(path), SystemTime::max)
                .min(SystemTime::now()),
            compiled: crate_name.map(|name| (profile.to_owned(), name)),
            from: modified(&fingerprint.join("invoked.timestamp")),
            to: entries(&fingerprint)
                .map(|file| modified(&file))
                .max()
                .unwrap_or(SystemTime::UNIX_EPOCH),
        }
    }

    /// What it has in common with others that are the same crate made into the same thing, for one profile and target. `path`
    /// is its own.
    fn alike<'a>(&'a self, path: &'a Path) -> (Option<&'a Path>, &'a (String, bool)) {
        (path.parent(), &self.what)
    }

    /// Whether it can be run: a program, or the tests of one.
    fn is_program(&self) -> bool {
        let (name, checked) = &self.what;
        let kind = name.split('-').next().unwrap_or_default();
        !checked && ["bin", "test", "example", "bench"].contains(&kind)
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

/// What a command used the last time: on the first line the command, since when it has used just that, when anybody had
/// run here before it, and when it last built everything; then a unit on each, with what it was made into and what was
/// asked for. Lines that begin with `?` are units it has built since in tries that did not build everything, and those
/// with `-` what it used earlier and is still to be removed.
struct Note {
    command: String,
    since: SystemTime,
    active: SystemTime,
    built: SystemTime,
    units: BTreeMap<PathBuf, Built>,
    tried: BTreeMap<PathBuf, Built>,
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

/// Whether one of `new` was built in the place of this unit: the same crate, made into the same and asked for the same.
fn has_successor(new: &BTreeMap<PathBuf, Built>, unit: &Path, built: &Built) -> bool {
    new.iter()
        .any(|(other, like)| other.parent() == unit.parent() && like == built)
}

impl Note {
    /// The note of a command that used these units and has built everything, or everything of a part of what it builds.
    fn after_all_was_built(mut self, used: BTreeMap<PathBuf, Built>, part: bool) -> Self {
        let mut new = used.clone();
        new.retain(|unit, _| !self.units.contains_key(unit));
        // Of what a part did not build it knows nothing, but where it built the like anew, that took its place.
        let stays = |unit: &PathBuf, built: &mut Built| {
            used.contains_key(unit) || (part && !has_successor(&new, unit, built))
        };
        let gone = self.units.extract_if(.., |unit, built| !stays(unit, built));
        let mut gone: Vec<PathBuf> = gone.map(|(unit, _)| unit).collect();
        let tried = self.tried.extract_if(.., |unit, built| !stays(unit, built));
        let given_up = tried.map(|(unit, _)| unit);
        self.given_up.extend(given_up);
        self.tried.retain(|unit, _| !used.contains_key(unit));
        self.built = SystemTime::now();
        if !new.is_empty() || !gone.is_empty() {
            self.since = self.built;
        }
        self.given_up.extend(gone.drain(..));
        self.units.extend(used);
        self
    }

    /// The note of a command that used these units until something did not compile. What it used when everything was built
    /// stays, as the change may be taken back, and so does what this try built, for the next. What the try before left
    /// goes where this one has built the like.
    fn after_a_try(mut self, mut used: BTreeMap<PathBuf, Built>) -> Self {
        used.retain(|unit, _| !self.units.contains_key(unit) && !self.tried.contains_key(unit));
        let gone = self
            .tried
            .extract_if(.., |unit, built| has_successor(&used, unit, built));
        let gone: Vec<PathBuf> = gone.map(|(unit, _)| unit).collect();
        self.given_up.extend(gone);
        self.tried.extend(used);
        self
    }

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
        let (since, active, built) = (time(), time(), time());
        let mut note = Self {
            command,
            since,
            active,
            built,
            units: BTreeMap::new(),
            tried: BTreeMap::new(),
            given_up: BTreeSet::new(),
        };
        let unit = |line: &str| {
            let mut parts = line.split('\t');
            let (unit, made, asked) = (parts.next()?, parts.next()?, parts.next()?);
            let asked = asked.split(' ').filter(|word| !word.is_empty());
            let built = Built {
                made: made.to_owned(),
                asked: asked.map(str::to_owned).collect(),
            };
            Some((PathBuf::from(unit), built))
        };
        for line in lines {
            if let Some(given_up) = line.strip_prefix('-') {
                note.given_up.insert(given_up.into());
            } else if let Some(tried) = line.strip_prefix('?') {
                note.tried.extend(unit(tried));
            } else {
                note.units.extend(unit(line));
            }
        }
        note
    }

    /// In whole or not at all, whatever ends this program.
    fn write(&self, path: &Path) -> Result<(), Error> {
        let time = |time: SystemTime| {
            time.duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        };
        let mut text = format!(
            "{}\t{}\t{}\t{}\n",
            self.command,
            time(self.since),
            time(self.active),
            time(self.built)
        );
        for (mark, units) in [("", &self.units), ("?", &self.tried)] {
            for (unit, built) in units {
                // Cargo names every folder of a unit itself, in ASCII.
                let (unit, asked) = (unit.display(), built.asked.join(" "));
                let _ = writeln!(text, "{mark}{unit}\t{}\t{asked}", built.made);
            }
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
fn twice_in(on_disk: &Contents, command: &Command<'_>, other: &Note) -> Option<Twice> {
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

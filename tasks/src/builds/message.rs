//! What cargo's JSON messages tell about the units a command used.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::folder;

/// One of cargo's messages.
pub(crate) struct Message(Value);

/// A unit a command used, and what it was built as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Used {
    /// From the build directory on: `debug/build/serde/b93e9fe064d33eff`.
    pub(crate) unit: PathBuf,
    /// The name of the target and what was made of it, `serde rlib`: another unit with the same is a second build.
    pub(crate) made: String,
    /// Its features, then what the profile asks for, as `opt-level=2`.
    pub(crate) asked: Vec<String>,
}

/// `line` as a message of cargo's, if it is one. A test may write JSON of its own.
pub(crate) fn parse(line: &[u8]) -> Option<Message> {
    if !line.starts_with(b"{") {
        return None;
    }
    let message: Value = serde_json::from_slice(line).ok()?;
    message["reason"].is_string().then_some(Message(message))
}

impl Message {
    /// Whether everything was built, once cargo is done with it: the tests it then runs do not count.
    pub(crate) fn finished(&self) -> Option<bool> {
        let done = self.0["reason"] == "build-finished";
        done.then(|| self.0["success"] == true)
    }

    /// The units it names. Cargo writes one message for each unit a command needs, also for those that were there
    /// already.
    pub(crate) fn used(&self, build: &Path, target: &Path) -> Vec<Used> {
        let features = self.0["features"].as_array().into_iter().flatten();
        let mut asked: Vec<String> = features
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        for (option, value) in [("opt-level", "opt_level"), ("debug", "debuginfo")] {
            match &self.0["profile"][value] {
                Value::Null => {}
                Value::String(value) => asked.push(format!("{option}={value}")),
                value => asked.push(format!("{option}={value}")),
            }
        }
        self.units(build, target)
            .into_iter()
            .map(|unit| Used {
                unit,
                made: self.made(),
                asked: asked.clone(),
            })
            .collect()
    }

    /// What was compiled and into what: a test and a program are not the same as a library of that name, and neither
    /// is what a check leaves.
    fn made(&self) -> String {
        let name = self.0["target"]["name"].as_str().unwrap_or("build script");
        let test = self.0["profile"]["test"].as_bool() == Some(true);
        let files = self.0["filenames"].as_array().into_iter().flatten();
        let checked = files.filter_map(Value::as_str).all(|file| {
            Path::new(file)
                .extension()
                .is_some_and(|end| end == "rmeta")
        });
        let kind = self.0["target"]["kind"][0].as_str().unwrap_or("run");
        match (test, checked) {
            (true, true) => format!("{name} {kind} test check"),
            (true, false) => format!("{name} {kind} test"),
            (false, true) => format!("{name} {kind} check"),
            (false, false) => format!("{name} {kind}"),
        }
    }

    fn units(&self, build: &Path, target: &Path) -> Vec<PathBuf> {
        match self.0["reason"].as_str() {
            Some("build-script-executed") => self.0["out_dir"]
                .as_str()
                .and_then(|folder| unit_of(Path::new(folder), build))
                .into_iter()
                .collect(),
            Some("compiler-artifact") => {
                let files = || {
                    self.0["filenames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(Path::new)
                };
                let named: Vec<PathBuf> = files().filter_map(|file| unit_of(file, build)).collect();
                if named.is_empty() {
                    // A finished program or library is named where cargo put a copy of it.
                    files()
                        .flat_map(|file| self.units_behind(file, build, target))
                        .collect()
                } else {
                    named
                }
            }
            _ => Vec::new(),
        }
    }

    /// The units `copy` can come from. It is a hard link to the unit's file or a clone of it, so its size and time tell
    /// which one. When none has both, all units of this target may have made it.
    fn units_behind(&self, copy: &Path, build: &Path, target: &Path) -> Vec<PathBuf> {
        let Some(package) = self.0["package_id"].as_str().map(package_name) else {
            return Vec::new();
        };
        let Some(profile) = copy
            .strip_prefix(target)
            .ok()
            .and_then(Path::parent)
            .map(without_examples)
        else {
            return Vec::new();
        };
        let units = profile.join("build").join(package);
        let candidates: Vec<PathBuf> = folders(&build.join(&units))
            .filter(|unit| self.may_have_made(&build.join(&units).join(unit)))
            .map(|unit| units.join(unit))
            .collect();
        let Some(made) = stamp(copy) else {
            return candidates;
        };
        let source = candidates.iter().find(|&unit| {
            files(&build.join(unit).join("out")).any(|file| stamp(&file) == Some(made))
        });
        match source {
            Some(unit) => vec![unit.clone()],
            None => candidates,
        }
    }

    /// Whether the unit is of this message's target: cargo names a unit's fingerprint after its target, as `bin-app`.
    fn may_have_made(&self, unit: &Path) -> bool {
        let Some(name) = self.0["target"]["name"].as_str() else {
            return true;
        };
        files(&unit.join("fingerprint")).any(|file| {
            file.file_name()
                .and_then(|file| file.to_str())
                .and_then(|file| file.strip_suffix(name))
                .is_some_and(|kind| kind.ends_with('-') && !kind.starts_with("dep-"))
        })
    }
}

/// The folder of the profile, for the one a finished file is in: cargo puts examples in a folder below.
fn without_examples(folder: &Path) -> &Path {
    match folder.parent() {
        Some(profile) if folder.ends_with("examples") => profile,
        _ => folder,
    }
}

/// The unit `path` lies in: `<profile>/build/<package>/<hash>`, or the same under the folder of a `--target`.
fn unit_of(path: &Path, build: &Path) -> Option<PathBuf> {
    let parts: Vec<Component<'_>> = path.strip_prefix(build).ok()?.components().collect();
    let at = parts
        .iter()
        .position(|part| part.as_os_str() == "build")
        .filter(|at| (1..=2).contains(at))?;
    let unit: PathBuf = parts.get(..at + 3)?.iter().collect();
    folder::is_unit(&unit).then_some(unit)
}

/// The name in a package id: `registry+https://…#serde@1.0.229`, or `path+file:///…/app#0.1.0` when the last folder has
/// the package's name.
fn package_name(id: &str) -> &str {
    let (source, name) = id.rsplit_once('#').unwrap_or(("", id));
    if let Some((name, _)) = name.split_once('@') {
        return name;
    }
    let source = source.split_once('?').map_or(source, |(path, _)| path);
    source.rsplit('/').next().unwrap_or(source)
}

/// The size of a file and when it was written.
fn stamp(file: &Path) -> Option<(u64, std::time::SystemTime)> {
    let file = file.metadata().ok()?;
    Some((file.len(), file.modified().ok()?))
}

/// The names of the folders in `folder`; none when it is not there.
fn folders(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().into())
}

/// The files in `folder`; none when it is not there.
fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_traced_to_its_unit_under_a_profile_and_under_a_target() {
        let build = Path::new("/w/target");
        let unit = |path: &str| unit_of(Path::new(path), build);
        assert_eq!(
            unit("/w/target/debug/build/serde/b93e9fe064d33eff/out/libserde.rlib"),
            Some("debug/build/serde/b93e9fe064d33eff".into())
        );
        assert_eq!(
            unit("/w/target/wasm32-wasip2/release/build/app/0123456789abcdef/out/app.d"),
            Some("wasm32-wasip2/release/build/app/0123456789abcdef".into())
        );
        assert_eq!(unit("/w/target/debug/app"), None);
        assert_eq!(unit("/w/target/debug/build/serde"), None);
        assert_eq!(unit("/elsewhere/debug/build/serde/b93e9fe064d33eff"), None);
    }

    #[test]
    fn a_package_id_gives_the_name_of_the_package() {
        for (id, name) in [
            (
                "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.229",
                "serde",
            ),
            ("path+file:///w/app#0.1.0", "app"),
            ("path+file:///w/ui#app-ui@0.1.0", "app-ui"),
            (
                "git+https://github.com/o/kit?branch=main#kit-core@0.6.0",
                "kit-core",
            ),
            ("git+https://github.com/o/kit?branch=main#0.6.0", "kit"),
        ] {
            assert_eq!(package_name(id), name, "{id}");
        }
    }

    #[test]
    fn only_messages_of_cargo_are_taken() {
        assert!(parse(br#"{"reason":"build-finished","success":true}"#).is_some());
        assert!(parse(br#"{"level":"info"}"#).is_none());
        assert!(parse(b"{ not json").is_none());
        assert!(parse(b"running 3 tests").is_none());
    }
}

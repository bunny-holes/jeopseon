//! An app that is put together, signed and put in its place, with the tools of the Mac that runs these tests.

#![cfg(target_os = "macos")]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use jeopseon_tasks::Error;
use jeopseon_tasks::mac::{self, App, Running};

const HELPER: (&str, Option<&str>) = ("Contents/MacOS/helper", Some("org.example.app.helper"));

/// A folder with a place for an app.
struct Desk {
    folder: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder for the test");
        Self { folder }
    }

    fn place(&self) -> PathBuf {
        self.folder.path().join("built/App.app")
    }

    /// An app with two programs, which is not signed.
    fn app(&self, version: &str) -> App {
        let app = App::beside(self.place()).expect("a folder beside the place");
        let program = env::current_exe().expect("this test is a program");
        for name in ["app", "helper"] {
            app.copy(&program, format!("Contents/MacOS/{name}"))
                .expect("a copy of the program");
        }
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>org.example.app</string>
  <key>CFBundleExecutable</key><string>app</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
        );
        app.write("Contents/Info.plist", info).expect("a file");
        app
    }

    /// Something in the place, and what is in it.
    fn put(&self, text: &str) {
        fs::create_dir_all(self.place()).expect("a folder");
        fs::write(self.place().join("text"), text).expect("a file");
    }

    fn text(&self) -> String {
        fs::read_to_string(self.place().join("text")).unwrap_or_default()
    }

    /// What is in the folder that the app goes to, hidden or not.
    fn names(&self) -> Vec<String> {
        let built = self.folder.path().join("built");
        let names = fs::read_dir(built).expect("the folder").map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.to_string_lossy().into_owned()
        });
        names.collect()
    }
}

fn tool(program: &str, words: &[&str], path: &Path) -> Output {
    let output = Command::new(program).args(words).arg(path).output();
    let output = output.expect("it comes with macOS");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program}: {said}");
    output
}

fn identifier(signed: &Path) -> String {
    let shown = tool("codesign", &["--display", "--verbose"], signed).stderr;
    let shown = String::from_utf8(shown).expect("text");
    let identifier = shown
        .lines()
        .find_map(|line| line.strip_prefix("Identifier="));
    identifier.expect("a signed program has one").to_owned()
}

#[test]
fn an_app_is_signed_with_what_is_in_it_and_known_by_that() {
    let desk = Desk::new();
    let app = desk.app("1.0");
    app.sign("-", &[HELPER]).expect("no certificate is needed");
    assert!(!app.is_in_place());
    app.put_in_place().expect("the place is free");

    assert_eq!(desk.names(), ["App.app"]);
    assert_eq!(identifier(&desk.place()), "org.example.app");
    let helper = desk.place().join(HELPER.0);
    assert_eq!(identifier(&helper), "org.example.app.helper");

    let same = desk.app("1.0");
    assert!(!same.is_in_place(), "it is not signed yet");
    same.sign("-", &[HELPER]).expect("it is the same app");
    assert!(same.is_in_place());
    drop(same);

    // The programs are the same.
    let next = desk.app("1.1");
    next.sign("-", &[HELPER]).expect("another app");
    assert!(!next.is_in_place());
    next.put_in_place()
        .expect("it takes the place of the other");
    assert_eq!(desk.names(), ["App.app"]);
    let info = fs::read_to_string(desk.place().join("Contents/Info.plist"));
    assert!(info.expect("a file").contains("1.1"));
}

/// The app's own signature is as it was, whatever became of another file in it.
#[test]
fn an_app_that_was_broken_in_its_place_is_not_the_same() {
    let desk = Desk::new();
    let made = || {
        let app = desk.app("1.0");
        app.write("Contents/Resources/words", "whole")
            .expect("a file");
        app.sign("-", &[HELPER]).expect("no certificate is needed");
        app
    };
    made().put_in_place().expect("the place is free");
    for file in ["Contents/Resources/words", HELPER.0] {
        assert!(made().is_in_place());
        fs::write(desk.place().join(file), "broken").expect("a file");
        let whole = made();
        assert!(!whole.is_in_place(), "{file} is broken");
        whole.put_in_place().expect("it takes the place");
    }
    fs::remove_file(desk.place().join("Contents/Resources/words")).expect("it was there");
    assert!(!made().is_in_place(), "a file is lost");
}

#[test]
fn of_a_file_goes_into_the_app_what_is_in_it_and_whether_it_may_be_run() {
    let desk = Desk::new();
    let picture = desk.folder.path().join("picture.png");
    fs::write(&picture, "a picture").expect("a file");
    fs::set_permissions(&picture, fs::Permissions::from_mode(0o600)).expect("it is the test's");
    // A red tag, as Finder keeps it. macOS signs no app with such a file in it.
    let red = format!("{:0<64}", "0000000000000000000C");
    tool("xattr", &["-wx", "com.apple.FinderInfo", &red], &picture);

    let app = desk.app("1.0");
    app.copy(&picture, "Contents/Resources/picture.png")
        .expect("a copy");
    app.sign("-", &[HELPER]).expect("nothing is in its way");
    let copied = |file: &str| {
        let file = app.path().join(file);
        let mode = file.metadata().expect("a file").permissions().mode();
        (fs::read(file).expect("a file"), mode & 0o777)
    };
    assert_eq!(
        copied("Contents/Resources/picture.png"),
        (b"a picture".to_vec(), 0o644)
    );
    assert_eq!(copied(HELPER.0).1, 0o755);
}

#[test]
fn what_is_in_the_place_stays_when_the_new_one_cannot_be_signed() {
    let desk = Desk::new();
    desk.put("before");
    let app = desk.app("1.0");
    let failed = app.sign("nobody has a certificate of this name", &[]);
    assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
    assert!(!app.is_in_place());
    drop(app);
    assert_eq!(desk.text(), "before");
    assert_eq!(desk.names(), ["App.app"]);
}

#[test]
fn the_one_before_comes_back_when_the_new_one_cannot_take_its_place() {
    let desk = Desk::new();
    desk.put("before");
    let nothing = App::beside(desk.place()).expect("a folder beside the place");
    let failed = nothing.put_in_place();
    assert!(matches!(failed, Err(Error::Io { .. })), "{failed:?}");
    assert_eq!(desk.text(), "before");
    assert_eq!(desk.names(), ["App.app"]);
}

#[test]
fn what_an_ended_task_has_left_is_not_in_the_next_app() {
    let desk = Desk::new();
    desk.put("before");
    let left = desk.place().with_file_name(".App.app.new");
    fs::create_dir_all(left.join("App.app/Contents")).expect("a folder");
    fs::write(left.join("App.app/Contents/old"), "old").expect("a file");
    fs::write(left.join("drawing.png"), "old").expect("a file");
    let app = App::beside(desk.place()).expect("the folder is taken over");
    assert!(app.path().starts_with(&left));
    let there = fs::read_dir(&left).expect("a folder").count();
    assert_eq!(there, 0);
    assert_eq!(desk.text(), "before");
}

#[test]
fn an_app_comes_back_when_a_task_was_ended_while_it_replaced_it() {
    let desk = Desk::new();
    desk.put("before");
    let left = desk.place().with_file_name(".App.app.new");
    fs::create_dir(&left).expect("a folder");
    fs::rename(desk.place(), left.join("before")).expect("as the task does");
    drop(App::beside(desk.place()).expect("the folder is taken over"));
    assert_eq!(desk.text(), "before");
    assert_eq!(desk.names(), ["App.app"]);
}

#[test]
fn a_place_without_the_name_of_an_app_is_refused() {
    let desk = Desk::new();
    for place in ["Applications", "", "App.app/.."] {
        let refused = App::beside(desk.folder.path().join(place));
        assert!(matches!(refused, Err(Error::Io { .. })), "{refused:?}");
    }
    let there = fs::read_dir(desk.folder.path()).expect("a folder").count();
    assert_eq!(there, 0);
}

#[test]
fn a_second_task_makes_the_same_app_after_the_first() {
    let desk = Desk::new();
    let first = App::beside(desk.place()).expect("a folder beside the place");
    let (send, seen) = mpsc::channel();
    thread::scope(|scope| {
        for _ in 0..2 {
            let send = send.clone();
            scope.spawn(|| {
                let next = App::beside(desk.place()).expect("its turn comes");
                assert!(!next.path().exists(), "what the other made is not in it");
                next.write("text", "next").expect("a file");
                send.send(desk.text()).expect("the test waits for it");
                next.put_in_place().expect("nobody else is at it");
                drop(send);
            });
        }
        // Long enough to see that they do not go on.
        let early = seen.recv_timeout(Duration::from_millis(300));
        assert!(early.is_err(), "{early:?}");
        first.write("text", "first").expect("a file");
        first.put_in_place().expect("the place is free");
    });
    drop(send);
    assert_eq!(seen.iter().collect::<Vec<_>>(), ["first", "next"]);
    assert_eq!(desk.names(), ["App.app"]);
}

#[test]
fn an_icon_has_every_size_of_one_drawing() {
    let desk = Desk::new();
    let app = App::beside(desk.place()).expect("a folder beside the place");
    let drawing = desk.folder.path().join("icon.svg");
    let missing = app.icon(&drawing, "Contents/Resources/App.icns");
    assert!(matches!(missing, Err(Error::Io { .. })), "{missing:?}");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><circle cx="512" cy="512" r="400" fill="#38f"/></svg>"##;
    fs::write(&drawing, svg).expect("a file");
    app.icon(&drawing, "Contents/Resources/App.icns")
        .expect("macOS reads SVG");
    let icon = app.path().join("Contents/Resources/App.icns");
    let sizes = desk.folder.path().join("sizes.iconset");
    let out = ["-c", "iconset", "-o", &sizes.to_string_lossy()].map(str::to_owned);
    tool("iconutil", &out.each_ref().map(String::as_str), &icon);
    assert_eq!(fs::read_dir(sizes).expect("a folder").count(), 10);

    let app = App::beside(desk.folder.path().join("Other.app")).expect("a folder");
    fs::write(&drawing, "no drawing").expect("a file");
    let failed = app.icon(&drawing, "Contents/Resources/App.icns");
    assert!(matches!(failed, Err(Error::Failed { .. })), "{failed:?}");
}

/// The app that a test has opened. It does not outlive the test, however that ends.
struct Opened(&'static str);

impl Drop for Opened {
    fn drop(&mut self) {
        let left = Running::of(self.0).and_then(|app| app.quit(Duration::from_secs(10)));
        assert!(left.is_ok() || thread::panicking(), "{left:?}");
    }
}

/// An applet of macOS that writes the names of its variables beside itself, and stays until it is asked to quit.
#[test]
#[ignore = "opens an app on the desktop of whoever runs it, without a window"]
fn an_app_gets_only_its_own_variables_and_quits_when_it_is_asked() {
    const ID: &str = "org.example.jeopseon.stays";
    const STAYS: &str = "function run() {
        ObjC.import('Foundation');
        const names = ObjC.deepUnwrap($.NSProcessInfo.processInfo.environment.allKeys).join('\\n');
        const place = ObjC.unwrap($.NSBundle.mainBundle.bundlePath) + '.variables';
        $(names).writeToFileAtomicallyEncodingError(place, true, $.NSUTF8StringEncoding, null);
    }";
    let desk = Desk::new();
    let applet = desk.folder.path().join("Stays.app");
    let compile = ["-l", "JavaScript", "-s", "-e", STAYS, "-o"];
    tool("osacompile", &compile, &applet);
    let info = applet.join("Contents/Info.plist");
    let known = ["-replace", "CFBundleIdentifier", "-string", ID];
    tool("plutil", &known, &info);
    let unseen = ["-replace", "LSUIElement", "-bool", "true"];
    tool("plutil", &unseen, &info);

    let app = App::beside(desk.place()).expect("a folder beside the place");
    for file in [
        "Contents/Info.plist",
        "Contents/MacOS/applet",
        "Contents/Resources/Scripts/main.scpt",
    ] {
        app.copy(applet.join(file), file).expect("a copy");
    }
    app.sign("-", &[]).expect("no certificate is needed");
    app.put_in_place().expect("the place is free");

    // Cargo and nextest give a test many variables that begin with `CARGO_`.
    let _opened = Opened(ID);
    mac::open(desk.place(), &["CARGO_PKG_NAME"]).expect("macOS opens it");
    let variables = desk.place().with_file_name("App.app.variables");
    let start = Instant::now();
    while !variables.exists() {
        assert!(start.elapsed() < Duration::from_secs(30), "it does not run");
        thread::sleep(Duration::from_millis(50));
    }
    let variables = fs::read_to_string(variables).expect("a file");
    let cargos: Vec<&str> = variables
        .lines()
        .filter(|name| name.starts_with("CARGO"))
        .collect();
    assert_eq!(cargos, ["CARGO_PKG_NAME"]);
    assert!(variables.lines().any(|name| name == "HOME"), "{variables}");

    let running = || Running::of(ID).expect("macOS knows what runs");
    assert!(running().opened_from(&applet).is_empty());
    // As when somebody deletes the target folder.
    fs::remove_dir_all(desk.place()).expect("it can go while it runs");
    let ours = running().opened_from(desk.place());
    assert!(!ours.is_empty());
    let early = ours.wait(Duration::ZERO);
    assert!(matches!(early, Err(Error::StillRuns { .. })), "{early:?}");
    ours.quit(Duration::from_secs(10))
        .expect("nothing holds it");
    assert!(running().is_empty());
    ours.quit(Duration::ZERO).expect("it is gone already");
}

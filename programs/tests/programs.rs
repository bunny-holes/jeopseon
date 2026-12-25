//! What an app finds in one environment and another. Each app is a process of its own: what it finds out it keeps.

#![cfg(target_os = "macos")]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// What launchd gives an app that is opened from the Dock.
const LAUNCHD: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The home of somebody whose shell knows a folder with programs.
struct Home(TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().expect("a folder for the test"));
        home.program(
            "shell",
            "#!/bin/sh\necho asked >> \"$HOME/asked\"\n\
             # As a terminal starts it: only then zsh reads .zshrc.\n[ \"$1\" = -ilc ] || exit 1\n\
             PATH=\"$HOME/tools:.:$PATH\"\n\
             [ ! -e \"$HOME/.zshrc\" ] || . \"$HOME/.zshrc\"\nexport PATH\nexec /bin/sh -c \"$2\"\n",
        );
        // It is run by another program of the person's, as a script of node is.
        home.program("tools/hello", "#!/usr/bin/env greeter\n");
        home.program(
            "tools/greeter",
            "#!/bin/sh\necho \"hello from $(basename \"$1\")\"\n",
        );
        fs::write(home.path("tools/notes"), "no program").expect("a file");
        home
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn program(&self, path: &str, text: &str) {
        program(&self.path(path), text);
    }

    /// What an [`app`] says that is given this `PATH`, once it knows all of the folders `awaited`.
    fn app(&self, shell: &Path, path: &str, awaited: &str) -> Vec<String> {
        self.start("app", self.0.path(), shell, path, awaited)
    }

    /// One of the apps below, in this home or another.
    fn start(
        &self,
        app: &str,
        home: &Path,
        shell: &Path,
        path: &str,
        awaited: &str,
    ) -> Vec<String> {
        self.said(&mut self.command(app, home, shell, path, awaited))
    }

    fn command(&self, app: &str, home: &Path, shell: &Path, path: &str, awaited: &str) -> Command {
        let itself = env::current_exe().expect("this test is a program");
        let mut command = Command::new(&itself);
        command
            .args(["--exact", app, "--ignored"])
            .env_clear()
            .env("HOME", home)
            .env("SHELL", shell)
            .env("PATH", path)
            .env("AWAITED", awaited)
            .env("SAY", self.path("said"))
            .env("ITSELF", itself);
        command
    }

    /// What an app has said once it has ended.
    fn said(&self, app: &mut Command) -> Vec<String> {
        let output = app.output().expect("the test starts itself");
        assert!(output.status.success(), "{output:?}");
        let said = fs::read_to_string(self.path("said")).expect("it has said something");
        said.lines().map(str::to_owned).collect()
    }
}

/// The same app as the one program of a terminal.
fn in_a_terminal(app: &Command) -> Command {
    let mut terminal = Command::new("/usr/bin/script");
    terminal
        .args(["-q", "/dev/null"])
        .arg(app.get_program())
        .args(app.get_args())
        .env_clear()
        .stdin(Stdio::null());
    let set = app.get_envs();
    terminal.envs(set.filter_map(|(name, value)| Some((name, value?))));
    terminal
}

fn tell(process: &str, signal: &str) -> bool {
    let told = Command::new("/bin/kill")
        .args([signal, "--", process])
        .stderr(Stdio::null())
        .status();
    told.expect("macOS has it").success()
}

fn program(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("it may be run");
}

/// Waits until the app knows the folders that the test has named. The shell of a computer that has much to do can take
/// longer than an app waits.
fn wait_for_the_shell() {
    let awaited = env::var("AWAITED").expect("the test says what for");
    until(|| missing(&awaited, &jeopseon_programs::path().to_string_lossy()).is_empty());
}

fn until(so: impl Fn() -> bool) {
    let start = Instant::now();
    while !so() && start.elapsed() < Duration::from_secs(60) {
        thread::sleep(Duration::from_millis(50));
    }
}

/// The whole paths of one `PATH` that are not in the other.
fn missing(all: &str, path: &str) -> Vec<PathBuf> {
    let there: Vec<PathBuf> = env::split_paths(path).collect();
    let all = env::split_paths(all).filter(|folder| folder.is_absolute());
    all.filter(|folder| !there.contains(folder)).collect()
}

#[test]
#[ignore = "started by the tests here, each time in another environment"]
fn app() {
    let say = env::var_os("SAY").expect("the test says where");
    let start = Instant::now();
    let first = jeopseon_programs::path();
    let waited = start.elapsed() >= Duration::from_secs(4);
    wait_for_the_shell();
    let hello = jeopseon_programs::command("hello").output();
    let hello = hello.map_or_else(
        |error| error.kind().to_string(),
        |hello| String::from_utf8_lossy(&hello.stdout).trim().to_owned(),
    );
    let found = |name: &str| format!("{:?}", jeopseon_programs::find(name));
    let path = jeopseon_programs::path().to_string_lossy();
    let said = [
        &path,
        &*hello,
        &found("hello"),
        &found("notes"),
        &found("sh"),
        &found("/bin/ls"),
        &(waited || first == jeopseon_programs::path()).to_string(),
    ];
    fs::write(say, said.join("\n")).expect("a file");
}

#[test]
fn an_app_from_the_dock_finds_what_the_shell_finds() {
    let home = Home::new();
    let tools = home.path("tools");
    let said = home.app(&home.path("shell"), LAUNCHD, &tools.to_string_lossy());

    let folders: Vec<PathBuf> = env::split_paths(&said[0]).collect();
    assert_eq!(
        folders[..5],
        [
            &*tools,
            Path::new("/usr/bin"),
            Path::new("/bin"),
            Path::new("/usr/sbin"),
            Path::new("/sbin")
        ]
    );
    assert!(folders.contains(&home.path(".local/bin")), "{folders:?}");
    assert!(
        folders.iter().all(|folder| folder.is_absolute()),
        "{folders:?}"
    );
    assert_eq!(said[1], "hello from hello");
    assert_eq!(said[2], format!("{:?}", Some(tools.join("hello"))));
    assert_eq!(said[3], "None", "a file that may not be run");
    assert_eq!(said[4], format!("{:?}", Some("/bin/sh")));
    assert_eq!(said[5], format!("{:?}", Some("/bin/ls")));
    assert_eq!(said[6], "true", "who asks first waits for the answer");
}

#[test]
#[ignore = "started by the test below, as an app"]
fn app_with_an_installer() {
    let home = env::home_dir().expect("the test gives it one");
    let asked = || {
        let asked = fs::read_to_string(home.join("asked")).unwrap_or_default();
        asked.lines().count()
    };
    let late = || jeopseon_programs::find("late");
    wait_for_the_shell();
    assert_eq!((late(), late()), (None, None));
    assert_eq!(asked(), 1, "nothing has changed");

    program(&home.join("new/late"), "#!/bin/sh\n");
    assert_eq!(late(), None, "nobody has told the shell");
    // This line takes its time. Only who misses the program waits for it.
    let line = "while [ ! -e \"$HOME/go\" ]; do /bin/sleep 0.1; done\nPATH=\"$HOME/new:$PATH\"\n";
    fs::write(home.join(".zshrc"), line).expect("a file");
    thread::scope(|scope| {
        let missed = scope.spawn(|| {
            let start = Instant::now();
            late().is_some() || start.elapsed() >= Duration::from_secs(4)
        });
        until(|| asked() == 2);
        let start = Instant::now();
        assert!(jeopseon_programs::find("hello").is_some(), "as before");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        fs::write(home.join("go"), "").expect("a file");
        assert!(missed.join().expect("it ends"), "who misses it waits");
    });
    until(|| late().is_some());
    assert_eq!(late(), Some(home.join("new/late")));
    assert_eq!(jeopseon_programs::find("nobody"), None);
    assert_eq!(asked(), 2, "once for the change");
    fs::write(env::var_os("SAY").expect("the test says where"), "").expect("a file");
}

#[test]
fn what_is_installed_while_an_app_runs_is_found_without_opening_it_again() {
    let home = Home::new();
    let tools = home.path("tools");
    home.start(
        "app_with_an_installer",
        home.0.path(),
        &home.path("shell"),
        LAUNCHD,
        &tools.to_string_lossy(),
    );
}

#[test]
fn an_app_from_a_terminal_does_not_ask() {
    let home = Home::new();
    let said = home.app(&home.path("shell"), "/usr/sbin:.:/bin", "");
    assert_eq!(said[0], "/usr/sbin:/bin");
    assert_eq!(said[1], "entity not found");
    assert_eq!(said[2], "None");
    assert!(!home.path("asked").exists());
}

/// As with a shell that waits for something, and an app that crashes or is ended by force.
#[test]
fn a_shell_ends_with_the_app_that_asks_it() {
    let home = Home::new();
    home.program(
        "stuck",
        "#!/bin/sh\n/bin/sleep 300 &\necho $$ $! > \"$HOME/running\"\nwait\n",
    );
    let nothing = "/nobody/says/this";
    let mut app = home
        .command("app", home.0.path(), &home.path("stuck"), LAUNCHD, nothing)
        .process_group(0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the test starts itself");
    let running = || fs::read_to_string(home.path("running")).unwrap_or_default();
    until(|| running().ends_with('\n'));
    // By force, and all that is in its process group.
    assert!(tell(&format!("-{}", app.id()), "-KILL"));
    app.wait().expect("it ends");

    let running = running();
    let left = || -> Vec<&str> {
        let running = running.split_whitespace();
        running.filter(|process| tell(process, "-0")).collect()
    };
    until(|| left().is_empty());
    let left = left();
    // Nor does the test leave them when it fails.
    for process in &left {
        tell(process, "-KILL");
    }
    assert!(
        !running.is_empty() && left.is_empty(),
        "{running}: {left:?}"
    );
}

#[test]
#[ignore = "started by the shell of the test below"]
fn app_that_the_shell_starts() {
    let home = env::home_dir().expect("the test gives it one");
    let path = jeopseon_programs::path().to_string_lossy();
    fs::write(home.join("told"), &*path).expect("a file");
}

/// Else that one asks the next shell, which starts it again, and so on.
#[test]
fn an_app_that_the_shell_starts_does_not_ask_again() {
    let home = Home::new();
    // Before the shell has changed anything, as a line in .zshenv does. It ends here when it goes wrong.
    home.program(
        "shell",
        "#!/bin/sh\necho asked >> \"$HOME/asked\"\n\
         [ $(wc -l < \"$HOME/asked\") -ge 5 ] || \"$ITSELF\" --exact app_that_the_shell_starts --ignored\n\
         PATH=\"$HOME/tools:$PATH\"\nexport PATH\nexec /bin/sh -c \"$2\"\n",
    );
    let tools = home.path("tools");
    home.app(&home.path("shell"), LAUNCHD, &tools.to_string_lossy());
    let asked = fs::read_to_string(home.path("asked")).expect("it was asked");
    assert_eq!(asked.lines().count(), 1);
    let told = fs::read_to_string(home.path("told")).expect("it has started one");
    assert_eq!(missing(LAUNCHD, &told), [""; 0].map(PathBuf::from));
    let usual = home.path(".local/bin");
    assert_eq!(
        missing(&usual.to_string_lossy(), &told),
        [""; 0].map(PathBuf::from)
    );
}

/// Somebody has started it there with a `PATH` like that of launchd, or their `.zshenv` has, which comes before all that
/// changes the `PATH`.
#[test]
fn a_shell_answers_an_app_that_has_a_terminal() {
    let home = Home::new();
    let tools = home.path("tools");
    fs::write(home.path(".zshrc"), "PATH=\"$HOME/tools:$PATH\"\n").expect("a file");
    // Like zsh, bash since version 4 stops when it is interactive and another program has the terminal. macOS has an
    // older one.
    home.program(
        "bash",
        "#!/bin/sh\n(: < /dev/tty) 2> /dev/null && kill -s TTIN $$\n\
         PATH=\"$HOME/tools:$PATH\"\nexport PATH\nexec /bin/sh -c \"$2\"\n",
    );
    for shell in [Path::new("/bin/zsh"), &home.path("bash")] {
        let app = home.command(
            "app",
            home.0.path(),
            shell,
            LAUNCHD,
            &tools.to_string_lossy(),
        );
        let said = home.said(&mut in_a_terminal(&app));
        let missing = missing(&tools.to_string_lossy(), &said[0]);
        assert_eq!(missing, [""; 0].map(PathBuf::from), "{}", shell.display());
    }
}

#[test]
fn without_an_answer_the_usual_places_are_searched() {
    let home = Home::new();
    home.program(".local/bin/hello", "#!/bin/sh\necho 'hello from home'\n");
    let said = home.app(Path::new("/usr/bin/false"), LAUNCHD, "");
    assert_eq!(said[1], "hello from home");
    let folders: Vec<PathBuf> = env::split_paths(&said[0]).collect();
    assert_eq!(folders[0], Path::new("/opt/homebrew/bin"));
    assert_eq!(
        folders.last().map(PathBuf::as_path),
        Some(Path::new("/sbin"))
    );
}

#[test]
#[ignore = "asks the shell of whoever runs it"]
fn this_computers_own_shell_answers() {
    let home = Home::new();
    let shell = PathBuf::from(env::var_os("SHELL").expect("a terminal has one"));
    let own = env::home_dir().expect("a home");
    let terminal = Command::new(&shell)
        .args(["-ilc", "printf '%s' \"$PATH\" > \"$SAY\""])
        .env_clear()
        .env("HOME", &own)
        .env("PATH", LAUNCHD)
        .env("SAY", home.path("said"))
        .output();
    assert!(terminal.expect("it starts").status.success());
    let terminal = fs::read_to_string(home.path("said")).expect("it has said something");

    let said = home.start("app", &own, &shell, LAUNCHD, &terminal);
    assert_eq!(missing(&terminal, &said[0]), [""; 0].map(PathBuf::from));
}

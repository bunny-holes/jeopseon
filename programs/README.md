# jeopseon-programs

Finds and starts the programs a person's terminal finds, from an app that was opened from the Dock. A crate of the
[jeopseon](https://jeopseon.xiyo.dev) family.

```rust
// The `git` of the person's terminal. It finds there what it starts itself, such as `gh`.
let status = jeopseon_programs::command("git").arg("status").output()?;

if jeopseon_programs::find("ffmpeg").is_none() {
    println!("FFmpeg is not installed");
}
```

An app that is opened from the Dock, from Finder or at login gets the `PATH` of launchd:
`/usr/bin:/bin:/usr/sbin:/sbin`. What the person has installed with Homebrew, mise, nvm or bun is not on it. Their
terminal finds it because their shell says where it is, so on macOS this crate asks that shell: once, the first time an
app looks for a program, and only when it was given the `PATH` of launchd.

- **As a terminal asks it.** The shell is started as a login shell and interactive. One that is not interactive does
  not read `.zshrc`, where most installers write their line. Where the app has a terminal itself, that stays the app's.
- **In a limited time.** It takes some tenths of a second, and seconds on a computer that has much to do. Who needs the
  answer waits four seconds at most, and goes on with the usual places of programs until it comes. An app that must not
  wait asks when it starts: `std::thread::spawn(jeopseon_programs::path)`.
- **Again when something was installed.** When a program is not found and `.zshrc` or another file that the shell reads
  has changed since, the shell is asked once more. So an app finds what its person has installed without being opened
  again.
- **Nothing stays behind.** A shell that waits for something that does not come is ended after a minute, and with the
  app when that ends before, also by force: with all that it has started.
- **Once, also when the shell starts who asks.** A program that a line in `.zshenv` starts, and that has this crate in
  it, finds `JEOPSEON_ASKS_FOR_PATH` in its environment and does not ask again.
- **Its `PATH` and nothing else.** No other variable is taken over, and the environment of the app itself does not
  change.
- **Whole paths only.** An entry such as `.` would have the app run what lies in the folder it works in.
- **On Windows** a program has an ending of `PATHEXT`: `npx` is `npx.cmd`, and not the script for Unix beside it. What
  is started opens no console window. There and on Linux an app has the `PATH` of the session, and nothing is asked.

It is a Rust implementation written here, on the standard library, and on macOS on `nix` for one call of the system.

The tests ask shells made for them. The one that asks yours is ignored:
`cargo nextest run -p jeopseon-programs --run-ignored only` runs it.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

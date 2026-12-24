# jeopseon

접선 (*jeopseon*, "tangent": the line that touches a curve at one point): the mechanisms the adapters of several apps
share, beside each app's core.

An app built as ports and adapters keeps its ports, the traits that say what it needs, in its core, in its own words.
The adapters behind those ports do the work with the world: find services nearby, keep a file of settings, keep a
secret in the OS's keychain. Several apps need the same mechanisms; jeopseon holds them once. An app uses a jeopseon
module inside its own adapter, and jeopseon never sees the app's ports. [Burrow](https://github.com/bunny-holes/burrow)
is to be its first user. Its companion for the look is [saseon](https://github.com/bunny-holes/saseon).

**See it at [jeopseon.xiyo.dev](https://jeopseon.xiyo.dev)** in English and [Korean](https://jeopseon.xiyo.dev/ko/).

## What it is not

- Not the ports. A trait that says what an app needs belongs to that app's core.
- Not a framework. It does not own the app's main loop, pick an async runtime or decide anything for the app: a module
  does one mechanism and reports what happened.
- Not a place for an app's words. No name, field, default or document here says what an app is about.
- Not code for later. A module comes when an app uses it.

## How it is built

jeopseon puts proven crates together the way NestJS puts its modules together: an app picks the modules it needs and
gets each one ready to use, without wiring the crate under it itself. Each module is a Cargo feature of its name, and
none is on by default.

It goes in two steps:

1. **Now, wrap.** Each module wraps one proven crate, so it comes quickly. The module's documentation names the crate
   and says what it is: a Rust implementation of the mechanism, or a binding to an OS or C library.
2. **Next, a real Rust implementation.** A module moves to a Rust implementation of its mechanism: one found, or, when
   there is none, one written here.

So the public API is jeopseon's own types, never the wrapped crate's. The crate under a module can change, and the apps
that use it do not.

Every module keeps one contract:

- **Errors.** One `Error` enum per module, `#[non_exhaustive]`. It tells a value the app gave wrong apart from the
  mechanism failing, and holds no type of the wrapped crate.
- **Threads.** No async runtime is needed. A module that waits runs its own thread and reports over a
  `std::sync::mpsc` channel; the app moves what it gets into its own loop or runtime.
- **Logs.** Through the `tracing` facade, never printed. The app installs the subscriber.
- **Lifetime.** Starting returns a handle. Dropping the handle stops the mechanism and cleans up after it.
- **Claims.** A value that comes from the network or a file is a claim: its length and characters are checked before
  the app sees it, and what fails is dropped.
- **Unsafe code.** None, but OS FFI that has no safe binding, and that only in one `sys.rs` per OS, which says so with
  `#![expect(unsafe_code, reason = "…")]` and says why each unsafe block is sound. Anywhere else it is forbidden
  (`unsafe_code = "deny"`), and no type of a binding is in a public signature.

Modules come one at a time, each when an app uses it. A layer that starts and stops several modules as one, NestJS's
module assembly, comes when two modules need it.

## Crates

| Crate | What it does | Licence |
| --- | --- | --- |
| `jeopseon` | The modules below: finds and tells services on the local network (`discovery`), captures and puts in mouse and keyboard input (`input`), checks and turns on incoming Remote Desktop connections (`remote_desktop`), and places an icon in the Windows tray or the Mac's menu bar (`tray`) | MIT OR Apache-2.0 |
| [`jeopseon-files`](files) | Replaces a file whole: whoever reads it finds the old one or the new one | MIT OR Apache-2.0 |
| [`jeopseon-network`](network) | Says which network this computer is on, by its router, and when that changes | MIT OR Apache-2.0 |
| [`jeopseon-programs`](programs) | Finds and starts the programs a person's terminal finds, from an app that was opened from the Dock | MIT OR Apache-2.0 |
| [`jeopseon-tasks`](tasks) | The tasks of an app's `cargo xtask`: the same words in every repository, build output that stays warm and small, and on a Mac a signed app of it | MIT OR Apache-2.0 |

The crates beside `jeopseon` are libraries of their own, each in its own folder and with only its own dependencies. What
is said above of a module holds for them, but that they have no feature: an app names the crate. `jeopseon-tasks` is for
an app's developers and not for the app: it runs programs and prints what they do.

## Modules

The modules of the crate `jeopseon`:

| Module      | Feature     | Wraps                                           | What it does                                                                                                                                        |
| ----------- | ----------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `discovery` | `discovery` | `mdns-sd`, a Rust implementation of mDNS and DNS-SD; on iOS, `astro-dnssd`, a binding to the system's DNS-SD | `Advertiser` tells the network about a service, on all of the host's addresses or the ones it waits on, until it is dropped; `Browser` finds the services of one type and sends appeared, changed and gone events over a channel |
| `input`     | `input`     | Bindings to OS APIs, Core Graphics on macOS (`core-graphics`, `objc2-core-graphics`) and Win32 on Windows (`windows-sys`), under a Rust implementation written here | `Capture` takes this computer's mouse and keyboard when its pointer crosses a watched edge of the screen, and sends what the user does over a channel until released. A Mac sends trackpad gestures as they happen with `Input::Gesture`. `Emulator` puts in another computer's input, cancels open gestures on release, never repeats a key by itself, and posts the up of every key and button it holds on release, on drop and on a panic that unwinds; with `panic = "abort"` only a panic hook on another thread can. A posted up is handed to the OS, not known to have taken effect (`docs/input.md`, "When the process ends") |
| `remote_desktop` | `remote_desktop` | `windows`, a binding to Win32 and COM | `state()` checks whether this computer accepts Remote Desktop connections. `enable()` turns that on when disabled. |
| `tray` | `tray` | AppKit (`objc2-app-kit`) and Win32 (`windows-sys`) bindings under a Rust implementation written here | `Tray` keeps an icon in the bar, updates its picture, tip and menu and sends its rectangle on activation or the index chosen from the menu |

The candidates for the next modules are in the [roadmap](https://github.com/bunny-holes/jeopseon/issues/1).

### discovery on each platform

|                                                         | Windows, Linux                                      | macOS                                               | iOS                                                    |
| ------------------------------------------------------- | --------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------ |
| Wraps                                                   | `mdns-sd` 0.22, a Rust implementation               | `mdns-sd` 0.22, a Rust implementation               | `astro-dnssd` 0.3, a binding to the system's DNS-SD    |
| Tell on every address (`Addresses::All`)                | Yes, but no IPv6 link-local one                     | Yes, but no IPv6 link-local one                     | Yes, each link-local one on its own interface          |
| Tell on IPv4 or one address (`Ipv4`, `Only`)            | Yes                                                 | Yes                                                 | No: `Error::Unsupported`                               |
| Appeared and gone                                       | Yes                                                 | Yes                                                 | Yes                                                    |
| Changed                                                 | When the port, a TXT property or an address changes | When the port, a TXT property or an address changes | Only when found on another interface, or lost on one   |
| Addresses with the port, a link-local one scoped        | Yes                                                 | Yes                                                 | Yes                                                    |
| TXT properties checked as claims                        | Yes, in the order told                              | Yes, in the order told                              | Yes, sorted by key                                     |
| A refusal of the local network told                     | No: mdns-sd cannot tell it from a quiet network     | No: mdns-sd cannot tell it from a quiet network     | `Event::Refused`, `Error::Refused`                       |

On macOS, `RUSTFLAGS="--cfg jeopseon_dns_sd"` takes the iOS way, to try it on a Mac. On iOS, an app:

- names each service type it tells or finds in `NSBonjourServices` in its `Info.plist`, and says why it uses the local
  network in `NSLocalNetworkUsageDescription`;
- may be refused the local network, even before the user has answered the system's prompt: a browser sends
  `Event::Refused` and asks again every two seconds, and `Advertiser::start` returns `Error::Refused`;
- gets TXT properties sorted by key, finds no pair whose value is empty, finds a key told with no `=` with itself as its
  value, and can tell a pair of at most 254 bytes;
- is not told a change of a service's port, TXT properties or addresses while it is told, only a service found on
  another interface or lost on one;
- finds services on the networks the device is on, not peer to peer over AWDL between devices with no network in
  common: that is not turned on yet;
- tells a service only while it is in the foreground: iOS suspends an app in the background, and mDNSResponder may then
  stop serving its advertiser;
- has a connection of its own to mDNSResponder for each advertiser and browser.

The module's documentation says more. Most of these come from what astro-dnssd cannot do (#14). Once an app needs on
iOS a service's changes followed, a service told on IPv4 or one address, or TXT properties as they were told, a binding
written here is to take astro-dnssd's place.

### input on each platform

|                         | macOS                                                                   | Windows                                                                                   | Linux, iOS and the rest |
| ----------------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ----------------------- |
| Binds                   | Core Graphics: `core-graphics` 0.25 and `objc2-core-graphics` 0.3, the Dock tap and the private cursor property in `src/input/macos/sys.rs` | Win32: `windows-sys` 0.61, from `src/input/windows/sys.rs`                               | Nothing                 |
| Capture                 | A HID tap and a session tap for gestures | `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks on a thread of their own                         | `Error::Unsupported`    |
| Trackpad gestures | Capture and post system swipes and pinches, app zoom, rotation and smart zoom | Put in swipes, app zoom and rotation as touch contacts. No gesture capture | `Error::Unsupported` |
| The cursor, captured    | Held where it crossed, and put back on every motion that moves it; hidden as far as a process not in front may, or from behind through a private property when the app allows it | Held in the middle of a display, under a one-pixel window with an empty cursor            |                         |
| Emulation               | `CGEventPost` at the HID and session locations                                       | `SendInput`: keys by scan code, motion as absolute moves, so acceleration applies once    | `Error::Unsupported`    |
| Input put in, marked    | The event source's user data                                            | `dwExtraInfo` for `SendInput`, the touch signature for promoted mouse input                                                                             |                         |
| Permissions             | Accessibility, and Input Monitoring to capture (`permitted`, `ask`)     | None                                                                                      |                         |

The Mac's trackpad settings decide which system gestures reach the Dock. If the session tap cannot see the
undocumented events, gestures stay on the Mac. Windows needs its touch gestures enabled for system swipes and
an app that accepts touch for zoom and rotation. See [Trackpad gestures](docs/input.md#trackpad-gestures).

Keys are USB HID usages, which say where a key is: the layout of the computer the input goes into decides what it
types. An app:

- on macOS, needs Accessibility to put input in and to capture, and Input Monitoring to capture; `Error::Permission`
  says which is missing, and `input::ask` shows the system's prompt;
- on macOS, may see the cursor stay where it crossed: the system hides it only for a process it counts as in front,
  unless the app allows a private interface (`Capture::allow_private_cursor_hiding`), which Apple may change or take
  away in any release;
- on macOS, keeps keys on this computer while a password field or a terminal holds Secure Input, which is not detected;
- on Windows, puts nothing into a window of a higher integrity level, nor sees input for one, unless it runs elevated or
  with UI Access; follows the secure desktop (the lock screen, the sign-in screen, Ctrl+Alt+Del, an elevation prompt)
  only when it runs as SYSTEM in the session, and otherwise ends a capture there;
- carries the input between the computers itself, and decides when control moves.

The module's documentation and `docs/input.md` say more. The bindings are to the OS's own interfaces, so nothing is to
take their place but a safe binding of the same calls, found or written here, which would leave `sys.rs` with no unsafe
code; the mechanism on top is a Rust implementation already.

### remote_desktop on each platform

On Windows, `state()` reports `Enabled` when the effective setting allows connections, `TermService` runs and every
active firewall profile lets them in. A policy denying connections gives `BlockedByPolicy`. A local denial, stopped
service or closed profile gives `Disabled`. Windows Home and other operating systems give `Unsupported` for both calls.
An unreadable setting needed for the decision gives an error.

Use `enable()` as an administrator on trusted networks. It changes only a `Disabled` host. If policy disables
Network Level Authentication (NLA) or an active firewall blocks all inbound traffic, nothing changes. Otherwise
it requires NLA and verifies that setting before starting the service and enabling the Remote Desktop rule group
on active profiles that need it. An existing local or policy allowance stays in effect. Only a local denial is
lifted, after the service and firewall checks.

On failure, `enable()` restores any local denial it lifted, reverses its firewall changes and stops only a service
it started. NLA can stay required. If Windows refuses to restore a setting, the error reports that too.
Both calls run on the calling thread. The app chooses the thread, frequency and order of calls.

### tray on each platform

Run `cargo run --features tray --example tray`. Each event prints on its own line. Click to swap a square for a
diamond and change the tip and menu. Right-click for the menu and choose Quit to remove the icon.
The app decides where to place a panel using the rectangle in `Event::Click`.

- Windows runs a hidden window on a thread of its own in the calling desktop session, including Remote Desktop.
  The rectangle uses physical pixels from the top left of the primary display, y down. The icon follows the system
  theme and primary display scale. Space and Enter activate the focused icon. Shift+F10 opens the menu beside it.
  If the taskbar is absent, the handle accepts updates while waiting for Explorer. When the taskbar starts or
  restarts, the icon returns with its latest settings. Forced termination can leave an icon until Explorer refreshes.
- On macOS start, update and drop on the main thread. Run the app's AppKit loop there and receive events on another
  thread. The rectangle uses points from the bottom left of the primary display, y up. AppKit colours the template.
- Other systems return `Error::Unsupported`.

`Icon::draw` takes an opacity mask at 16, 20, 24, 28 and 32 pixels. Windows picks the nearest size, preferring
the larger on a tie. macOS uses the 16 and 32 pixel masks for one 16-point image.

`Tray::update(&mut self, icon: &Icon, tip: &str, menu: Vec<Item>)` keeps the icon and receiver in place.
An open menu keeps the rows it showed. `Event::Selected` counts from zero in that menu, including separators.
The next opening uses the latest update. Pass an empty menu to disable secondary click. Drop the handle to remove the icon.

## Use

An app pins a tag and turns on the modules it uses:

```toml
[dependencies]
jeopseon = { git = "https://github.com/bunny-holes/jeopseon", tag = "v0.2.0", features = ["discovery"] }
```

Modules are used by their full path, such as `jeopseon::discovery::Browser`; there is no prelude. Each module's
documentation has an example.

Another crate is taken by its own name from the same repository, from the release after v0.2.0 on:

```toml
jeopseon-network = { git = "https://github.com/bunny-holes/jeopseon", tag = "vX.Y.Z" }
```

## Check

`cargo xtask verify`: rustfmt, cargo-deny, clippy with warnings as errors on every crate and feature, here and for
`x86_64-pc-windows-msvc`, on a Mac also for `aarch64-apple-ios`, the tests (cargo-nextest), the doc tests, and the site's
messages, types, formatting and lint. `cargo xtask check` and `cargo xtask test`, with `-p <crate>` for one crate, are
the quick ones in between; `cargo xtask` says what there is. The tasks come from [`jeopseon-tasks`](tasks), so `target`
keeps only what they use.

`cargo xtask site` builds both languages into `target/site` and checks the HTML; `--deploy` sends them. The site uses
markdown-it for its table support and the heading tokens it gives us to check translations. Raw HTML stays off.

A test that needs a real network or OS is ignored there; `cargo nextest run --workspace --all-features --run-ignored only` runs
those on a machine that has one (for input, a desktop, and on macOS Accessibility and Input Monitoring for the
terminal. The desktop test moves the pointer to the right edge and, on a Mac, captures there, posts three Dock swipes
and presses F19. A Windows test injects and cancels four contacts near the centre of a display), and on a
Mac, with `RUSTFLAGS="--cfg jeopseon_dns_sd"`, the iOS way. In an iOS simulator:
`cargo test --all-features --target aarch64-apple-ios-sim --no-run` builds the tests (`rustup target add
aarch64-apple-ios-sim` first), and `xcrun simctl spawn booted <test binary> --ignored` runs one.

The Windows `remote_desktop` tests read the local state. The `enable()` test fails before calling it unless
the machine already accepts connections. Keep the settings stable during the tests. If another process disables
connections between calls, the test can reconfigure NLA, the service, the firewall group and the local switch.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`). `REUSE.toml` records every file.

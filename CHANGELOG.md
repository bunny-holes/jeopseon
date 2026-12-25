# Changelog

Every release of jeopseon, newest first, with one tag each, `vX.Y.Z`. The form is
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions are
[Semantic Versioning](https://semver.org/spec/v2.0.0.html): before 1.0, a minor release may break what an app wrote, and
says so here with how to move.

## [Unreleased]

### Added

- `jeopseon-tasks`, a crate of its own in this workspace, for the `cargo xtask` of an app. Every repository gets the same
  words: `check`, `test`, `verify` and `clean`, beside those of its own. After a task has succeeded it removes what no
  task's latest run used, which cargo never does: builds for an earlier dependency, feature set, profile or toolchain. So
  a target folder stays warm and stays small, in place of growing or of being deleted and built again. It also names the
  crates two tasks build each for itself, and why. (#56)
- `jeopseon-tasks` makes an app of what cargo built, in the module `mac`, for the `dev` and `dist` of an app on macOS.
  `App` is put together in a hidden folder beside the place it goes to, with its programs, its `Info.plist` and an
  icon in every size from one drawing, and signed from the inside out. A file is copied without its tags of Finder,
  with which macOS signs nothing. The app that is there stays as it was until then, and comes back when the new one
  cannot take its place; one that is the same, and whole, need not be replaced. `Running` asks the app that runs to
  quit and waits for it. `open` opens the new one as the Dock does: nothing of the environment of the shell or the
  agent that ran the task reaches it, but the variables of its own. (#58)
- jeopseon's own commands are `cargo xtask` tasks too: `verify` in place of `scripts/check.sh`, and `site [--deploy]` in
  place of `scripts/site.sh`. The unit tests of discovery's iOS way run on a Mac beside the others, with no build of
  their own. (#56)
- `jeopseon-files`, a crate of its own in this workspace: `replace` puts a new file in the place of an old one once it is
  whole, and returns when the disk has it. Whoever reads the file finds the old one or the new one, also after a power
  cut. It is for its owner alone from its first byte on, and a link to it stays. What an app leaves that is ended while
  it writes goes with the next write. `replace_quickly` has a thread wait for the disk, for the thread that draws, and
  `replace_unsynced` nobody, for a cache. (#63)
- `jeopseon-programs`, a crate of its own in this workspace: `find` says where a program is, `command` starts it, and
  `path` is the `PATH` for what an app starts. An app that is opened from the Dock gets the `PATH` of launchd, without
  what the person has installed, so on macOS their shell is asked as a terminal asks it: once, and again when a program
  is missing and a file that the shell reads has changed since. A shell that does not answer ends with the app, or
  after a minute. (#62)
- `jeopseon-network`, a crate of its own in this workspace: `Watcher` says which network this computer is on, by the
  router of the physical link it goes out by, and when that changes. `Event::Left` tells a change at once, and
  `Event::Settled` the network once it lasts, or none. A VPN that takes the default route does not hide the router, and
  no permission is needed. On macOS and Windows; elsewhere `Error::Unsupported`. A router's hardware address can place
  a home on a map: it is never logged, `Debug` hides it, and an app keeps a keyed hash at most. New libraries come as
  crates of their own; the modules stay in `jeopseon`. (#52)
- `remote_desktop` checks whether this computer accepts Remote Desktop connections and enables them on Windows
  with Network Level Authentication. Repairs preserve existing local and policy allowances and roll back changes
  that opened access on failure. Both calls return `State::Unsupported` on other platforms and Windows Home. (#46)

- `input` tells where along the edge the pointer crossed or reached, and puts it in at the same place: leaving at the
  top of one screen comes in at the top of the other, whatever their sizes. `along` runs from 0 at the top or left end
  to 1 at the bottom or right end, over all displays together. `Emulator::enter(edge, along)` puts the cursor there
  before what comes after it, and `Capture::release_to(edge, along)` gives the cursor back there in place of where it
  crossed. After an entry, reaching the edge the pointer stands at is told again. (#44)
  **Breaking change.** `Event::Crossed(edge)` and `Event::Reached(edge)` are now `Event::Crossed { edge, along }` and
  `Event::Reached { edge, along }`: match them by field, and pass `along` on to `enter` or `release_to`, or ignore it
  with `..`.

- `input` on macOS logs the time from release to the first local motion and to the first motion away from the
  crossing, without logging coordinates. The `return_stroke` example checks a physical trackpad stroke on one
  Mac without a peer. (#42)
- `input`: a MacBook trackpad capture report in English and Korean (`docs/macbook-trackpad.md`). (#34)
- `input` streams a captured Mac's trackpad gestures as `Input::Gesture(Gesture)`. macOS posts system swipes and
  pinches, app zoom, rotation and smart zoom. Windows injects touch contacts for swipes, app zoom and rotation.
  Release cancels an open gesture.
  **Breaking change.** Add an `Input::Gesture(step)` arm to exhaustive matches on `Input`. Forward every step in order
  to `Emulator::put` and call `release_all` on disconnect. Allow for new variants of `Gesture`, `SystemMotion` and
  `Phase`. (#27)
- `input`: on Windows, capture and emulation follow the desktop that takes input whenever the process may open it. A
  process running as SYSTEM in the user's session, as a service starts one, now captures and puts in on the lock
  screen, the sign-in screen, Ctrl+Alt+Del and elevation prompts, and back. A capture still ends with `Released` when
  the desktop changes. Other processes behave as before. (#29)
- The homepage and documents in English and Korean at [jeopseon.xiyo.dev](https://jeopseon.xiyo.dev). (#25)
- `input`: why each capture ended is one line under the log target `jeopseon::input::capture`, at `info` (released by
  the app, stopped, the OS took the input). On macOS it also says how many motions the hold saw, how many put the cursor back, how
  many calls the system refused, and the farthest the cursor was found. The lines carry no key code and no position,
  so an app can show them and keep the rest of the module's lines quiet. (#30)
- `input`: `Capture::allow_private_cursor_hiding(bool)`, off by default. With `true`, on macOS, a capture also hides
  the cursor while the app is not in front, through the window server's private connection property
  `SetsCursorInBackground`, as Deskflow and lan-mouse do; Apple may change or take it away in any release, and then
  the cursor may stay in sight as before. Its two calls are looked up at run time, from `src/input/macos/sys.rs`, the
  only unsafe code of input on macOS. Elsewhere it changes nothing. (#33)
- `input`, a module behind the feature of its name: `Capture` takes this computer's mouse and keyboard when its pointer
  crosses a watched edge of the screen and sends what the user does over a channel until the app releases it;
  `Emulator` puts in another computer's as if a person used them here. On macOS and Windows; elsewhere
  `Error::Unsupported`. Bindings to OS APIs, Core Graphics (`core-graphics` 0.25, `objc2-core-graphics` 0.3) and
  Win32 (`windows-sys` 0.61), under a Rust implementation written here. Keys are USB HID usages (`Key`), with no
  modifier mask. Input put in is marked, so a capture tells it from a person's (`Event::Reached`, `Event::OwnInput`).
  The emulator never repeats a key by itself, posts the up of every key and button it holds on `release_all`, on drop,
  on a panic that unwinds and from a panic hook on another thread (`Releaser`), and drops what is out of bounds and
  what floods its queue but the ups. `Releaser::release_all` answers true once the emulator's thread has handled the
  release, or had ended, not once the OS has let each key go; false says only that this was not confirmed. Built with `panic = "abort"`, a panic on the emulator's own thread, and any end of the
  process without a drop, leave what it holds down: `docs/input.md` says case by case (#21). macOS
  asks for Accessibility and Input Monitoring (`input::permitted`, `input::ask`). Its Windows code calls Win32 from one
  file of unsafe code, `src/input/windows/sys.rs`. The macOS Dock tap uses `src/input/macos/sys.rs` (#27). `docs/input.md` has the design and
  how other programs do it. (#17)

### Changed

- **Rust 1.101 is the oldest that builds jeopseon, no longer 1.100.** The apps are on it, so what passes the check here is
  what they build. To move: `channel = "1.101.0"` in the `rust-toolchain.toml` of the app. (#58)

### Fixed

- `input::permitted(Permission::Accessibility)` on macOS says what the permission is now. It went on saying what it was
  when the process started, so an app did not hear of it being turned on, nor off: a tap that is left running then can
  stall the input of the whole Mac. It asks the system for an event tap and drops it, so ask once a second or so. Input
  Monitoring still says what it was at the start, which is what the process has until it starts again. (#54)
- `input` on macOS moves the cursor by every motion when several arrive together, as after a stall of the network. Each
  used to start from where the system still showed the cursor, so nearly all were lost and the cursor snapped back. A
  click right after a motion lands where the motion ended. (#50)
- `input` on macOS no longer moves the cursor a second time when it is already at the crossing on release. To
  avoid interrupting a continuous trackpad stroke, capture requests zero local input suppression just around
  each necessary cursor correction and restores the same source's interval afterwards. (#42)
- Windows draws the pointer put in on a computer with no mouse, on the sign-in screen too. Before, Windows counted no
  mouse there and drew none, so the pointer moved unseen. Emulation turns on MouseKeys when Windows counts no mouse,
  as Deskflow does, and leaves it on. (#36)
- `input`: `Releaser::release_all` on the emulator's own thread, as in a panic hook for a panic there, no longer waits
  for that thread, which is the one waiting: it returns false at once, and the thread posts the ups as it unwinds;
  with `panic = "abort"` it posts none. Before, it held the thread for all of its patience. (#19)
- `input` on macOS: a repeat of a modifier or of Caps Lock, which the Mac never repeats and Windows does, is left out
  rather than put in as another change of the flags. (#19)
- `input` on macOS: while captured, the cursor could move here with the mouse as the input went to the other computer,
  when the system joined mouse and cursor again or did not part them for a process not in front. A motion that finds
  the cursor away from where it crossed now parts them again and puts it back, and when the system will not hold it
  for 8 motions in a row the capture ends with `Event::Released`, so the app can give control back. However a capture
  ends, the cursor is given back once: a show only for a hide the system took, and on a panic that unwinds the
  capture's thread too. Hiding the cursor from a process not in front is still not done. (#23)
- `input` on macOS: a capture ended by itself within a second of ordinary mouse movement. Where the system does not
  part mouse and cursor, as for an app not in front, each motion moves the cursor by its own delta before it is put
  back, and a cursor found more than 2 points away on 8 motions in a row was taken for a hold that failed. Now a cursor
  that each motion moves and each warp puts back is held for as long as the capture lasts; a warp taken a few motions
  late is ridden out; and a cursor that runs farther than the motions explain is put back all the same. Where the
  cursor is here never ends a capture: dropping the other computer in the middle of what the user does is far worse
  than a hidden cursor drifting a few points. (#30, #37)

## [0.2.0] - 2026-12-11

### Added

- `discovery`: `Advertiser::start_on(&ServiceType, &Service, Addresses)` tells a service with the addresses of this host
  that `Addresses` picks, the ones the service waits on: `All`, what `Advertiser::start` tells; `Ipv4`, for a service
  that waits on `0.0.0.0`; or `Only(address)`, for one that waits on that address alone, told while the host has it.
  The choice is the service's own. `Only` an unspecified, multicast, broadcast or IPv6 link-local address is
  `Error::Invalid`. (#11)
- `discovery` on iOS, through the system's DNS-SD (`dns_sd`, which mDNSResponder answers), wrapping `astro-dnssd` 0.3,
  a binding: it needs the local network permission but not Apple's multicast entitlement. An app names its service
  types in `NSBonjourServices` and says why it uses the local network in `NSLocalNetworkUsageDescription`. What differs
  from the other platforms is in the module's documentation and the README: a refusal of the local network is told,
  only `Addresses::All` can be told, TXT pairs come sorted by key, and a service's changes are not followed while it is
  told. Windows, Linux and macOS stay on mdns-sd; on macOS, `--cfg jeopseon_dns_sd` takes the iOS way. (#14)
- `discovery`: `Error::Refused`, the system refused the app the local network, which `Advertiser::start` returns on
  iOS; and `Error::Unsupported`, what the app asked cannot be done on this platform, such as `Addresses::Ipv4` and
  `Addresses::Only` on iOS. (#14)

### Changed

- **`discovery`: `Found::addresses` is a `Vec<SocketAddr>`, no longer a `Vec<IpAddr>`.** Each address comes with the
  service's port, and an IPv6 link-local address, left out until now, comes with the interface it was heard on as its
  scope id, so it can be connected to as it is and a service that answers only on one is found. To move: connect to
  the addresses as they are (`TcpStream::connect(&found.addresses[..])` tries each in turn); where only the IP is
  wanted, `address.ip()` gives it, without the scope a link-local one needs; a `Found` written by hand takes
  `SocketAddr::from((ip, port))`. (#5)
- `discovery`: an `Advertiser` no longer tells this host's IPv6 link-local addresses. mdns-sd 0.22 tells each one on
  every interface, not only its own, and on another interface it reaches another host or none. Browsers reach the
  service on its other addresses. (#5)
- `discovery`: the advertisers and browsers of one process share one mDNS daemon, a thread and a set of sockets,
  instead of starting one each. What they tell and find, and when a goodbye is sent, are as before. A second browser
  of one type, or a second advertiser of one service, gets a daemon of its own, since mdns-sd keeps one of each per
  daemon. (#6)
- **`discovery`: `Event` is `#[non_exhaustive]`, and has `Event::Refused`: the system refused a browser the local
  network, so nothing is found until the user allows it; the browser keeps asking. Only on iOS, where discovery goes
  through the system's DNS-SD.** To move: give each `match` on an `Event` an arm for `Event::Refused`, such as one that
  tells the user the local network is off for the app, and a wildcard arm, `_ => {}`, for events still to come. (#14)

## [0.1.0] - 2026-12-11

### Added

- `discovery`, behind the feature of that name: service discovery over mDNS, wrapping `mdns-sd` 0.22, a Rust
  implementation of mDNS and DNS-SD. (#2)
  - `Advertiser::start(&ServiceType, &Service)` tells the network about a service (its instance name, port and TXT
    properties) with this host's addresses, until it is dropped; the drop sends a goodbye.
  - `Browser::start(&ServiceType)` finds the services of that type and sends `Event::Appeared`, `Event::Changed` and
    `Event::Gone` over a `std::sync::mpsc` channel, from a thread of its own.
  - `ServiceType`, `InstanceName` and `Txt` keep the rules of DNS-SD. A record heard that breaks them, has port 0 or
    has no address to connect to is dropped.

[Unreleased]: https://github.com/bunny-holes/jeopseon/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/bunny-holes/jeopseon/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/bunny-holes/jeopseon/releases/tag/v0.1.0

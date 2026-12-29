# Changelog

Every release of jeopseon, newest first, with one tag each, `vX.Y.Z`. The form is
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions are
[Semantic Versioning](https://semver.org/spec/v2.0.0.html): before 1.0, a minor release may break what an app wrote, and
says so here with how to move.

## [Unreleased]

### Added

- `jeopseon-cvss` reads CVSS 2.0, 3.0, 3.1 and 4.0 vectors and reports a score and severity. (#69)
- `jeopseon-ahead`, a crate of the family: work that asks somebody far away one thing after another goes on with what each answer was the last
  time while the answer is on its way (`Ahead`), and nothing comes of it before every answer is there and is the same
  (`Ahead::begins_anew`, `Ahead::settle`). The questions take one round trip together.
- `jeopseon-cron`, a crate of the family: lines of cron as Ruby programs read them, with the syntax of the gem fugit 1.11.2 (`Line::read`), and when a line is due
  next in its time zone (`Line::after`, `Line::is_due`). Its licence is `(MIT OR Apache-2.0) AND MIT`.
- `jeopseon-diff`, a crate of the family: the lines of a unified diff, each with its numbers in the old and in the new text (`lines`), or
  the two texts beside each other (`beside`), and how many it adds and removes (`counts`).
- `jeopseon-ansi`, a crate of the family: what a terminal shows of a text that was written to one, as spans with their colors (`line`).
- `jeopseon-otp`, a crate of the family: the codes an authenticator app shows, time-based one-time passwords of RFC 6238
  (`Secret::code`, `Secret::takes`), and what a new one takes: the secret to type (`to_base32`) and the address that tells an app of it
  (`address`).
- `jeopseon-webauthn`, a crate of the family: what a server checks of a security key or a passkey, when it is made (`Site::made`) and when somebody
  signs in with it (`Site::used`), as WebAuthn Level 3 has it, for keys that sign with ES256, PS256 or RS256 and whose maker nobody asks for.
- `jeopseon-photo`, a crate of the family: takes out of a JPEG or a TIFF what the camera and other programs wrote into it (`strip`), and leaves which
  way is up, how large it is and how many dots there are to an inch. The picture itself is copied byte by byte.
- `jeopseon-qr`, a crate of the family: a text as a QR code (`Code::of`), and its picture as one path of SVG (`path`). It wraps
  `qrcodegen`.
- `jeopseon-openpgp`, a crate of the family: what an OpenPGP public key says of itself, read from the text `gpg --armor --export` writes
  (`read`): id, fingerprint, names, subkeys, when it ends and what was withdrawn. It checks no signature. Its licence is
  `(MIT OR Apache-2.0) AND MIT`.
- `jeopseon-lanes`, a crate of the family: the nodes of a graph in lanes, one row for each that is drawn by itself
  (`rows`), in `WIDEST` lanes at most.
- `jeopseon-uri`, a crate of the family: URLs as Ruby programs read and write them. `Uri` has `parse`, `join`, `normalize` with
  Punycode and a few parts of the gem Addressable 2.9.0, `encode` and `unescape` are Addressable's too, and `reparse` is Ruby's
  own `URI.parse` and `to_s`. Its licence is `(MIT OR Apache-2.0) AND Apache-2.0 AND BSD-2-Clause`.
- `jeopseon-emoji`, a crate of the family: `Emoji::named` and `Emoji::of` find an emoji by its name or by itself in the
  index of the gem tanuki_emoji 0.13.0, and `find` finds emoji in a text as unicode-emoji 4.0.4 does. Its licence is
  `(MIT OR Apache-2.0) AND MIT AND Unicode-3.0`.
- `jeopseon-highlight`, a crate of the family: cuts code into tokens to color as the gem Rouge 5.1.0 does
  (`Language::named`, `Language::lex`), with the CSS classes of Rouge and Pygments and a moment to stop at. Rouge's
  lexers are data in it, run in Rust. Its licence is `(MIT OR Apache-2.0) AND MIT AND BSD-2-Clause`.
- `jeopseon-charset`, a crate of the family: tells binary from text and guesses the encoding of text as the gem
  CharlockHolmes 0.7.9 does with ICU 78.3 (`detect`, `guesses`, `is_binary`). ICU's detector is ported here, with no
  dependency. Its licence is `(MIT OR Apache-2.0) AND MIT AND Unicode-3.0 AND ICU`.
- `jeopseon-yaml`, the first crate of the family beside `jeopseon`: YAML 1.1 as Ruby reads and writes it. `read` gives
  what `YAML.safe_load` of Psych 5.1.2 makes of a text, with symbols and the tags the app allows (`Options::tag`),
  and refuses what Psych refuses in its words, with the line and column as data (`Error::Syntax`); `write` gives what
  `to_yaml` writes, of a mapping with a tag too. `Options::dates_as_text` has a date be the text it is.
  `Options::max_size` (64 MiB) and `Options::max_depth` (128 at most) bound what a text grows to, with aliases counted
  each time. It is not a reader of YAML 1.2. It wraps `libyaml-safer` 0.3, with Psych's rules and libyaml's emitter
  ported here. Its licence is `(MIT OR Apache-2.0) AND MIT`. New libraries come as crates of their own in this
  workspace; `discovery` and `input` stay in `jeopseon` for now.
- `input`: `Emulator::take_refused()` returns the kinds of input the OS refused since it was last taken (`Refused`,
  with `Kind`: `Motion`, `Button`, `Key`, `Wheel`, `Scroll` or `Gesture`, and `Input::kind`). A cursor the OS would not
  move in with `enter` counts as `Motion`. It carries no value of the input, so an app may log it where it keeps the
  module's own lines quiet. (#40)
- `jeopseon-network`: `tailscale::Watcher` says how the Tailscale on this computer is: `Status::On`, with the addresses
  other computers of its network reach this one at, `Off` or `NotInstalled`. It tells how it is at the start and then
  each change. It goes by the addresses of this computer's own interfaces, so neither Tailscale's command nor its local
  API is asked, and the addresses are not logged. On macOS and Windows; elsewhere `Error::Unsupported`. (#66)
- `jeopseon-network`, a crate of its own in this workspace: `Watcher` says which network this computer is on, by the
  router of the physical link it goes out by, and when that changes. `Event::Left` tells a change at once, and
  `Event::Settled` the network once it lasts, or none. A VPN that takes the default route does not hide the router, and
  no permission is needed. On macOS and Windows; elsewhere `Error::Unsupported`. A router's hardware address can place
  a home on a map: it is never logged, `Debug` hides it, and an app keeps a keyed hash at most. New libraries come as
  crates of their own; the modules stay in `jeopseon`. (#52)
- `remote_desktop` checks whether this computer accepts Remote Desktop connections and enables them on Windows
  with Network Level Authentication. Repairs preserve existing local and policy allowances and roll back changes
  that opened access on failure. Both calls return `State::Unsupported` on other platforms and Windows Home. (#46)

- `input`: `Emulator::start_without_secure_desktop` leaves the secure desktop of Windows to the person at the computer:
  the lock screen, the sign-in screen, Ctrl+Alt+Del and elevation prompts. It puts in only the up of what was down when
  one of them came. `Emulator::start` goes there as before, in a process running as SYSTEM. (#60)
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
  pinches, app zoom, rotation and smart zoom. Windows puts each in by what it means, as keys and the wheel (#40).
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

- **Breaking change.** `input` on Windows: a trackpad gesture no longer goes in as synthetic touch contacts, which a
  program cannot make a touchpad of and which Windows takes for its gestures only where touch gestures are turned on.
  Each goes in as the keys and the wheel that do what a Windows precision touchpad does for the same intent: a swipe
  between Spaces as Win+Ctrl+Right or Left, Mission Control as Win+Tab for Task View and down again as Escape, show
  desktop as Win+D, Launchpad as the Windows key, a pinch as Ctrl held and the wheel at the pointer, a notch for each
  tenth. A swipe acts once the fingers lift, when it went half a transition counting its flick. Rotation, smart zoom
  and App Exposé now do nothing on Windows. How to move: nothing changes in an app's code; the touch gestures
  setting on Windows is no longer needed, and a Windows app that zoomed or rotated by touch now zooms by Ctrl and the
  wheel and does not rotate. `docs/input.md`, "Trackpad gestures", says why each maps as it does. (#40)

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

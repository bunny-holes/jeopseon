# jeopseon

접선 (*jeopseon*, "tangent": the line that touches a curve at one point): the mechanisms the adapters of several apps
share, beside each app's core.

An app built as ports and adapters keeps its ports, the traits that say what it needs, in its core, in its own words.
The adapters behind those ports do the work with the world: find services nearby, keep a file of settings, keep a
secret in the OS's keychain. Several apps need the same mechanisms; jeopseon holds them once. An app uses a jeopseon
module inside its own adapter, and jeopseon never sees the app's ports. [Burrow](https://github.com/bunny-holes/burrow)
is to be its first user. Its companion for the look is [saseon](https://github.com/bunny-holes/saseon).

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

Modules come one at a time, each when an app uses it. A layer that starts and stops several modules as one, NestJS's
module assembly, comes when two modules need it.

## Modules

| Module      | Feature     | Wraps                                           | What it does                                                                                                                                        |
| ----------- | ----------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `discovery` | `discovery` | `mdns-sd`, a Rust implementation of mDNS and DNS-SD; on iOS, `astro-dnssd`, a binding to the system's DNS-SD | `Advertiser` tells the network about a service, on all of the host's addresses or the ones it waits on, until it is dropped; `Browser` finds the services of one type and sends appeared, changed and gone events over a channel |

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

## Use

An app pins a tag and turns on the modules it uses:

```toml
[dependencies]
jeopseon = { git = "https://github.com/bunny-holes/jeopseon", tag = "v0.2.0", features = ["discovery"] }
```

Modules are used by their full path, such as `jeopseon::discovery::Browser`; there is no prelude. Each module's
documentation has an example.

## Check

`scripts/check.sh`: rustfmt, clippy with warnings as errors on every feature, the tests (cargo-nextest), the doc tests,
cargo-deny. On a Mac it also checks discovery's iOS way: clippy for `aarch64-apple-ios`, and clippy and the tests with
`--cfg jeopseon_dns_sd`, in `target/dns-sd`.

A test that needs a real network or OS is ignored there; `cargo nextest run --all-features --run-ignored only` runs
those on a machine that has one, and on a Mac, with `RUSTFLAGS="--cfg jeopseon_dns_sd"` and `--target-dir
target/dns-sd`, the iOS way. In an iOS simulator: `cargo test --all-features --target aarch64-apple-ios-sim --no-run`
builds the tests (`rustup target add aarch64-apple-ios-sim` first), and `xcrun simctl spawn booted <test binary>
--ignored` runs one.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`). `REUSE.toml` records every file.

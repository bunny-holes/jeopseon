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
| `discovery` | `discovery` | `mdns-sd`, a Rust implementation of mDNS and DNS-SD | `Advertiser` tells the network about a service, on all of the host's addresses or the ones it waits on, until it is dropped; `Browser` finds the services of one type and sends appeared, changed and gone events over a channel |

The candidates for the next modules are in the [roadmap](https://github.com/bunny-holes/jeopseon/issues/1).

## Use

An app pins a tag and turns on the modules it uses:

```toml
[dependencies]
jeopseon = { git = "https://github.com/bunny-holes/jeopseon", tag = "v0.1.0", features = ["discovery"] }
```

Modules are used by their full path, such as `jeopseon::discovery::Browser`; there is no prelude. Each module's
documentation has an example.

## Check

`scripts/check.sh`: rustfmt, clippy with warnings as errors on every feature, the tests (cargo-nextest), the doc tests,
cargo-deny. A test that needs a real network or OS is ignored there; `cargo nextest run --all-features --run-ignored
only` runs those on a machine that has one.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`). `REUSE.toml` records every file.

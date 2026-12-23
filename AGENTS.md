# jeopseon

The mechanisms the adapters of several apps share, beside each app's core. Burrow (bunny-holes/burrow) is to be its
first user; saseon (bunny-holes/saseon) is the companion for the look, and these rules follow saseon's.

- Hexagonal: a port (trait) belongs to each app's core, in that app's words. jeopseon has no ports and never names an
  app's types; an app uses a module inside the adapter behind its own port.
- Nothing here knows what an app is about: no business words in names, fields, types, documents or default values.
  This repository is public, and so are its issues and pull requests: write "the apps" for the apps that use it, and
  never name or describe an app that is not public.
- The strategy, in two steps. Now: each module wraps one proven crate, the way NestJS puts modules together, so an app
  picks the modules it needs and gets them ready to use. Next: a module moves to a real Rust implementation of its
  mechanism, one found or, when there is none, one written here.
- A module's documentation names the crate it wraps and says whether it is a Rust implementation or a binding to an OS
  or C library. A binding also says what could replace it: a Rust implementation to move to, or that it would be
  written here.
- The public API is jeopseon's own types, so the crate under a module can change without the apps changing. A type of
  the wrapped crate never appears in a public signature; when one seems to have to, ask the owner first.
- Every module keeps one contract (README, "How it is built"): one `#[non_exhaustive]` `Error` per module that tells a
  wrong value from a failed mechanism and holds no wrapped type; no async runtime, its own thread and a
  `std::sync::mpsc` channel when it waits; logs through `tracing`, never printed; starting returns a handle and
  dropping it stops and cleans up; what comes from the network or a file is a claim, checked for length and characters,
  and dropped when it fails.
- jeopseon is a family of crates in one workspace, as saseon is. A new library is a crate of its own, `jeopseon-<name>`,
  in a folder at the top: its own `Cargo.toml` with only its own dependencies, `README.md`, `src/`, `tests/` and
  `license` field, and no umbrella crate over them. What these rules say of a module holds for each crate, and a feature
  is only for a part of one crate. The package `jeopseon` at the root still has the modules `discovery` and `input`,
  which are to become `jeopseon-mdns` and `jeopseon-input`.
- In the package `jeopseon`: one module, one Cargo feature of the same name, none on by default. A module's
  dependencies are optional and turned on by its feature.
- No code for a later need: a module comes when an app uses it. The layer that starts and stops several modules as one
  comes when two modules need it.
- Every public item is documented (`missing_docs`). Smallest visibility that works.
- Clean code as in Burrow's `AGENTS.md`: no `unwrap` outside tests, `expect("…")` says why it cannot fail, silence a
  lint only with `#[expect(lint, reason = "…")]`. No unsafe code (`unsafe_code = "deny"`) but OS FFI with no safe
  binding, and that only in one `sys.rs` per OS, which says so with `#![expect(unsafe_code, reason = "…")]`: a
  `// SAFETY:` comment on each unsafe block, and no type of the binding in a public signature. Anywhere else it is
  forbidden.
- Tests: the pure parts (checking claims, turning the wrapped crate's events into jeopseon's) are plain `#[test]`s. A
  contract test that needs a real network or OS is `#[ignore = "…"]`, and a pull request that touches its module says
  where `cargo nextest run --all-features --run-ignored only` ran and what it gave.
- MIT OR Apache-2.0. Never copy GPL code here, Burrow's included (GPL-3.0-or-later): an app is read only to learn what
  it needs. A licence id new to `deny.toml` is a decision for the owner. Ported code names its origin and
  licence at the head of the file, in the crate's `license` field, in `REUSE.toml` and in a `LICENSE-<ORIGIN>` beside
  the crate's `Cargo.toml`.
- `site/` is the homepage and documents at jeopseon.xiyo.dev, built with SvelteKit, Tailwind and Skeleton on
  vite-plus. It uses saseon's tokens for every colour. It reads the sources at build time, stops on a name it
  cannot find and sends no script. Put page and component text in both Paraglide message files. Keep translations
  beside the sources (`README.ko.md`, `docs/ko/`), with the English heading in a comment on each translated heading.
  Change both in the same pull request. The changelog stays in English. `scripts/site.sh deploy` builds and sends it.
- A change is done when `scripts/check.sh` passes. It starts from an issue and reaches `main` through a pull request,
  never pushed to `main` itself. What an app sees is written in `CHANGELOG.md` under Unreleased in the same pull
  request: a break says so in bold, with how to move.
- A release is a commit that moves Unreleased under the version and the date in `CHANGELOG.md` and sets the version in
  `Cargo.toml` (of the package and of `[workspace.package]`) and the README. It reaches `main` through a pull request
  like any change; the tag `vX.Y.Z` is made on `main` once that is merged. An app follows `main` or pins a tag; its lock keeps the commit either way. So `main`
  is always ready for an app to take.

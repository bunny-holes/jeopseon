# jeopseon-tasks

The tasks of an app's `cargo xtask`: the same words in every repository, and build output that stays warm and small. A
crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use std::process::ExitCode;

use jeopseon_tasks::Tasks;

fn main() -> ExitCode {
    Tasks::new("The app's developer commands.")
        .always(&["--features", "app/frame-times"])
        .also_for(&["x86_64-pc-windows-msvc"], &["app"])
        .limit(12 << 30)
        .task("dev", "[--release]", "Builds the app and opens it.", |tasks, _words| {
            tasks.build(&["-p", "app"])?;
            tasks.program("open", &["target/debug/App.app"])?;
            Ok(())
        })
        .main()
}
```

with the alias in `.cargo/config.toml` that makes it `cargo xtask`, and in `Cargo.toml` a profile that keeps the tasks apart
from what they build, so that a task starts while another cargo compiles:

```toml
[alias]
xtask = "run --quiet --locked --profile xtask --package xtask --"

[profile.xtask]
inherits = "dev"
debug = false
incremental = false
```

The crate's documentation has the development profile that goes with it.

| Word | What it does |
| --- | --- |
| `check [-p <crate>]...` | Clippy on the code and its tests, warnings as errors |
| `test [-p <crate>]... [-- <filter>...]` | The tests, through nextest |
| `verify` | The one check before a commit: formatting, cargo-deny, `check` here and for the other targets, `test`, the examples in the documentation, and what the repository adds |
| `clean` | Deletes everything cargo built. What the app keeps in its target folder stays |

A repository adds words of its own, and one with a shared name takes its place, in `verify` too. `dev`, `dist`, `site`,
`preview` and `compare` mean the same wherever they are.

- **Nothing old stays.** Cargo never deletes what it built for an earlier dependency, feature set, profile or toolchain.
  After a task has succeeded, the units and incremental folders go that no task's latest run used. What is in use stays,
  so nothing is compiled again because of it. Cargo's build lock is held meanwhile, and while another cargo compiles
  everything stays as it is; the next sweep makes up for it. A test that runs keeps its program. When a repository changes
  the words that a task passes to cargo, what the old ones used stays until others have run three days later or the limit
  needs the room; `cargo xtask clean` takes it at once, and everything else with it.
- **Nothing is built twice in silence.** Two tasks that ask for the same crate with other features, or another profile,
  each compile it and all that depends on it. That is named after the task, with the reason. `-p` never makes builds of
  its own.
- **Only build output goes.** Finished programs, documents and any file an app keeps in its target folder stay.

`Builds` does the same for a program that starts cargo itself.

It is a Rust implementation written here, over the command lines of cargo and nextest. It knows the build directory as
cargo 1.100 lays it out; with a cargo that lays it out otherwise nothing is found and nothing is removed.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

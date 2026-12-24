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

| Word | What it does |
| --- | --- |
| `check [-p <crate>]...` | Clippy on the code and its tests, warnings as errors |
| `test [-p <crate>]... [-- <filter>...]` | The tests, through nextest |
| `verify` | The one check before a commit: formatting, cargo-deny, `check` here and for the other targets, `test`, the examples in the documentation, and what the repository adds |
| `clean` | Deletes the build output, all of it |

A repository adds words of its own, and one with a shared name takes its place, in `verify` too. `dev`, `dist`, `site`,
`preview` and `compare` mean the same wherever they are.

- **Nothing old stays.** Cargo never deletes what it built for an earlier dependency, feature set, profile or toolchain.
  After a task has succeeded, the units and incremental folders go that no task's latest run used. What is in use stays,
  so nothing is compiled again because of it. Cargo's build lock is held meanwhile, and when another cargo is at work
  everything stays as it is.
- **Nothing is built twice in silence.** Two tasks that ask for the same crate with other features, or another profile,
  each compile it and all that depends on it. That is named after the task, with the reason. `test -p` picks targets and
  tests, and builds them with the features of the whole workspace.
- **Only build output goes.** Finished programs, documents and any file an app keeps in its target folder stay.

`Builds` does the same for a program that starts cargo itself.

It is a Rust implementation written here, over the command lines of cargo and nextest. It knows the build directory as
cargo 1.100 lays it out; with a cargo that lays it out otherwise nothing is found and nothing is removed.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

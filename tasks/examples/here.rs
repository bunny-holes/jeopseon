//! The shared tasks and nothing else, for the workspace it is started in: `cargo xtask` before a repository has one.

use std::process::ExitCode;

use jeopseon_tasks::Tasks;

fn main() -> ExitCode {
    Tasks::new("The shared tasks, for the workspace this is started in.").main()
}

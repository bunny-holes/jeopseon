//! jeopseon's own tasks, on the crate of the family that the apps have theirs from.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use jeopseon_tasks::{Outcome, Tasks};

fn main() -> ExitCode {
    // Clippy reads code for another system from anywhere, but only a Mac has what iOS code is linked to.
    let others: &[&str] = if cfg!(target_os = "macos") {
        &["x86_64-pc-windows-msvc", "aarch64-apple-ios"]
    } else {
        &["x86_64-pc-windows-msvc"]
    };
    Tasks::new("jeopseon's developer commands.")
        .always(&["--all-features"])
        .also_for(
            others,
            &["jeopseon", "jeopseon-network", "jeopseon-programs", "jeopseon-tasks"],
        )
        .limit(8 << 30)
        .task(
            "site",
            "[--deploy]",
            "Checks both languages of the homepage and builds them into target/site. --deploy sends them.",
            site,
        )
        .verified_by("the site's messages, types, formatting and lint", check_site)
        .main()
}

fn check_site(tasks: &Tasks) -> Outcome {
    tasks.program("pnpm", &["--dir", "site", "install", "--frozen-lockfile"])?;
    tasks.program("pnpm", &["--dir", "site", "check"])?;
    Ok(())
}

/// Adapted from bunny-holes/saseon, scripts/site.sh.
fn site(tasks: &Tasks, words: &[&str]) -> Outcome {
    let deploy = match words {
        [] => false,
        ["--deploy"] => true,
        _ => return Err("usage: cargo xtask site [--deploy]".into()),
    };
    check_site(tasks)?;
    tasks.program("pnpm", &["--dir", "site", "build"])?;

    let site = Path::new("target/site");
    if site.exists() {
        fs::remove_dir_all(site)?;
    }
    fs::create_dir_all("target")?;
    copy(Path::new("site/build"), site)?;
    for font in [
        "@fontsource/chakra-petch",
        "@fontsource-variable/inter-tight",
        "@fontsource-variable/jetbrains-mono",
    ] {
        let name = font.rsplit('/').next().unwrap_or(font);
        fs::copy(
            Path::new("site/node_modules").join(font).join("LICENSE"),
            site.join(format!("{name}-LICENSE.txt")),
        )?;
    }
    if deploy {
        tasks.program("vpx", &["wrangler@4", "deploy"])?;
    }
    Ok(())
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let place = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &place)?;
        } else {
            fs::copy(entry.path(), place)?;
        }
    }
    Ok(())
}

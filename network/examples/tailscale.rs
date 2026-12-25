//! Says what the watch of Tailscale tells, to try it for real: `cargo run -p jeopseon-network --example tailscale`, then
//! turn Tailscale on and off. The addresses are counted, and not shown.

use std::io::{self, Write};
use std::time::Instant;

use jeopseon_network::tailscale::{Status, Watcher};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = io::stdout();
    let start = Instant::now();
    let (_watcher, statuses) = Watcher::start()?;
    for status in statuses {
        let told = match status {
            Status::On(addresses) => format!("on, at {} addresses", addresses.iter().count()),
            Status::Off => "off".to_owned(),
            Status::NotInstalled => "not on this computer".to_owned(),
        };
        writeln!(out, "{:8.2} s  {told}", start.elapsed().as_secs_f64())?;
    }
    Ok(())
}

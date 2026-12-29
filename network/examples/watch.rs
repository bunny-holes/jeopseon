//! Says what the watch tells, to try a real change of network: `cargo run -p jeopseon-network --example watch`, then
//! switch Wi-Fi, pull the cable or turn a VPN on. Networks are numbered as they come, so none is shown.

use std::io::{self, Write};
use std::time::Instant;

use jeopseon_network::{Event, Router, Watcher};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = io::stdout();
    let start = Instant::now();
    let mut met: Vec<Router> = Vec::new();
    let (_watcher, events) = Watcher::start()?;
    for event in events {
        let told = match event {
            Event::Left => "left, and on the way".to_owned(),
            Event::Settled(None) => "on no network with a router".to_owned(),
            Event::Settled(Some(router)) => {
                let known = met.iter().position(|&known| known == router);
                let number = known.unwrap_or_else(|| {
                    met.push(router);
                    met.len() - 1
                });
                format!("on network {}", number + 1)
            }
            _ => continue,
        };
        writeln!(out, "{:8.2} s  {told}", start.elapsed().as_secs_f64())?;
    }
    Ok(())
}

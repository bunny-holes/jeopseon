//! The way through [`mdns-sd`](https://crates.io/crates/mdns-sd), a Rust implementation of mDNS and DNS-SD, on every
//! target but iOS.

mod advertiser;
mod browser;
mod daemon;

pub use advertiser::Advertiser;
pub use browser::Browser;

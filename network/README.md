# jeopseon-network

Which network this computer is on, by the router it goes out by, and when that changes. On macOS and Windows, with no
permission. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_network::{Event, Watcher};

let (watcher, events) = Watcher::start()?;
for event in events {
    match event {
        Event::Settled(Some(router)) => println!("behind the router at {}", router.address()),
        Event::Settled(None) => println!("on no network with a router"),
        Event::Left => println!("on the way to another network"),
        _ => {}
    }
}
```

- It is the router of the physical link. A VPN or an overlay network that takes the default route does not hide it.
- The first event says which network this is now. A change is told as `Left` at once, and as `Settled` once it lasts:
  half a second for a new router, five seconds for none.
- A network without a router, such as a cable between two computers, or one with IPv6 alone, cannot be told from none.
- A router is no proof of who is on the network.

**The hardware address of a router can place a home on a map.** The crate never logs a router and `Debug` hides it. An
app that has to know a network again keeps a hash made with a key of its own (HMAC), never the address.

`tailscale::Watcher` says how the Tailscale on this computer is, and tells each change: on, with the addresses other
computers of its network reach this one at, off, or not installed. It goes by the addresses of this computer's own
interfaces, and asks neither Tailscale's command nor its local API.

```rust
use jeopseon_network::tailscale::{Status, Watcher};

let (watcher, statuses) = Watcher::start()?;
for status in statuses {
    match status {
        Status::On(addresses) => println!("on, at {} addresses", addresses.iter().count()),
        Status::Off => println!("on this computer, and off"),
        Status::NotInstalled => println!("not on this computer"),
    }
}
```

It is a Rust implementation written here, on bindings to the OS: `system-configuration` and `core-foundation` on macOS,
`windows-sys` on Windows. Other systems get `Error::Unsupported`. The crate's documentation says what each asks the OS.

`cargo run -p jeopseon-network --example watch` says what is told while you change networks, and `--example tailscale`
while you turn Tailscale on and off. The tests that read this computer's own network are ignored: `cargo nextest run
-p jeopseon-network --run-ignored only` runs them.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

//! Which network this computer is on, by the router it goes out by, and when that changes.
//!
//! [`Watcher`] watches until it is dropped, and sends [`Event`]s over a `std::sync::mpsc` channel from a thread of its
//! own. No async runtime is needed.
//!
//! [`tailscale`] does the same for the Tailscale on this computer: whether it is on, and this computer's addresses on it.
//!
//! ```no_run
//! use jeopseon_network::{Event, Watcher};
//!
//! let (watcher, events) = Watcher::start()?;
//! for event in events {
//!     match event {
//!         Event::Settled(Some(router)) => println!("behind the router at {}", router.address()),
//!         Event::Settled(None) => println!("on no network with a router"),
//!         Event::Left => println!("on the way to another network"),
//!         _ => {}
//!     }
//! }
//! # drop(watcher);
//! # Ok::<(), jeopseon_network::Error>(())
//! ```
//!
//! # What a network is known by
//!
//! By its [`Router`]: the address the computers on the network know it by, and its hardware address. Reading them takes
//! no permission, while a Wi-Fi network's name takes the location permission on macOS and on Windows 11 24H2, and a
//! cable has none.
//!
//! - It is the router of the physical link this computer goes out by. A VPN or an overlay network that takes the
//!   default route does not hide it.
//! - A router is no proof. Any computer on a network can answer for another, so an app never takes the network for who
//!   is on it.
//! - The same router can stand on two networks with an address on each: these are two networks here. A mobile hotspot
//!   may answer with other addresses each time it is turned on, and then it is a new network each time.
//! - A network without a router, such as a cable between two computers, or one with IPv6 alone, has nothing to be known
//!   by: it is told as `Settled(None)`, as no network is.
//!
//! # What is told, and when
//!
//! Going from one network to another takes many steps, and only what lasts is told. The first event says which network
//! this computer is on at the start: at once when it has a router. When the router is another one, or none for half a
//! second, [`Event::Left`] says so. [`Event::Settled`] follows once the new router has been the one for half a second,
//! or once none was found for five.
//!
//! # The hardware address of a router can place a home on a map
//!
//! Public databases list where Wi-Fi routers were seen. So this crate never logs a router, and `Debug` shows nothing of
//! it. An app is not to log it, send it or keep it either. To know a network again, keep a hash of it made with a key
//! of the app's own (HMAC): without a key the few bytes are soon guessed.
//!
//! # On each platform
//!
//! | | macOS | Windows | Linux, iOS and the rest |
//! | --- | --- | --- | --- |
//! | Binds | System Configuration: `system-configuration`, `core-foundation` | IP Helper: `windows-sys` | [`Error::Unsupported`] |
//! | The router | The system's own answer to ARP, from its dynamic store | The default routes, and ARP | |
//! | The physical link | Only one whose router answered ARP, which none of a VPN does | A hardware interface with a default route, else any other | |
//! | Of several links | The primary one, else the first in the user's service order | The lowest metric whose router answers | |
//! | Word of a change | The store's notifications | `NotifyRouteChange2` and `NotifyIpInterfaceChange` | |
//! | Tailscale's addresses | The store's addresses of every interface | `GetUnicastIpAddressTable`, and `NotifyUnicastIpAddressChange` | |
//!
//! When to tell what is a Rust implementation written here; the crates under it bind to the OS. `netdev`, which finds
//! gateways on many systems, starts from the default route, which a VPN may have taken, and tells no changes. No type
//! of a binding is in this crate's API. On Windows, a safe Rust binding to the same calls, found or written here, could
//! take the place of the unsafe code in `src/windows/sys.rs`.

#[cfg(any(target_os = "macos", windows, test))]
mod settling;
#[cfg(any(target_os = "macos", windows, test))]
mod watch;
#[cfg(any(windows, test))]
mod ways;

mod router;
pub mod tailscale;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(target_os = "macos", windows)))]
use unsupported as platform;
#[cfg(windows)]
use windows as platform;

use std::fmt;
use std::sync::mpsc::{self, Receiver};

pub use router::Router;

/// What a [`Watcher`] tells.
///
/// More kinds of event may come, so a `match` on one has an arm for the rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Event {
    /// This computer is no longer on the network told last, and which one it is on now is not known yet. `Settled`
    /// follows, with the same network again when it was only away.
    Left,
    /// This computer is on the network of this router. `None`: on no network, or on one with no router to know it by.
    Settled(Option<Router>),
}

/// What can go wrong.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The network is told on macOS and Windows only.
    #[error("the network is told on macOS and Windows only")]
    Unsupported,
    /// The system would not tell of the network. Says what it reported.
    #[error("the network cannot be watched: {0}")]
    Failed(String),
}

/// Watches which network this computer is on until it is dropped, and sends what it finds over the channel
/// [`Watcher::start`] returns.
///
/// Dropping it ends the watch and closes the channel. On Windows a router may be waited for just then, for a few
/// seconds at most: one more event can come before the channel closes.
#[must_use = "dropping the watcher ends the watch"]
pub struct Watcher {
    _notices: platform::Notices,
}

impl Watcher {
    /// Starts watching. The first event says which network this computer is on now, and each later one is a change.
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] on a system other than macOS and Windows, and [`Error::Failed`] when the system would not
    /// tell of its changes or a thread would not start.
    pub fn start() -> Result<(Self, Receiver<Event>), Error> {
        let (events, told) = mpsc::channel();
        let notices = platform::watch(events)?;
        tracing::debug!("watching which network this computer is on");
        Ok((Self { _notices: notices }, told))
    }
}

impl fmt::Debug for Watcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watcher_can_be_handed_to_another_thread() {
        fn is_send<T: Send>() {}
        is_send::<Watcher>();
    }

    #[test]
    fn what_is_told_shows_nothing_of_the_router() {
        let router = Router::from_claim([192, 0, 2, 1].into(), &[2, 0, 0x5e, 0x10, 0x20, 0x30]);

        assert_eq!(
            format!("{:?}", Event::Settled(router)),
            "Settled(Some(Router(..)))"
        );
    }
}

//! The Tailscale already on this computer: whether it is on, and the addresses other computers of its network reach this
//! one at.
//!
//! [`Watcher`] tells how it is at the start and then at each change, until it is dropped, over a `std::sync::mpsc`
//! channel from a thread of its own.
//!
//! ```no_run
//! use jeopseon_network::tailscale::{Status, Watcher};
//!
//! let (watcher, statuses) = Watcher::start()?;
//! for status in statuses {
//!     match status {
//!         Status::On(addresses) => println!("on, at {} addresses", addresses.iter().count()),
//!         Status::Off => println!("on this computer, and off"),
//!         Status::NotInstalled => println!("not on this computer"),
//!     }
//! }
//! # drop(watcher);
//! # Ok::<(), jeopseon_network::Error>(())
//! ```
//!
//! # How it is known
//!
//! By the addresses of this computer's own interfaces. Neither Tailscale's command nor its local API is asked, and
//! nothing is sent.
//!
//! - An address in `fd7a:115c:a1e0::/48` is one Tailscale handed out: the range is its own. The interface that has it is
//!   Tailscale's, and so is an IPv4 address of `100.64.0.0/10` on it.
//! - `100.64.0.0/10` alone says little. Internet providers hand it out behind their own NAT, and other overlay networks
//!   use it too. So on a network that leaves IPv6 out, it counts only on an interface that is no hardware, on a computer
//!   that has Tailscale.
//! - Whether Tailscale is on this computer is whether its program is where its installers put it. One that is somewhere
//!   else is told as [`Status::NotInstalled`] while it is off, and as [`Status::On`] once it is on.
//!
//! Tailscale names both ranges itself: [the IPv4 one](https://tailscale.com/docs/concepts/tailscale-ip-addresses) and
//! [the IPv6 one](https://tailscale.com/docs/concepts/ip-and-dns-addresses).
//!
//! An address says which computer this is on its owner's Tailscale network, so this crate does not log it.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::{self, Receiver};

use crate::{Error, platform};

/// How the Tailscale on this computer is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// It is on, and other computers of its network reach this one at these addresses, as far as that network allows.
    On(Addresses),
    /// It is on this computer, and off or signed out.
    Off,
    /// It is not on this computer.
    NotInstalled,
}

/// The addresses of one computer on a Tailscale network: one of each family, or only one when the network leaves the
/// other family out.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Addresses {
    ipv4: Option<Ipv4Addr>,
    ipv6: Option<Ipv6Addr>,
}

impl Addresses {
    /// The IPv4 address, in `100.64.0.0/10`.
    #[must_use]
    pub fn ipv4(&self) -> Option<Ipv4Addr> {
        self.ipv4
    }

    /// The IPv6 address, in `fd7a:115c:a1e0::/48`.
    #[must_use]
    pub fn ipv6(&self) -> Option<Ipv6Addr> {
        self.ipv6
    }

    /// The addresses there are, IPv4 first. At least one.
    pub fn iter(&self) -> impl Iterator<Item = IpAddr> + use<> {
        let ipv4 = self.ipv4.map(IpAddr::V4);
        ipv4.into_iter().chain(self.ipv6.map(IpAddr::V6))
    }
}

/// Watches the Tailscale on this computer until it is dropped, and sends how it is over the channel [`Watcher::start`]
/// returns.
///
/// Dropping it ends the watch and closes the channel.
#[must_use = "dropping the watcher ends the watch"]
pub struct Watcher {
    _notices: platform::Notices,
}

impl Watcher {
    /// Starts watching. The first status says how it is now, and each later one is a change.
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] on a system other than macOS and Windows, and [`Error::Failed`] when the system would not
    /// tell of its changes or a thread would not start.
    pub fn start() -> Result<(Self, Receiver<Status>), Error> {
        let (statuses, told) = mpsc::channel();
        let notices = platform::watch_tailscale(statuses)?;
        tracing::debug!("watching the Tailscale on this computer");
        Ok((Self { _notices: notices }, told))
    }
}

impl fmt::Debug for Watcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

/// An interface that is up, as the system lists it.
#[cfg(any(target_os = "macos", windows, test))]
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Interface {
    /// Whether it is a piece of hardware, not one a program made.
    pub(crate) hardware: bool,
    pub(crate) addresses: Vec<IpAddr>,
}

#[cfg(any(target_os = "macos", windows, test))]
impl Interface {
    /// Its addresses Tailscale may have handed out. None when it has not one.
    fn addresses_of_tailscale(&self) -> Option<Addresses> {
        let ipv4 = self.addresses.iter().find_map(|address| match address {
            IpAddr::V4(address) => is_shared(*address).then_some(*address),
            IpAddr::V6(_) => None,
        });
        let ipv6 = self.addresses.iter().find_map(|address| match address {
            IpAddr::V4(_) => None,
            IpAddr::V6(address) => is_tailscales(*address).then_some(*address),
        });
        (ipv4.is_some() || ipv6.is_some()).then_some(Addresses { ipv4, ipv6 })
    }
}

/// How the Tailscale is on a computer with these interfaces, where its program `is_installed` or not.
#[cfg(any(target_os = "macos", windows, test))]
pub(crate) fn status(interfaces: &[Interface], is_installed: bool) -> Status {
    let found = || {
        interfaces
            .iter()
            .filter_map(|interface| Some((interface, interface.addresses_of_tailscale()?)))
    };
    let for_sure = found().find(|(_, addresses)| addresses.ipv6.is_some());
    let likely = || found().find(|(interface, _)| is_installed && !interface.hardware);
    match for_sure.or_else(likely) {
        Some((_, addresses)) => Status::On(addresses),
        None if is_installed => Status::Off,
        None => Status::NotInstalled,
    }
}

/// `fd7a:115c:a1e0::/48`, which Tailscale made up for itself, as anybody may in `fd00::/8`.
#[cfg(any(target_os = "macos", windows, test))]
fn is_tailscales(address: Ipv6Addr) -> bool {
    address.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0]
}

/// `100.64.0.0/10`, which RFC 6598 keeps for whoever runs a network between others.
#[cfg(any(target_os = "macos", windows, test))]
fn is_shared(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && second & 0b1100_0000 == 64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(hardware: bool, addresses: &[&str]) -> Interface {
        Interface {
            hardware,
            addresses: addresses
                .iter()
                .map(|address| address.parse().expect("an address"))
                .collect(),
        }
    }

    fn on(ipv4: Option<&str>, ipv6: Option<&str>) -> Status {
        Status::On(Addresses {
            ipv4: ipv4.map(|address| address.parse().expect("an IPv4 address")),
            ipv6: ipv6.map(|address| address.parse().expect("an IPv6 address")),
        })
    }

    #[test]
    fn the_interface_with_an_address_of_its_range_is_tailscales() {
        let interfaces = [
            interface(true, &["192.0.2.7", "fe80::1"]),
            interface(false, &["fe80::2", "100.101.102.103", "fd7a:115c:a1e0::7"]),
        ];
        let both = on(Some("100.101.102.103"), Some("fd7a:115c:a1e0::7"));

        assert_eq!(status(&interfaces, true), both);
        assert_eq!(
            status(&interfaces, false),
            both,
            "installed where nobody looks for it"
        );
    }

    #[test]
    fn a_network_may_leave_a_family_out() {
        assert_eq!(
            status(&[interface(false, &["fd7a:115c:a1e0::7"])], true),
            on(None, Some("fd7a:115c:a1e0::7"))
        );
        assert_eq!(
            status(&[interface(false, &["100.64.0.1"])], true),
            on(Some("100.64.0.1"), None)
        );
    }

    #[test]
    fn an_address_of_a_providers_nat_is_not_taken_for_tailscales() {
        let provider = interface(true, &["100.72.1.2"]);

        assert_eq!(status(std::slice::from_ref(&provider), true), Status::Off);
        assert_eq!(
            status(&[interface(false, &["100.72.1.2"])], false),
            Status::NotInstalled,
            "another overlay network, on a computer without Tailscale"
        );
        assert_eq!(
            status(
                &[
                    provider,
                    interface(false, &["100.101.102.103", "fd7a:115c:a1e0::7"])
                ],
                true
            ),
            on(Some("100.101.102.103"), Some("fd7a:115c:a1e0::7")),
            "the interface for sure comes before one that only may be"
        );
    }

    #[test]
    fn without_an_address_it_is_off_or_not_there() {
        let interfaces = [
            interface(true, &["192.0.2.7", "2001:db8::7"]),
            interface(false, &["fe80::2", "10.8.0.2", "fd7a:115c:a1e1::7"]),
        ];

        assert_eq!(status(&interfaces, true), Status::Off);
        assert_eq!(status(&interfaces, false), Status::NotInstalled);
        assert_eq!(status(&[], true), Status::Off);
    }

    #[test]
    fn the_ranges_end_where_they_end() {
        let shared = |address: &str| is_shared(address.parse().expect("an address"));

        assert!(shared("100.64.0.0") && shared("100.127.255.255"));
        assert!(!shared("100.63.255.255") && !shared("100.128.0.0") && !shared("101.64.0.1"));
    }

    #[test]
    fn the_addresses_come_ipv4_first() {
        let Status::On(addresses) = on(Some("100.64.0.1"), Some("fd7a:115c:a1e0::1")) else {
            unreachable!("made on");
        };

        assert_eq!(
            addresses
                .iter()
                .map(|address| address.is_ipv4())
                .collect::<Vec<_>>(),
            [true, false]
        );
    }

    #[test]
    fn a_watcher_can_be_handed_to_another_thread() {
        fn is_send<T: Send>() {}
        is_send::<Watcher>();
    }
}

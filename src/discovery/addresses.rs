//! Which of this host's addresses an advertiser tells.

use std::net::IpAddr;

use super::Error;

/// Which addresses of this host an [`Advertiser`](super::Advertiser) tells: the ones its service waits on, so that no
/// browser is sent where nothing answers.
///
/// Where discovery wraps mdns-sd, an IPv6 link-local address is never told. mdns-sd tells an address on every interface
/// whose subnet holds it, and the link-local subnet of every interface is the same `fe80::/64`, so a link-local address
/// would be told on interfaces where it reaches another host or none. Browsers reach the service on its other
/// addresses.
///
/// On iOS, where discovery goes through the system's DNS-SD, only [`Addresses::All`] can be told: the system tells
/// every address of this host, each link-local one on its own interface, and astro-dnssd cannot have it tell others.
/// The others are [`Error::Unsupported`] there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
pub enum Addresses {
    /// Every address of this host: for a service that waits on all of them.
    #[default]
    All,
    /// Every IPv4 address of this host: for a service that waits on `0.0.0.0`, which takes no IPv6 connection.
    Ipv4,
    /// One address, told while this host has it: for a service that waits on that address alone.
    Only(IpAddr),
}

impl Addresses {
    /// This choice, or why it cannot be told: [`Addresses::Only`] an address no service waits on alone.
    pub(super) fn checked(self) -> Result<Self, Error> {
        match self {
            Self::Only(only) if !can_be_told(only) => Err(Error::Invalid(
                "an address told alone is one a service can wait on: not unspecified, multicast, broadcast or IPv6 \
                 link-local",
            )),
            _ => Ok(self),
        }
    }
}

/// Whether an address can be told at all. One no service waits on cannot, and neither can an IPv6 link-local one, which
/// mdns-sd 0.22 would tell on every interface: it tells an address on each interface whose subnet holds it, and the
/// link-local subnet of every interface is the same `fe80::/64`.
pub(super) fn can_be_told(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => !(v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast()),
        IpAddr::V6(v6) => !(v6.is_unspecified() || v6.is_multicast() || v6.is_unicast_link_local()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(address: &str) -> IpAddr {
        address.parse().expect("a test address parses")
    }

    #[test]
    fn every_choice_but_an_address_no_service_waits_on_alone_is_taken() {
        for addresses in [
            Addresses::All,
            Addresses::Ipv4,
            Addresses::Only(ip("192.168.0.2")),
            Addresses::Only(ip("fd00::5")),
        ] {
            assert_eq!(addresses.checked(), Ok(addresses));
        }
    }

    #[test]
    fn only_an_address_no_service_waits_on_alone_is_refused() {
        for address in [
            "0.0.0.0",
            "224.0.0.251",
            "255.255.255.255",
            "::",
            "ff02::fb",
            "fe80::1",
        ] {
            assert!(
                matches!(
                    Addresses::Only(ip(address)).checked(),
                    Err(Error::Invalid(_))
                ),
                "{address} was taken"
            );
        }
    }
}

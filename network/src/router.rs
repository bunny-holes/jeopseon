//! The router a network is known by.

use std::fmt;
use std::net::Ipv4Addr;

/// The router of a network: the address computers on the network know it by, and its hardware address.
///
/// Two networks are told apart by both. The hardware address alone does not do: a router that stands in for others
/// (VRRP, HSRP) has the one its protocol names, the same in every building that numbers its routers alike.
///
/// Its hardware address can place a home on a map, so nothing here shows it: this crate logs neither, and `Debug` hides
/// both. An app that keeps it keeps a hash with a key of its own, since the few bytes it hashes are soon guessed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Router {
    address: Ipv4Addr,
    hardware_address: [u8; 6],
}

impl Router {
    /// The router at `address` whose hardware address is `hardware_address`. What a network answers is a claim, so
    /// `None` when these are not one computer's: nobody's address, or one for many at once.
    #[cfg_attr(
        not(any(target_os = "macos", windows, test)),
        expect(dead_code, reason = "no router is looked for on this system")
    )]
    pub(crate) fn from_claim(address: Ipv4Addr, hardware_address: &[u8]) -> Option<Self> {
        let hardware_address: [u8; 6] = hardware_address.try_into().ok()?;
        // The lowest bit of the first byte marks an address for many.
        let one_machine = hardware_address != [0; 6] && hardware_address[0] & 1 == 0;
        let one_host = !(address.is_unspecified()
            || address.is_loopback()
            || address.is_multicast()
            || address.is_broadcast());
        (one_machine && one_host).then_some(Self {
            address,
            hardware_address,
        })
    }

    /// The router's IPv4 address on the network.
    #[must_use]
    pub fn address(&self) -> Ipv4Addr {
        self.address
    }

    /// The router's hardware address, its MAC. It can place a home on a map: do not log it, and keep only a hash of it
    /// with a key.
    #[must_use]
    pub fn hardware_address(&self) -> [u8; 6] {
        self.hardware_address
    }
}

// By hand, so that no log ever holds it.
impl fmt::Debug for Router {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Router(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);
    const HARDWARE: [u8; 6] = [0x02, 0x00, 0x5e, 0x10, 0x20, 0x30];

    #[test]
    fn a_router_has_the_address_of_one_computer() {
        let router = Router::from_claim(HOME, &HARDWARE).expect("one computer's addresses");

        assert_eq!(router.address(), HOME);
        assert_eq!(router.hardware_address(), HARDWARE);
    }

    #[test]
    fn what_is_no_computers_address_is_no_router() {
        for hardware in [
            &[0; 6][..],
            &[0xff; 6],
            // For many computers at once.
            &[0x01, 0x00, 0x5e, 0x00, 0x00, 0x01],
            // Not the length of one.
            &[],
            &HARDWARE[..5],
            &[2; 8],
        ] {
            assert_eq!(Router::from_claim(HOME, hardware), None, "{hardware:?}");
        }
        for address in [
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(224, 0, 0, 1),
        ] {
            assert_eq!(Router::from_claim(address, &HARDWARE), None, "{address}");
        }
    }

    #[test]
    fn the_same_hardware_address_at_another_address_is_another_router() {
        // The address VRRP gives the first router of every group, whatever the building.
        let shared = [0x00, 0x00, 0x5e, 0x00, 0x01, 0x01];
        let here = Router::from_claim(HOME, &shared);
        let elsewhere = Router::from_claim(Ipv4Addr::new(198, 51, 100, 1), &shared);

        assert!(here.is_some());
        assert_ne!(here, elsewhere);
    }

    #[test]
    fn a_router_shows_neither_of_its_addresses() {
        let shown = format!("{:?}", Router::from_claim(HOME, &HARDWARE));

        assert_eq!(shown, "Some(Router(..))");
    }
}

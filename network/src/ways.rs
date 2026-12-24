//! Which of the default routes leads to the router of the physical link. Windows lists them all, a VPN's too.

use std::net::Ipv4Addr;

/// A default route to a router, by an interface that is up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Way {
    /// The interface it leaves by, as Windows numbers it for good (its LUID).
    pub(crate) interface: u64,
    /// The next hop: the router's address.
    pub(crate) router: Ipv4Addr,
    /// How far it is, the interface's own metric with it: the lowest is taken.
    pub(crate) metric: u32,
    /// Whether the interface is a piece of hardware, not one a program made.
    pub(crate) hardware: bool,
}

/// The ways whose routers to ask, in the order to ask them: the ones over hardware, nearest first. Only when there is
/// none over hardware, those over the interfaces programs made: a computer whose network card serves a virtual switch
/// goes out by one, while beside a real link such a way is a VPN's.
pub(crate) fn to_ask(mut ways: Vec<Way>) -> Vec<Way> {
    let any_hardware = ways.iter().any(|way| way.hardware);
    ways.retain(|way| way.hardware == any_hardware);
    ways.sort_by_key(|way| way.metric);
    ways
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(interface: u64, metric: u32, hardware: bool) -> Way {
        Way {
            interface,
            router: Ipv4Addr::new(192, 0, 2, 1),
            metric,
            hardware,
        }
    }

    fn interfaces(ways: Vec<Way>) -> Vec<u64> {
        to_ask(ways).iter().map(|way| way.interface).collect()
    }

    #[test]
    fn a_vpn_nearer_than_the_real_links_is_not_asked() {
        let (vpn, wifi, cable) = (way(1, 5, false), way(2, 55, true), way(3, 25, true));

        assert_eq!(interfaces(vec![vpn, wifi, cable]), [3, 2]);
    }

    #[test]
    fn a_virtual_switch_is_asked_when_no_hardware_leads_out() {
        assert_eq!(
            interfaces(vec![way(1, 35, false), way(2, 15, false)]),
            [2, 1]
        );
        assert_eq!(interfaces(Vec::new()), []);
    }
}

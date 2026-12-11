//! What the network says, turned into [`Event`]s: each record is checked, and the services already told are
//! remembered, so each change is told once. No I/O.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::num::NonZeroU16;

use super::{Event, Found, InstanceName, Service, Txt};

/// A record as the network claims it: nothing in it is checked yet.
pub(super) struct Claim<'a> {
    /// The instance name, its escapes taken out.
    pub(super) instance: String,
    pub(super) port: u16,
    /// Each address with the index of the interface it was heard on, 0 when that is not known.
    pub(super) addresses: Vec<(IpAddr, u32)>,
    pub(super) txt: Vec<(&'a str, Option<&'a [u8]>)>,
}

/// The services told so far, by their full names.
#[derive(Default)]
pub(super) struct Seen {
    told: HashMap<String, Found>,
}

impl Seen {
    /// What a resolved record of `fullname` means: a service appeared or changed, or nothing when it says what was told
    /// already. A record that breaks a rule is dropped, and a service told before is then gone.
    pub(super) fn resolved(&mut self, fullname: &str, claim: Claim<'_>) -> Option<Event> {
        let Some(found) = found(claim) else {
            // A claim may hold anything, so it is logged only as Debug.
            tracing::debug!(?fullname, "dropped a record that breaks a rule of DNS-SD");
            return self.removed(fullname);
        };
        match self.told.insert(fullname.to_owned(), found.clone()) {
            None => Some(Event::Appeared(found)),
            Some(before) if before == found => None,
            Some(_) => Some(Event::Changed(found)),
        }
    }

    /// What the removal of `fullname` means: the service is gone, or nothing when it was never told.
    pub(super) fn removed(&mut self, fullname: &str) -> Option<Event> {
        self.told
            .remove(fullname)
            .map(|found| Event::Gone(found.service.instance))
    }
}

fn found(claim: Claim<'_>) -> Option<Found> {
    let instance = InstanceName::new(claim.instance).ok()?;
    let port = NonZeroU16::new(claim.port)?;
    let txt = Txt::from_claim(claim.txt)?;
    // mdns-sd keeps addresses in a hash set, so they come in another order each time: sorted, the same ones are no change.
    let mut addresses: Vec<SocketAddr> = claim
        .addresses
        .into_iter()
        .filter_map(|(ip, interface)| socket_address(ip, interface, port))
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    if addresses.is_empty() {
        return None;
    }
    Some(Found {
        service: Service {
            instance,
            port,
            txt,
        },
        addresses,
    })
}

/// Where to connect to `port` on `ip`, heard on the interface of index `interface`, or `None` when it cannot be
/// connected to as it is. An IPv6 link-local address is reached through the interface it was heard on, so that interface
/// is its scope id, and without it the address is left out. Any other address needs no scope.
fn socket_address(ip: IpAddr, interface: u32, port: NonZeroU16) -> Option<SocketAddr> {
    let port = port.get();
    match ip {
        IpAddr::V4(v4) if v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast() => None,
        IpAddr::V4(v4) => Some(SocketAddr::from((v4, port))),
        IpAddr::V6(v6) if v6.is_unspecified() || v6.is_multicast() => None,
        IpAddr::V6(v6) if v6.is_unicast_link_local() => {
            (interface != 0).then(|| SocketAddrV6::new(v6, port, 0, interface).into())
        }
        IpAddr::V6(v6) => Some(SocketAddrV6::new(v6, port, 0, 0).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULLNAME: &str = "Kitchen speaker._example._tcp.local.";

    /// An address as it is heard, written `ip` or `ip%interface`: the interface is 0, not known, when it is not written.
    fn heard(address: &str) -> (IpAddr, u32) {
        let (ip, interface) = address.split_once('%').unwrap_or((address, "0"));
        (
            ip.parse().expect("a test address parses"),
            interface.parse().expect("a test interface index parses"),
        )
    }

    fn claim<'a>(port: u16, addresses: &[&str], txt: &[(&'a str, &'a str)]) -> Claim<'a> {
        Claim {
            instance: "Kitchen speaker".to_owned(),
            port,
            addresses: addresses.iter().map(|address| heard(address)).collect(),
            txt: txt
                .iter()
                .map(|&(key, value)| (key, Some(value.as_bytes())))
                .collect(),
        }
    }

    fn found(port: u16, addresses: &[&str], txt: &[(&str, &str)]) -> Found {
        Found {
            service: Service {
                instance: InstanceName::new("Kitchen speaker")
                    .expect("the test name keeps the rules"),
                port: NonZeroU16::new(port).expect("a test port is not 0"),
                txt: Txt::new(txt.iter().copied()).expect("the test pairs keep the rules"),
            },
            // Written as they are heard; an interface written with an address is its scope id.
            addresses: addresses
                .iter()
                .map(|address| match heard(address) {
                    (IpAddr::V4(v4), _) => SocketAddr::from((v4, port)),
                    (IpAddr::V6(v6), interface) => SocketAddrV6::new(v6, port, 0, interface).into(),
                })
                .collect(),
        }
    }

    fn gone() -> Event {
        Event::Gone(InstanceName::new("Kitchen speaker").expect("the test name keeps the rules"))
    }

    #[test]
    fn a_new_record_appears_and_the_same_record_again_says_nothing() {
        let mut seen = Seen::default();

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[("id", "1")])),
            Some(Event::Appeared(found(
                8080,
                &["192.168.0.2"],
                &[("id", "1")]
            )))
        );
        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[("id", "1")])),
            None
        );
    }

    #[test]
    fn a_record_that_says_something_new_is_a_change() {
        let mut seen = Seen::default();
        seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[("id", "1")]));

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[("id", "2")])),
            Some(Event::Changed(found(
                8080,
                &["192.168.0.2"],
                &[("id", "2")]
            )))
        );
        assert_eq!(
            seen.resolved(FULLNAME, claim(8081, &["192.168.0.2"], &[("id", "2")])),
            Some(Event::Changed(found(
                8081,
                &["192.168.0.2"],
                &[("id", "2")]
            )))
        );
        assert_eq!(
            seen.resolved(FULLNAME, claim(8081, &["192.168.0.3"], &[("id", "2")])),
            Some(Event::Changed(found(
                8081,
                &["192.168.0.3"],
                &[("id", "2")]
            )))
        );
    }

    #[test]
    fn the_same_addresses_in_another_order_are_no_change() {
        let mut seen = Seen::default();
        seen.resolved(FULLNAME, claim(8080, &["192.168.0.2", "fd00::5"], &[]));

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &["fd00::5", "192.168.0.2"], &[])),
            None
        );
    }

    #[test]
    fn addresses_come_sorted_without_repeats_or_ones_that_cannot_be_connected_to() {
        let mut seen = Seen::default();
        let addresses = [
            "192.168.0.9",
            "fe80::1",
            "10.0.0.2",
            "192.168.0.9",
            "0.0.0.0",
            "224.0.0.251",
            "255.255.255.255",
            "::",
            "ff02::fb",
            "fd00::5",
        ];

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &addresses, &[])),
            Some(Event::Appeared(found(
                8080,
                &["10.0.0.2", "192.168.0.9", "fd00::5"],
                &[]
            )))
        );
    }

    #[test]
    fn a_link_local_address_comes_with_the_interface_it_was_heard_on_as_its_scope() {
        let mut seen = Seen::default();
        let addresses = [
            "fe80::1%7",
            "fd00::5%4",
            "fe80::1%4",
            "192.168.0.2",
            "fe80::2",
        ];

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &addresses, &[])),
            Some(Event::Appeared(found(
                8080,
                &["192.168.0.2", "fd00::5", "fe80::1%4", "fe80::1%7"],
                &[]
            )))
        );
    }

    #[test]
    fn a_service_heard_only_on_a_link_local_address_appears() {
        let mut seen = Seen::default();

        assert_eq!(
            seen.resolved(FULLNAME, claim(8080, &["fe80::1%4"], &[])),
            Some(Event::Appeared(found(8080, &["fe80::1%4"], &[])))
        );
    }

    #[test]
    fn a_removed_service_is_gone_and_a_removal_never_told_says_nothing() {
        let mut seen = Seen::default();
        seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[]));

        assert_eq!(seen.removed(FULLNAME), Some(gone()));
        assert_eq!(seen.removed(FULLNAME), None);
        assert_eq!(seen.removed("Other._example._tcp.local."), None);
    }

    #[test]
    fn a_record_that_breaks_a_rule_is_dropped() {
        let mut bad_name = claim(8080, &["192.168.0.2"], &[]);
        bad_name.instance = "line\nbreak".to_owned();
        let mut too_long = claim(8080, &["192.168.0.2"], &[]);
        too_long.instance = "a".repeat(64);

        for bad in [
            bad_name,
            too_long,
            claim(0, &["192.168.0.2"], &[]),
            claim(8080, &[], &[]),
            claim(8080, &["0.0.0.0", "224.0.0.251", "fe80::1"], &[]),
            claim(8080, &["192.168.0.2"], &[("k", "escape\u{1b}[31m")]),
        ] {
            let mut seen = Seen::default();
            assert_eq!(seen.resolved(FULLNAME, bad), None);
            assert_eq!(seen.removed(FULLNAME), None);
        }
    }

    #[test]
    fn a_service_whose_record_turns_bad_is_gone() {
        let mut seen = Seen::default();
        seen.resolved(FULLNAME, claim(8080, &["192.168.0.2"], &[]));

        assert_eq!(
            seen.resolved(FULLNAME, claim(0, &["192.168.0.2"], &[])),
            Some(gone())
        );
        assert_eq!(seen.removed(FULLNAME), None);
    }
}

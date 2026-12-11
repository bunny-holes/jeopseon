//! What mdns-sd hears, turned into [`Event`]s: each record is checked, and the services already told are remembered, so
//! each change is told once. No I/O.

use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU16;

use super::{Event, Found, InstanceName, Service, Txt};

/// A record as the network claims it: nothing in it is checked yet.
pub(super) struct Claim<'a> {
    /// The instance name, its escapes taken out.
    pub(super) instance: String,
    pub(super) port: u16,
    pub(super) addresses: Vec<IpAddr>,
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
    let mut addresses: Vec<IpAddr> = claim.addresses.into_iter().filter(can_connect_to).collect();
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

/// Whether an address can be connected to as it is. An IPv6 link-local address cannot: it needs the interface it was
/// heard on, which does not come with it.
fn can_connect_to(address: &IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => !(v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast()),
        IpAddr::V6(v6) => !(v6.is_unspecified() || v6.is_multicast() || v6.is_unicast_link_local()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULLNAME: &str = "Kitchen speaker._example._tcp.local.";

    fn claim<'a>(port: u16, addresses: &[&str], txt: &[(&'a str, &'a str)]) -> Claim<'a> {
        Claim {
            instance: "Kitchen speaker".to_owned(),
            port,
            addresses: addresses
                .iter()
                .map(|address| address.parse().expect("a test address parses"))
                .collect(),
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
            addresses: addresses
                .iter()
                .map(|address| address.parse().expect("a test address parses"))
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

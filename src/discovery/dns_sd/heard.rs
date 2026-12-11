//! What the system's DNS-SD finds, turned into [`Event`]s. It finds a service on each interface that has it, and loses
//! it on each one, so a service is gone when no interface has it any more. No I/O.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;

use crate::discovery::Event;
use crate::discovery::seen::{Claim, Seen};

/// What the system resolved of a service on one interface. Nothing in it is checked yet.
pub(super) struct Resolved {
    pub(super) port: u16,
    /// The TXT pairs, sorted by key.
    pub(super) txt: Vec<(String, String)>,
    /// Each address with the index of the interface it is on.
    pub(super) addresses: Vec<(IpAddr, u32)>,
}

/// The services found, by name, with what was resolved of each on each interface that has it.
#[derive(Default)]
pub(super) struct Heard {
    found: HashMap<String, BTreeMap<u32, Resolved>>,
    seen: Seen,
}

impl Heard {
    /// What finding `name` on `interface` means: it appeared, or changed, or nothing when it says what was told
    /// already.
    pub(super) fn added(
        &mut self,
        name: &str,
        interface: u32,
        resolved: Resolved,
    ) -> Option<Event> {
        self.found
            .entry(name.to_owned())
            .or_default()
            .insert(interface, resolved);
        self.told(name)
    }

    /// What losing `name` on `interface` means: it is gone when no interface has it any more, or changed when it had
    /// addresses only there, or nothing.
    pub(super) fn removed(&mut self, name: &str, interface: u32) -> Option<Event> {
        let interfaces = self.found.get_mut(name)?;
        interfaces.remove(&interface)?;
        if interfaces.is_empty() {
            self.found.remove(name);
            return self.seen.removed(name);
        }
        self.told(name)
    }

    /// The search ended: each service told is gone.
    pub(super) fn ended(&mut self) -> Vec<Event> {
        let Self { found, seen } = self;
        found
            .drain()
            .filter_map(|(name, _)| seen.removed(&name))
            .collect()
    }

    /// What `name` says, found on every interface that has it: the port and TXT properties of the one of lowest index,
    /// and the addresses of all.
    fn told(&mut self, name: &str) -> Option<Event> {
        let interfaces = self.found.get(name)?;
        let (_, first) = interfaces.first_key_value()?;
        let claim = Claim {
            instance: name.to_owned(),
            port: first.port,
            addresses: interfaces
                .values()
                .flat_map(|resolved| resolved.addresses.iter().copied())
                .collect(),
            txt: first
                .txt
                .iter()
                .map(|(key, value)| (key.as_str(), Some(value.as_bytes())))
                .collect(),
        };
        self.seen.resolved(name, claim)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, SocketAddrV6};
    use std::num::NonZeroU16;

    use super::*;
    use crate::discovery::{Found, InstanceName, Service, Txt};

    const NAME: &str = "Kitchen speaker";

    /// An address written `ip%interface`.
    fn heard(address: &str) -> (IpAddr, u32) {
        let (ip, interface) = address
            .split_once('%')
            .expect("a test address has its interface");
        (
            ip.parse().expect("a test address parses"),
            interface.parse().expect("a test interface index parses"),
        )
    }

    fn resolved(addresses: &[&str], txt: &[(&str, &str)]) -> Resolved {
        Resolved {
            port: 8080,
            txt: txt
                .iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
            addresses: addresses.iter().map(|address| heard(address)).collect(),
        }
    }

    fn found(addresses: &[&str]) -> Found {
        Found {
            service: Service {
                instance: InstanceName::new(NAME).expect("the test name keeps the rules"),
                port: NonZeroU16::new(8080).expect("8080 is not 0"),
                txt: Txt::new([("id", "1")]).expect("the test pairs keep the rules"),
            },
            addresses: addresses
                .iter()
                .map(|address| match heard(address) {
                    (IpAddr::V4(v4), _) => SocketAddr::from((v4, 8080)),
                    (IpAddr::V6(v6), interface) => SocketAddrV6::new(v6, 8080, 0, interface).into(),
                })
                .collect(),
        }
    }

    fn gone() -> Event {
        Event::Gone(InstanceName::new(NAME).expect("the test name keeps the rules"))
    }

    #[test]
    fn a_service_found_on_a_second_interface_changes_with_its_addresses_there() {
        let mut heard = Heard::default();

        assert_eq!(
            heard.added(NAME, 4, resolved(&["192.168.0.2%4"], &[("id", "1")])),
            Some(Event::Appeared(found(&["192.168.0.2%4"])))
        );
        assert_eq!(
            heard.added(NAME, 7, resolved(&["fe80::1%7"], &[("id", "1")])),
            Some(Event::Changed(found(&["192.168.0.2%4", "fe80::1%7"])))
        );
        assert_eq!(
            heard.added(NAME, 7, resolved(&["fe80::1%7"], &[("id", "1")])),
            None
        );
    }

    #[test]
    fn a_service_is_gone_once_no_interface_has_it() {
        let mut heard = Heard::default();
        heard.added(NAME, 4, resolved(&["192.168.0.2%4"], &[("id", "1")]));
        heard.added(NAME, 7, resolved(&["fe80::1%7"], &[("id", "1")]));

        assert_eq!(
            heard.removed(NAME, 7),
            Some(Event::Changed(found(&["192.168.0.2%4"])))
        );
        assert_eq!(heard.removed(NAME, 4), Some(gone()));
        assert_eq!(heard.removed(NAME, 4), None);
    }

    #[test]
    fn losing_a_service_on_an_interface_it_was_not_found_on_says_nothing() {
        let mut heard = Heard::default();
        heard.added(NAME, 4, resolved(&["192.168.0.2%4"], &[("id", "1")]));

        assert_eq!(heard.removed(NAME, 7), None);
        assert_eq!(heard.removed("Other", 4), None);
    }

    #[test]
    fn the_same_addresses_on_two_interfaces_are_no_change() {
        let mut heard = Heard::default();
        heard.added(NAME, 4, resolved(&["192.168.0.2%4"], &[("id", "1")]));

        assert_eq!(
            heard.added(NAME, 1, resolved(&["192.168.0.2%1"], &[("id", "1")])),
            None
        );
        assert_eq!(heard.removed(NAME, 1), None);
    }

    #[test]
    fn an_ended_search_tells_each_service_gone_once() {
        let mut heard = Heard::default();
        heard.added(NAME, 4, resolved(&["192.168.0.2%4"], &[("id", "1")]));
        heard.added(NAME, 7, resolved(&["fe80::1%7"], &[("id", "1")]));

        assert_eq!(heard.ended(), [gone()]);
        assert_eq!(heard.ended(), []);
        assert_eq!(heard.removed(NAME, 4), None);
    }

    #[test]
    fn a_record_that_breaks_a_rule_is_dropped() {
        let mut heard = Heard::default();

        assert_eq!(
            heard.added(
                NAME,
                4,
                resolved(&["192.168.0.2%4"], &[("k", "escape\u{1b}[31m")])
            ),
            None
        );
        assert_eq!(heard.removed(NAME, 4), None);
    }
}

//! The network on macOS, from the dynamic store in which `configd` keeps what it knows of every network service.
//! Reading it and hearing of its changes takes no permission.
//!
//! For a link with ARP, such as Ethernet and Wi-Fi, the store has the router's address and the hardware address it
//! answered with. A VPN's service, Tailscale's too, has a router but no such answer, so it is never taken for one.
//!
//! It has the addresses of every interface as well, by which Tailscale's is found.

mod sys;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use core_foundation::array::CFArray;
use core_foundation::base::TCFType;
use core_foundation::propertylist::CFPropertyList;
use core_foundation::runloop::{CFRunLoop, CFRunLoopRunResult};
use core_foundation::string::CFString;
use system_configuration::dynamic_store::{
    SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext,
};

use crate::settling::Seen;
use crate::tailscale::{Interface, Status};
use crate::{Error, Event, Router, tailscale, watch};

/// What the store calls this crate's sessions.
const SESSION: &str = "jeopseon-network";

/// Which service the system goes out by first.
const PRIMARY: &str = "State:/Network/Global/IPv4";
/// The order the user gave the services.
const ORDER: &str = "Setup:/Network/Global/IPv4";
/// Each service's address and router stand under this and its id, at `IPV4`.
const SERVICES: &str = "State:/Network/Service/";
const IPV4: &str = "/IPv4";
/// The addresses of each interface stand under this and its name, those of a family at `/IPv4` and `/IPv6`.
const INTERFACES: &str = "State:/Network/Interface/";
/// What the system names the interfaces that programs make, Tailscale's among them, before their number.
const MADE_BY_A_PROGRAM: &str = "utun";

/// Where the program of Tailscale is, whichever way it was installed: the app, from the App Store or not, and the
/// service alone, by itself or from Homebrew.
const TAILSCALE: [&str; 3] = [
    "/Applications/Tailscale.app",
    "/usr/local/bin/tailscaled",
    "/opt/homebrew/bin/tailscaled",
];

/// How long the run loop runs before it is run again: it has no reason of its own to stop.
const DAY: Duration = Duration::from_hours(24);

pub(crate) fn watch(events: Sender<Event>) -> Result<Notices, Error> {
    let (word, changes) = mpsc::channel();
    let notices = Notices::start(
        word,
        Keys {
            exact: &[PRIMARY, ORDER],
            pattern: services(),
        },
    )?;
    watch::start(look, changes, events)?;
    Ok(notices)
}

pub(crate) fn watch_tailscale(statuses: Sender<Status>) -> Result<Notices, Error> {
    let (word, changes) = mpsc::channel();
    let notices = Notices::start(
        word,
        Keys {
            exact: &[],
            pattern: addresses(),
        },
    )?;
    let look = || {
        let is_installed = TAILSCALE.iter().any(|program| Path::new(program).exists());
        tailscale::status(&interfaces(), is_installed)
    };
    watch::start_tailscale(look, changes, statuses)?;
    Ok(notices)
}

/// The keys of every service's address and router, as a regular expression.
fn services() -> String {
    format!("{SERVICES}[^/]+{IPV4}")
}

/// The keys of every interface's addresses, as a regular expression.
fn addresses() -> String {
    format!("{INTERFACES}[^/]+/IPv[46]")
}

/// Every interface that has an address.
fn interfaces() -> Vec<Interface> {
    let Some(store) = SCDynamicStoreBuilder::new(SESSION).build() else {
        tracing::debug!("the dynamic store could not be opened");
        return Vec::new();
    };
    let keys = store.get_keys(addresses().as_str());
    let entries = keys.iter().flat_map(CFArray::iter).filter_map(|key| {
        let state = store.get(key.clone())?;
        Some((key.to_string(), sys::texts(&state, "Addresses")))
    });
    by_interface(entries)
}

/// The interfaces, from the store's keys of their addresses and what stands there.
fn by_interface(entries: impl IntoIterator<Item = (String, Vec<String>)>) -> Vec<Interface> {
    let mut found: BTreeMap<String, Vec<IpAddr>> = BTreeMap::new();
    for (key, written) in entries {
        let Some((name, _family)) = key
            .strip_prefix(INTERFACES)
            .and_then(|rest| rest.split_once('/'))
        else {
            continue;
        };
        // One with a scope behind it is good on its own link alone, and reads as no address.
        let addresses = written
            .iter()
            .filter_map(|address| address.parse::<IpAddr>().ok());
        found.entry(name.to_owned()).or_default().extend(addresses);
    }
    found
        .into_iter()
        .map(|(name, addresses)| Interface {
            hardware: !name.starts_with(MADE_BY_A_PROGRAM),
            addresses,
        })
        .collect()
}

/// A service with a link whose router answered.
struct Service {
    id: String,
    router: Router,
}

fn look() -> Seen {
    let Some(store) = SCDynamicStoreBuilder::new(SESSION).build() else {
        tracing::debug!("the dynamic store could not be opened");
        return Seen::Nothing;
    };
    let services = store.get_keys(services().as_str()).map_or_default(|keys| {
        keys.iter()
            .filter_map(|key| service(&store, &key.to_string()))
            .collect()
    });
    let primary = store
        .get(PRIMARY)
        .and_then(|global| sys::text(&global, "PrimaryService"));
    let order = store
        .get(ORDER)
        .map_or_default(|global| sys::texts(&global, "ServiceOrder"));
    going_out(services, primary.as_deref(), &order).map_or(Seen::Nothing, Seen::Router)
}

fn service(store: &SCDynamicStore, key: &str) -> Option<Service> {
    let id = key.strip_prefix(SERVICES)?.strip_suffix(IPV4)?;
    Some(Service {
        id: id.to_owned(),
        router: router(&store.get(key)?)?,
    })
}

/// The router of one service, by the address and the hardware address that came in one ARP answer.
fn router(service: &CFPropertyList) -> Option<Router> {
    let address: Ipv4Addr = sys::text(service, "ARPResolvedIPAddress")?.parse().ok()?;
    let hardware = octets(&sys::text(service, "ARPResolvedHardwareAddress")?)?;
    Router::from_claim(address, &hardware)
}

/// The bytes of a hardware address as the system writes it: `02:00:5e:10:20:30`.
fn octets(written: &str) -> Option<Vec<u8>> {
    written
        .split(':')
        .map(|octet| u8::from_str_radix(octet, 16).ok())
        .collect()
}

/// The router of the link this computer goes out by: the primary service's, and when that is a VPN's, the one of the
/// first other in the user's order. One the order does not name comes last.
fn going_out(
    mut services: Vec<Service>,
    primary: Option<&str>,
    order: &[String],
) -> Option<Router> {
    let place = |service: &Service| {
        order
            .iter()
            .position(|id| *id == service.id)
            .unwrap_or(order.len())
    };
    services.sort_by_cached_key(|service| {
        (
            primary != Some(service.id.as_str()),
            place(service),
            service.id.clone(),
        )
    });
    services.first().map(|service| service.router)
}

/// The store's word of every change, until dropped: a run loop on a thread of its own, as the store tells it in one.
pub(crate) struct Notices {
    run_loop: CFRunLoop,
    ended: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The keys of the store whose changes are told.
struct Keys {
    exact: &'static [&'static str],
    /// A regular expression for the others.
    pattern: String,
}

impl Notices {
    /// Says `word` whenever what stands at one of `keys` may have changed.
    fn start(word: Sender<()>, keys: Keys) -> Result<Self, Error> {
        let ended = Arc::new(AtomicBool::new(false));
        let (started, starting) = mpsc::sync_channel(1);
        let listening = Arc::clone(&ended);
        let thread = thread::Builder::new()
            .name("jeopseon network notices".into())
            .spawn(move || listen(word, &keys, &listening, &started))
            .map_err(|error| Error::Failed(format!("a thread would not start: {error}")))?;
        let run_loop = starting
            .recv()
            .unwrap_or_else(|_| Err(Error::Failed("a thread ended as it started".into())))?;
        Ok(Self {
            run_loop,
            ended,
            thread: Some(thread),
        })
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        // A run loop that is not running just now does not hear a stop, so it is said until the thread has ended.
        while !thread.is_finished() {
            self.run_loop.stop();
            thread::sleep(Duration::from_millis(1));
        }
        let _ = thread.join();
    }
}

/// Runs the run loop the store tells its changes in, until `ended`. The store, and with it `word`, goes as this ends.
fn listen(
    word: Sender<()>,
    keys: &Keys,
    ended: &AtomicBool,
    started: &SyncSender<Result<CFRunLoop, Error>>,
) {
    let store = match telling(word, keys) {
        Ok(store) => store,
        Err(error) => {
            let _ = started.send(Err(error));
            return;
        }
    };
    let Some(source) = store.create_run_loop_source() else {
        let _ = started.send(Err(Error::Failed(
            "the dynamic store gave no run loop source".into(),
        )));
        return;
    };
    let run_loop = CFRunLoop::get_current();
    let mode = CFString::from_static_string("kCFRunLoopDefaultMode");
    run_loop.add_source(&source, mode.as_concrete_TypeRef());
    if started.send(Ok(run_loop)).is_err() {
        return;
    }
    while !ended.load(Ordering::Acquire) {
        let ran = CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), DAY, false);
        if ran == CFRunLoopRunResult::Finished {
            tracing::warn!("the dynamic store tells no more changes, so the watch ends");
            return;
        }
    }
}

/// A session of the store that says `word` for each change of what stands at `keys`.
fn telling(word: Sender<()>, keys: &Keys) -> Result<SCDynamicStore, Error> {
    let store = SCDynamicStoreBuilder::new(SESSION)
        .callback_context(SCDynamicStoreCallBackContext {
            callout: |_store, _keys, word: &mut Sender<()>| {
                // The watch may have ended, and then nobody needs to know.
                let _ = word.send(());
            },
            info: word,
        })
        .build()
        .ok_or_else(|| Error::Failed("the dynamic store could not be opened".into()))?;
    let exact: Vec<CFString> = keys.exact.iter().map(|key| CFString::new(key)).collect();
    let patterns = CFArray::from_CFTypes(&[CFString::new(&keys.pattern)]);
    if store.set_notification_keys(&CFArray::from_CFTypes(&exact), &patterns) {
        Ok(store)
    } else {
        Err(Error::Failed(
            "the dynamic store would not tell its changes".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use core_foundation::base::CFType;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::propertylist::CFPropertyListSubClass;

    use super::*;

    fn behind(id: &str, last: u8) -> Service {
        Service {
            id: id.to_owned(),
            router: Router::from_claim(Ipv4Addr::new(192, 0, 2, last), &[2, 0, 0, 0, 0, last])
                .expect("one computer's addresses"),
        }
    }

    fn found(services: &[(&str, u8)], primary: Option<&str>, order: &[&str]) -> Option<Router> {
        let services = services
            .iter()
            .map(|(id, last)| behind(id, *last))
            .collect();
        let order: Vec<String> = order.iter().map(|&id| id.to_owned()).collect();
        going_out(services, primary, &order)
    }

    #[test]
    fn the_primary_link_is_the_one_out() {
        let services = [("wifi", 1), ("cable", 2)];

        assert_eq!(
            found(&services, Some("cable"), &["wifi", "cable"]),
            Some(behind("cable", 2).router)
        );
    }

    #[test]
    fn a_vpn_that_is_primary_does_not_hide_the_link_below() {
        // The VPN has no router that answers, so it is not among the services.
        let services = [("wifi", 1), ("cable", 2)];

        assert_eq!(
            found(&services, Some("vpn"), &["vpn", "cable", "wifi"]),
            Some(behind("cable", 2).router),
            "the first of the user's order"
        );
        assert_eq!(
            found(&services, Some("vpn"), &["wifi"]),
            Some(behind("wifi", 1).router),
            "one the order does not name comes last"
        );
        assert_eq!(found(&services, None, &[]), Some(behind("cable", 2).router));
        assert_eq!(found(&[], Some("vpn"), &["vpn"]), None);
    }

    fn state(entries: &[(&str, &str)]) -> CFPropertyList {
        let pairs: Vec<(CFString, CFType)> = entries
            .iter()
            .map(|(key, value)| (CFString::new(key), CFString::new(value).as_CFType()))
            .collect();
        CFDictionary::from_CFType_pairs(&pairs)
            .into_untyped()
            .into_CFPropertyList()
    }

    #[test]
    fn a_router_is_what_answered_arp() {
        let service = state(&[
            ("Router", "192.0.2.1"),
            ("ARPResolvedIPAddress", "192.0.2.1"),
            ("ARPResolvedHardwareAddress", "02:0:5e:10:20:3f"),
        ]);

        let router = router(&service).expect("both addresses are there");

        assert_eq!(router.address(), Ipv4Addr::new(192, 0, 2, 1));
        assert_eq!(
            router.hardware_address(),
            [0x02, 0x00, 0x5e, 0x10, 0x20, 0x3f]
        );
    }

    #[test]
    fn a_service_whose_router_did_not_answer_has_none() {
        for entries in [
            // As a VPN's service is.
            &[("Router", "198.51.100.5"), ("InterfaceName", "utun4")][..],
            &[("ARPResolvedIPAddress", "192.0.2.1")],
            &[
                ("ARPResolvedIPAddress", "somewhere"),
                ("ARPResolvedHardwareAddress", "02:00:5e:10:20:30"),
            ],
            &[
                ("ARPResolvedIPAddress", "192.0.2.1"),
                ("ARPResolvedHardwareAddress", "02:00:5e:10:20"),
            ],
            &[
                ("ARPResolvedIPAddress", "192.0.2.1"),
                ("ARPResolvedHardwareAddress", "02:00:5e:10:20:zz"),
            ],
        ] {
            assert_eq!(router(&state(entries)), None, "{entries:?}");
        }
        let not_a_dictionary = CFString::new("02:00:5e:10:20:30").into_CFPropertyList();
        assert_eq!(router(&not_a_dictionary), None);
    }

    #[test]
    #[ignore = "reads this Mac's own interfaces, and needs a network"]
    fn the_addresses_of_this_mac_are_read() {
        let on_hardware = |interface: &Interface| {
            interface.hardware && interface.addresses.iter().any(IpAddr::is_ipv4)
        };

        assert!(interfaces().iter().any(on_hardware));
    }

    #[test]
    fn the_addresses_of_both_families_are_one_interfaces() {
        let entry = |key: &str, addresses: &[&str]| {
            (
                key.to_owned(),
                addresses
                    .iter()
                    .map(|&address| address.to_owned())
                    .collect(),
            )
        };

        let found = by_interface([
            entry("State:/Network/Interface/en0/IPv4", &["192.0.2.7"]),
            entry("State:/Network/Interface/utun4/IPv4", &["100.64.0.7"]),
            entry(
                "State:/Network/Interface/utun4/IPv6",
                &["fe80::1%utun4", "fd7a:115c:a1e0::7"],
            ),
            entry("State:/Network/Global/IPv4", &["192.0.2.7"]),
        ]);

        assert_eq!(
            found,
            [
                Interface {
                    hardware: true,
                    addresses: vec!["192.0.2.7".parse().expect("an address")],
                },
                Interface {
                    hardware: false,
                    addresses: vec![
                        "100.64.0.7".parse().expect("an address"),
                        "fd7a:115c:a1e0::7".parse().expect("an address"),
                    ],
                },
            ]
        );
    }
}

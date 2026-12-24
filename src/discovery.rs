//! Service discovery over mDNS (DNS-SD): tell the network about a service, and find the services of one type.
//!
//! - [`Advertiser`] tells the network about one [`Service`] until it is dropped, and then takes it back. [`Addresses`]
//!   picks which of the host's addresses it tells.
//! - [`Browser`] finds the services of one [`ServiceType`] and sends [`Event`]s over a `std::sync::mpsc` channel,
//!   from a thread of its own. No async runtime is needed.
//!
//! What the network says is a claim. A record is dropped when its instance name or TXT properties break the rules of
//! [`InstanceName`] and [`Txt`], when its port is 0, or when it has no address that can be connected to; a service
//! whose record turns bad is told [`Event::Gone`]. What the TXT properties mean stays with the app.
//!
//! ```no_run
//! use std::num::NonZeroU16;
//!
//! use jeopseon::discovery::{Advertiser, Browser, Event, InstanceName, Service, ServiceType, Txt};
//!
//! let service_type = ServiceType::new("_example._tcp.local.")?;
//!
//! // Tell the network about this service until `advertiser` is dropped.
//! let service = Service {
//!     instance: InstanceName::new("Kitchen speaker")?,
//!     port: NonZeroU16::new(8080).expect("8080 is not 0"),
//!     txt: Txt::new([("id", "3f9a01bc"), ("v", "1")])?,
//! };
//! let advertiser = Advertiser::start(&service_type, &service)?;
//!
//! // Find the services of the same type, this one among them, until `browser` is dropped.
//! let (browser, events) = Browser::start(&service_type)?;
//! for event in events {
//!     match event {
//!         Event::Appeared(found) | Event::Changed(found) => {
//!             println!("{} at {:?}, id {:?}", found.service.instance, found.addresses, found.service.txt.get("id"));
//!         }
//!         Event::Gone(instance) => println!("{instance} went away"),
//!         Event::Refused => println!("the local network is off for this app"),
//!         _ => {}
//!     }
//! }
//! # drop((advertiser, browser));
//! # Ok::<(), jeopseon::discovery::Error>(())
//! ```
//!
//! # On each platform
//!
//! | | Windows, Linux | macOS | iOS |
//! | --- | --- | --- | --- |
//! | Wraps | `mdns-sd` 0.22, a Rust implementation | `mdns-sd` 0.22, a Rust implementation | `astro-dnssd` 0.3, a binding to the system's DNS-SD |
//! | Tell on every address, [`Addresses::All`] | Yes, but no IPv6 link-local one | Yes, but no IPv6 link-local one | Yes, each link-local one on its own interface |
//! | Tell on IPv4 or one address, [`Addresses::Ipv4`] and [`Addresses::Only`] | Yes | Yes | No: [`Error::Unsupported`] |
//! | [`Event::Appeared`] and [`Event::Gone`] | Yes | Yes | Yes |
//! | [`Event::Changed`] | When the port, a TXT property or an address changes | When the port, a TXT property or an address changes | Only when found on another interface, or lost on one |
//! | [`Found::addresses`]: the port on each address, a link-local one scoped to its interface | Yes | Yes | Yes |
//! | TXT properties checked as claims | Yes, in the order told | Yes, in the order told | Yes, sorted by key |
//! | A refusal of the local network told | No | No | [`Event::Refused`] and [`Error::Refused`] |
//!
//! On macOS, building with `RUSTFLAGS="--cfg jeopseon_dns_sd"` takes the iOS way, so that it can be tried on a Mac.
//! None of these crates' types is in this module's API, so either can be replaced without the apps changing.
//!
//! ## mdns-sd
//!
//! [`mdns-sd`](https://crates.io/crates/mdns-sd) writes and reads the packets itself on sockets of its own, with no
//! Bonjour, Avahi or other C library, and its source has no unsafe code. It reaches the OS only for sockets and the
//! host's interface addresses. The advertisers and browsers of one process share one mDNS daemon, a thread and a set of
//! sockets, while what they ask of it does not clash: a second browser of one type, or a second advertiser of one
//! service, gets a daemon of its own. A daemon ends when the last advertiser or browser using it is dropped. mdns-sd
//! cannot tell a refusal of the local network from a quiet network, so none is told.
//!
//! ## astro-dnssd, on iOS
//!
//! [`astro-dnssd`](https://crates.io/crates/astro-dnssd) is a binding to the system's DNS-SD: `dns_sd` in libSystem,
//! which the system's mDNSResponder answers. iOS lets an app send and receive multicast itself only with an entitlement
//! Apple grants on request, `com.apple.developer.networking.multicast`, and a Rust implementation of mDNS needs it; the
//! system's DNS-SD needs only the local network permission. So on iOS no Rust implementation can take the binding's
//! place. A binding written here is to take astro-dnssd's once an app needs on iOS what astro-dnssd cannot do, below:
//! changes followed, a service told on IPv4 or one address, or TXT properties as they were told. Its `log` lines reach
//! an app that bridges `log`.
//!
//! What an app on iOS has to know:
//!
//! - Its `Info.plist` names each service type it tells or finds in `NSBonjourServices`, and says why it uses the
//!   local network in `NSLocalNetworkUsageDescription`.
//! - The user can refuse the app the local network, and the system may refuse before the user has answered its prompt.
//!   A browser then sends [`Event::Refused`] and asks again every two seconds; [`Advertiser::start`] returns
//!   [`Error::Refused`], and the app starts it again later.
//! - astro-dnssd takes and gives TXT properties as a hash map. So they come sorted by key, not in the order they were
//!   told; a pair whose value is empty is told, but not found; and a key told with no `=` is found with itself as its
//!   value. A pair, `key=value`, is at most 254 bytes, one less than DNS-SD allows, since the system takes no longer
//!   one; a longer one is [`Error::Unsupported`].
//! - A service is resolved once on each interface it is found on, so a port, TXT property or address that changes while
//!   it is told is not followed.
//! - When the system ends a search, such as when mDNSResponder restarts, the services it had found are told
//!   [`Event::Gone`], and found again when the browser asks again, two seconds later.
//! - Services are found on the networks the device is on. Between devices with no network in common, peer to peer over
//!   AWDL, they are not: that is not turned on yet.
//! - A service is told only while the app is in the foreground. iOS suspends an app in the background, and mDNSResponder
//!   may then stop serving its advertiser, as it may while the device sleeps; the service is then no longer told, and
//!   only astro-dnssd's log says so.
//! - Each advertiser and browser has a connection of its own to mDNSResponder; none is shared. [`Advertiser::start`]
//!   waits until the system has taken the service, 10 seconds at most.

mod addresses;
// The unit tests of the iOS way also run on a Mac, beside the way a Mac takes.
#[cfg(any(target_os = "ios", jeopseon_dns_sd, all(target_os = "macos", test)))]
#[cfg_attr(
    not(any(target_os = "ios", jeopseon_dns_sd)),
    expect(
        dead_code,
        unreachable_pub,
        unused_imports,
        reason = "on a Mac only its unit tests use it"
    )
)]
mod dns_sd;
#[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
mod mdns_sd;
mod names;
mod seen;
mod txt;

use std::net::SocketAddr;
use std::num::NonZeroU16;

pub use addresses::Addresses;
#[cfg(any(target_os = "ios", jeopseon_dns_sd))]
pub use dns_sd::{Advertiser, Browser};
#[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
pub use mdns_sd::{Advertiser, Browser};
pub use names::{InstanceName, ServiceType};
pub use txt::Txt;

/// One service as it is told to the network: its name, the port it waits on, and what it says about itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Service {
    /// The name of this instance, the one people see. It is unique among the services of its type on the network.
    pub instance: InstanceName,
    /// The port the service waits on.
    pub port: NonZeroU16,
    /// What the service says about itself.
    pub txt: Txt,
}

/// A service a [`Browser`] found, and where to reach it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    /// The service as it told itself.
    pub service: Service,
    /// Where to reach it: the service's port on each address its host answers on, one or more, sorted and without
    /// repeats. Each can be connected to as it is: an IPv6 link-local address carries the interface it was heard on as
    /// its scope id, and the same address heard on two interfaces comes once for each. An unspecified, multicast or
    /// broadcast address is left out, and so is a link-local one heard on an interface that is not known.
    pub addresses: Vec<SocketAddr>,
}

/// What a [`Browser`] tells about the services of its type. A service appears before it changes or goes.
///
/// More kinds of event may come, so a `match` on one has an arm for the rest.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Event {
    /// A service was found.
    Appeared(Found),
    /// A service already found says something new: its port, its TXT properties or its addresses. Addresses often come
    /// in one at a time, so a service that has just appeared may change soon after.
    Changed(Found),
    /// A service went away: it said goodbye, its records expired, or its record broke a rule.
    Gone(InstanceName),
    /// The system refused the search the local network: the user turned it off for the app, or has not answered the
    /// system's prompt yet. Nothing is found until it is allowed. The browser keeps asking, and a service found before
    /// is told gone first. It is told again only after a service has appeared since. Only on iOS, where discovery goes
    /// through the system's DNS-SD; mdns-sd cannot tell a refusal from a quiet network.
    Refused,
}

/// What can go wrong in discovery.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A value the app gave is wrong: a name or TXT property that breaks a rule of DNS-SD, or an address that cannot be
    /// told. Says which rule.
    #[error("{0}")]
    Invalid(&'static str),
    /// What the app asked cannot be done on this target, though it can on others. Says what can.
    #[error("{0}")]
    Unsupported(&'static str),
    /// The system refused the app the local network: the user turned it off for the app, or has not answered the
    /// system's prompt yet. Only on iOS, where discovery goes through the system's DNS-SD.
    #[error("the system refused the local network")]
    Refused,
    /// mDNS could not start here, or would not take what was asked of it. Says what it reported.
    #[error("mDNS failed: {0}")]
    Failed(String),
}

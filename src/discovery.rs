//! Service discovery over mDNS (DNS-SD): tell the network about a service, and find the services of one type.
//!
//! This module wraps [`mdns-sd`](https://crates.io/crates/mdns-sd) 0.22, a Rust implementation of mDNS and DNS-SD: it
//! writes and reads the packets itself on sockets of its own, with no Bonjour, Avahi or other C library, and its source
//! has no unsafe code. It reaches the OS only for sockets and the host's interface addresses. None of its types is in
//! this module's API, so it can be replaced without the apps changing.
//!
//! - [`Advertiser`] tells the network about one [`Service`] until it is dropped, and then takes it back. [`Addresses`]
//!   picks which of the host's addresses it tells.
//! - [`Browser`] finds the services of one [`ServiceType`] and sends [`Event`]s over a `std::sync::mpsc` channel,
//!   from a thread of its own. No async runtime is needed.
//!
//! The advertisers and browsers of one process share one mDNS daemon, a thread and a set of sockets, while what they ask
//! of it does not clash: a second browser of one type, or a second advertiser of one service, gets a daemon of its own.
//! A daemon ends when the last advertiser or browser using it is dropped.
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
//!     }
//! }
//! # drop((advertiser, browser));
//! # Ok::<(), jeopseon::discovery::Error>(())
//! ```

mod advertiser;
mod browser;
mod daemon;
mod names;
mod seen;
mod txt;

use std::net::SocketAddr;
use std::num::NonZeroU16;

pub use advertiser::{Addresses, Advertiser};
pub use browser::Browser;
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
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// A service was found.
    Appeared(Found),
    /// A service already found says something new: its port, its TXT properties or its addresses. Addresses often come
    /// in one at a time, so a service that has just appeared may change soon after.
    Changed(Found),
    /// A service went away: it said goodbye, its records expired, or its record broke a rule.
    Gone(InstanceName),
}

/// What can go wrong in discovery.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A value the app gave is wrong: a name or TXT property that breaks a rule of DNS-SD, or an address that cannot be
    /// told. Says which rule.
    #[error("{0}")]
    Invalid(&'static str),
    /// mDNS could not start here, or would not take what was asked of it. Says what it reported.
    #[error("mDNS failed: {0}")]
    Failed(String),
}

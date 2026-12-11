//! Finding the services of one type.

use std::fmt;
use std::net::IpAddr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use mdns_sd::{ResolvedService, ScopedIp, ServiceEvent};

use super::daemon::{Use, failed};
use crate::discovery::seen::{Claim, Seen};
use crate::discovery::{Error, Event, ServiceType};

/// Finds the services of one type until it is dropped, and sends what it finds over the channel
/// [`Browser::start`] returns.
///
/// Dropping the browser stops the search. Once its thread has ended, the channel closes, so a loop over the receiver
/// ends too; events sent before stay in the channel.
#[must_use = "dropping the browser stops the search"]
pub struct Browser {
    daemon: Use,
    service_type: ServiceType,
}

impl Browser {
    /// Starts looking for the services of `service_type`, this host's own among them. What is found comes over the
    /// returned channel as [`Event`]s, sent from a thread of the browser's own.
    ///
    /// # Errors
    ///
    /// [`Error::Failed`] when mDNS cannot start here, such as when its sockets cannot be opened, or the browser's thread
    /// cannot be started.
    pub fn start(service_type: &ServiceType) -> Result<(Self, Receiver<Event>), Error> {
        let daemon = Use::start(&format!("browse {service_type}"))?;
        let heard = daemon
            .mdns()
            .browse(service_type.as_str())
            .map_err(failed)?;
        // Made before the thread, so that if the thread cannot start, dropping the browser stops the search.
        let browser = Self {
            daemon,
            service_type: service_type.clone(),
        };
        let (events, received) = mpsc::channel();
        thread::Builder::new()
            .name("jeopseon-discovery".to_owned())
            .spawn(move || listen(&heard, &events))
            .map_err(failed)?;
        tracing::debug!(%service_type, "browsing");
        Ok((browser, received))
    }
}

impl Drop for Browser {
    /// Stops the search. The daemon then lets go of what it sends to, which ends the browser's thread.
    fn drop(&mut self) {
        if let Err(error) = self.daemon.mdns().stop_browse(self.service_type.as_str()) {
            tracing::debug!(%error, "the mDNS daemon could not be asked to stop the search");
        }
    }
}

impl fmt::Debug for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Browser").finish_non_exhaustive()
    }
}

/// Runs until the search stops or the daemon ends, either of which closes `heard`, or until the app lets go of the
/// receiver.
fn listen(heard: &mdns_sd::Receiver<ServiceEvent>, events: &Sender<Event>) {
    let mut seen = Seen::default();
    for heard in heard {
        let event = match heard {
            ServiceEvent::ServiceResolved(resolved) => {
                seen.resolved(&resolved.fullname, claim(&resolved))
            }
            ServiceEvent::ServiceRemoved(_, fullname) => seen.removed(&fullname),
            _ => None,
        };
        if let Some(event) = event
            && events.send(event).is_err()
        {
            return;
        }
    }
}

fn claim(resolved: &ResolvedService) -> Claim<'_> {
    Claim {
        instance: mdns_sd::instance_name_unescaped(&resolved.fullname),
        port: resolved.port,
        addresses: resolved.addresses.iter().map(heard_on).collect(),
        txt: resolved
            .txt_properties
            .iter()
            .map(|pair| (pair.key(), pair.val()))
            .collect(),
    }
}

/// An address, and the index of the interface it was heard on. mdns-sd keeps that interface with an IPv6 address, the
/// kind that may need it; an IPv4 address gets 0, not known.
fn heard_on(address: &ScopedIp) -> (IpAddr, u32) {
    match address {
        ScopedIp::V6(v6) => (IpAddr::V6(*v6.addr()), v6.scope_id().index),
        other => (other.to_ip_addr(), 0),
    }
}

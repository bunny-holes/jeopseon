//! Finding the services of one type through the system's DNS-SD.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use astro_dnssd::{BrowseError, ServiceBrowser, ServiceBrowserBuilder, ServiceEventType};

use super::heard::{Heard, Resolved};
use super::{POLICY_DENIED, failed, regtype};
use crate::discovery::{Error, Event, ServiceType};

/// The longest one wait for the system lasts, so that a dropped browser is noticed soon after.
const TICK: Duration = Duration::from_millis(100);

/// How long a browser waits before it asks again, after the system refused or ended its search. The system may refuse
/// at once, before the user has answered its prompt, and let the next search through.
const AGAIN: Duration = Duration::from_secs(2);

/// The longest the lookup of a found service's addresses may take.
const LOOKUP_PATIENCE: Duration = Duration::from_secs(3);

/// Finds the services of one type until it is dropped, and sends what it finds over the channel
/// [`Browser::start`] returns.
///
/// Dropping the browser stops the search. Its thread sees the drop within a tenth of a second, or, while it looks up
/// the addresses of a service it found, within three seconds. Once the thread has ended, the channel closes, so a loop
/// over the receiver ends too; events sent before stay in the channel.
#[must_use = "dropping the browser stops the search"]
pub struct Browser {
    /// Set when the browser is dropped, for its thread to end.
    dropped: Arc<AtomicBool>,
}

impl Browser {
    /// Starts looking for the services of `service_type`, this host's own among them. What is found comes over the
    /// returned channel as [`Event`]s, sent from a thread of the browser's own. When the system refuses the local
    /// network, [`Event::Refused`] comes, and the browser keeps asking.
    ///
    /// # Errors
    ///
    /// [`Error::Failed`] when the system's DNS-SD cannot be reached, or the browser's thread cannot be started.
    pub fn start(service_type: &ServiceType) -> Result<(Self, Receiver<Event>), Error> {
        let regtype = regtype(service_type).to_owned();
        let first = match browse(&regtype) {
            Ok(search) => Some(search),
            Err(Ended::Refused) => None,
            Err(Ended::Failed(error)) => return Err(Error::Failed(error)),
        };
        let browser = Self {
            dropped: Arc::default(),
        };
        let dropped = Arc::clone(&browser.dropped);
        let (events, received) = mpsc::channel();
        thread::Builder::new()
            .name("jeopseon-discovery".to_owned())
            .spawn(move || listen(&regtype, first, &dropped, &events))
            .map_err(failed)?;
        tracing::debug!(%service_type, "browsing");
        Ok((browser, received))
    }
}

impl Drop for Browser {
    /// Tells the browser's thread to end, which ends the search.
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

impl fmt::Debug for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Browser").finish_non_exhaustive()
    }
}

/// Why the system ended a search.
enum Ended {
    /// It refused the app the local network.
    Refused,
    /// Anything else, such as mDNSResponder ending: says what astro-dnssd reported.
    Failed(String),
}

fn browse(regtype: &str) -> Result<ServiceBrowser, Ended> {
    ServiceBrowserBuilder::new(regtype).browse().map_err(ending)
}

fn ending(error: BrowseError) -> Ended {
    match error {
        BrowseError::ServiceError(POLICY_DENIED) => Ended::Refused,
        error => Ended::Failed(error.to_string()),
    }
}

/// Runs until the browser is dropped or the app lets go of the receiver. A search the system refuses or ends is asked
/// for again after [`AGAIN`]; `first` is `None` when the first one was refused.
fn listen(
    regtype: &str,
    first: Option<ServiceBrowser>,
    dropped: &AtomicBool,
    events: &Sender<Event>,
) {
    let mut listening = Listening {
        heard: Heard::default(),
        refused: false,
        events,
    };
    if first.is_none() && !listening.ended(Ended::Refused) {
        return;
    }
    let mut search = first;
    let mut again = Instant::now() + AGAIN;
    while !dropped.load(Ordering::Relaxed) {
        let Some(searching) = &search else {
            if Instant::now() < again {
                thread::sleep(TICK);
                continue;
            }
            match browse(regtype) {
                Ok(started) => search = Some(started),
                Err(ended) => {
                    again = Instant::now() + AGAIN;
                    if !listening.ended(ended) {
                        return;
                    }
                }
            }
            continue;
        };
        let goes_on = match searching.recv_timeout(TICK) {
            Ok(service) => listening.heard(&service),
            Err(BrowseError::Timeout) => true,
            Err(error) => {
                search = None;
                again = Instant::now() + AGAIN;
                listening.ended(ending(error))
            }
        };
        if !goes_on {
            return;
        }
    }
}

/// What a browser's thread keeps between the system's answers.
struct Listening<'a> {
    heard: Heard,
    /// Whether [`Event::Refused`] was sent, and no service has appeared since.
    refused: bool,
    events: &'a Sender<Event>,
}

impl Listening<'_> {
    /// Tells what the system found or lost. `false` when the app has let go of the receiver.
    fn heard(&mut self, service: &astro_dnssd::Service) -> bool {
        let interface = service.interface_index.unwrap_or(0);
        let event = match service.event_type {
            ServiceEventType::Added => resolved(service)
                .and_then(|resolved| self.heard.added(&service.name, interface, resolved)),
            ServiceEventType::Removed => self.heard.removed(&service.name, interface),
        };
        if matches!(event, Some(Event::Appeared(_))) {
            self.refused = false;
        }
        event.is_none_or(|event| self.events.send(event).is_ok())
    }

    /// Tells that a search ended: each service found is gone, and a refusal is told, once until a service appears
    /// again. `false` when the app has let go of the receiver.
    fn ended(&mut self, ended: Ended) -> bool {
        let mut told = self.heard.ended();
        match ended {
            Ended::Refused if !self.refused => {
                self.refused = true;
                told.push(Event::Refused);
            }
            Ended::Refused => {}
            Ended::Failed(error) => {
                tracing::warn!(%error, "the system's DNS-SD ended the search, which is asked for again");
            }
        }
        told.into_iter()
            .all(|event| self.events.send(event).is_ok())
    }
}

/// What the system resolved of a service it found, with the addresses its host has there, or `None` when the system
/// did not resolve it or find an address in time.
fn resolved(service: &astro_dnssd::Service) -> Option<Resolved> {
    // astro-dnssd gives port 0 for a service it could not resolve in time. A claim may hold anything, so the name is
    // logged only as Debug.
    if service.port == 0 {
        tracing::debug!(name = ?service.name, "the system's DNS-SD did not resolve a service in time");
        return None;
    }
    let addresses = match service.resolve_socket_addrs(LOOKUP_PATIENCE) {
        Ok(addresses) => addresses,
        Err(error) => {
            tracing::debug!(name = ?service.name, %error, "the system's DNS-SD found no address of a service");
            return None;
        }
    };
    let interface = service.interface_index.unwrap_or(0);
    let mut txt: Vec<(String, String)> = service
        .txt_record
        .iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    // astro-dnssd gives the pairs in a hash map, in another order each time: sorted, the same pairs are no change.
    txt.sort_unstable();
    Some(Resolved {
        port: service.port,
        txt,
        addresses: addresses
            .iter()
            .map(|address| heard_on(address, interface))
            .collect(),
    })
}

/// An address the system looked up, and the index of the interface it is on: an IPv6 one carries its interface as its
/// scope id, and any other is on the interface the service was found on.
fn heard_on(address: &SocketAddr, interface: u32) -> (IpAddr, u32) {
    match address {
        SocketAddr::V6(v6) if v6.scope_id() != 0 => (IpAddr::V6(*v6.ip()), v6.scope_id()),
        other => (other.ip(), interface),
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn received(events: &Receiver<Event>) -> Vec<Event> {
        events.try_iter().collect()
    }

    fn found_once(listening: &mut Listening<'_>) {
        let resolved = Resolved {
            port: 8080,
            txt: Vec::new(),
            addresses: vec![("192.168.0.2".parse().expect("a test address parses"), 4)],
        };
        let event = listening.heard.added("Kitchen speaker", 4, resolved);
        assert!(matches!(event, Some(Event::Appeared(_))));
    }

    #[test]
    fn a_refusal_is_told_apart_from_the_system_ending_a_search() {
        assert!(matches!(
            ending(BrowseError::ServiceError(POLICY_DENIED)),
            Ended::Refused
        ));
        for error in [
            BrowseError::ServiceError(-65_563),
            BrowseError::IoError(io::ErrorKind::ConnectionReset.into()),
        ] {
            assert!(matches!(ending(error), Ended::Failed(_)));
        }
    }

    #[test]
    fn a_refused_search_tells_what_it_had_found_gone_and_the_refusal_once() {
        let (events, received_events) = mpsc::channel();
        let mut listening = Listening {
            heard: Heard::default(),
            refused: false,
            events: &events,
        };
        found_once(&mut listening);

        assert!(listening.ended(Ended::Refused));
        let told = received(&received_events);
        assert!(
            matches!(told.as_slice(), [Event::Gone(_), Event::Refused]),
            "{told:?}"
        );

        assert!(listening.ended(Ended::Refused));
        assert_eq!(received(&received_events), []);
    }

    #[test]
    fn a_search_the_system_ends_tells_what_it_had_found_gone_and_no_refusal() {
        let (events, received_events) = mpsc::channel();
        let mut listening = Listening {
            heard: Heard::default(),
            refused: false,
            events: &events,
        };
        found_once(&mut listening);

        assert!(listening.ended(Ended::Failed("ended".to_owned())));
        let told = received(&received_events);
        assert!(matches!(told.as_slice(), [Event::Gone(_)]), "{told:?}");
    }

    #[test]
    fn an_ended_search_says_the_app_let_go_of_the_receiver() {
        let (events, received_events) = mpsc::channel();
        drop(received_events);
        let mut listening = Listening {
            heard: Heard::default(),
            refused: false,
            events: &events,
        };

        assert!(!listening.ended(Ended::Refused));
    }

    #[test]
    fn an_ipv6_address_keeps_its_own_interface_and_another_takes_the_services() {
        let link_local: SocketAddr = "[fe80::1%7]:8080".parse().expect("a test address parses");
        let global: SocketAddr = "[fd00::5]:8080".parse().expect("a test address parses");
        let v4: SocketAddr = "192.168.0.2:8080".parse().expect("a test address parses");

        assert_eq!(heard_on(&link_local, 4), (link_local.ip(), 7));
        assert_eq!(heard_on(&global, 4), (global.ip(), 4));
        assert_eq!(heard_on(&v4, 4), (v4.ip(), 4));
    }
}

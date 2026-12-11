//! The discovery contract on a real network: a service told and found on this machine. It needs a network that carries
//! multicast, so these tests are ignored; `cargo nextest run --all-features --run-ignored only` runs them. On a Mac,
//! `RUSTFLAGS="--cfg jeopseon_dns_sd"` runs them the iOS way, through the system's DNS-SD.

#[cfg(not(target_os = "ios"))]
use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jeopseon::discovery::{
    Advertiser, Browser, Event, Found, InstanceName, Service, ServiceType, Txt,
};

/// The longest a service may take to be found, or to go.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long a service found says nothing new before its addresses are taken as all in.
#[cfg(not(target_os = "ios"))]
const SETTLED: Duration = Duration::from_secs(3);

/// A service type of 15 letters that nothing else on the network uses, so a test hears only its own services.
fn fresh_service_type() -> ServiceType {
    let since_1970 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is past 1970");
    let tag = (since_1970.as_nanos() ^ u128::from(std::process::id()) << 40) & 0xf_ffff_ffff_ffff;
    ServiceType::new(&format!("_jp{tag:013x}._udp.local.")).expect("the type keeps the rules")
}

fn service(instance: &str, port: u16, txt: &[(&str, &str)]) -> Service {
    Service {
        instance: InstanceName::new(instance).expect("the test name keeps the rules"),
        port: NonZeroU16::new(port).expect("a test port is not 0"),
        txt: Txt::new(txt.iter().copied()).expect("the test pairs keep the rules"),
    }
}

/// `told` as a browser finds it: as it was told, but for the order of its TXT pairs on the iOS way, where astro-dnssd
/// keeps them in a hash map and they come sorted by key.
fn as_found(told: &Service) -> Service {
    if cfg!(any(target_os = "ios", jeopseon_dns_sd)) {
        let mut pairs: Vec<(&str, &str)> = told.txt.iter().collect();
        pairs.sort_unstable();
        Service {
            txt: Txt::new(pairs).expect("the pairs were taken before"),
            ..told.clone()
        }
    } else {
        told.clone()
    }
}

/// The next event about `instance`, or `None` when none comes in time or the channel closes.
fn next_about(events: &Receiver<Event>, instance: &InstanceName) -> Option<Event> {
    next_about_within(events, instance, PATIENCE)
}

/// The next event about `instance` within `patience`, or `None` when none comes in time or the channel closes.
fn next_about_within(
    events: &Receiver<Event>,
    instance: &InstanceName,
    patience: Duration,
) -> Option<Event> {
    let deadline = Instant::now() + patience;
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let event = events.recv_timeout(left).ok()?;
        let about = match &event {
            Event::Appeared(found) | Event::Changed(found) => &found.service.instance,
            Event::Gone(gone) => gone,
            other => panic!("expected an event about a service, got {other:?}"),
        };
        if about == instance {
            return Some(event);
        }
    }
}

fn appeared(events: &Receiver<Event>, instance: &InstanceName) -> Found {
    match next_about(events, instance) {
        Some(Event::Appeared(found)) => found,
        other => panic!("expected {instance} to appear, got {other:?}"),
    }
}

/// `instance` once it has appeared and its addresses, which come in one at a time as changes, are all in.
#[cfg(not(target_os = "ios"))]
fn settled(events: &Receiver<Event>, instance: &InstanceName) -> Found {
    let mut found = appeared(events, instance);
    while let Some(event) = next_about_within(events, instance, SETTLED) {
        match event {
            Event::Changed(changed) => found = changed,
            other => panic!("expected {instance} to change or stay, got {other:?}"),
        }
    }
    found
}

/// Waits for `events` to close, taking what is still in it.
fn closes(events: &Receiver<Event>) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .expect("the channel closes in time");
        match events.recv_timeout(left) {
            Ok(_) => {}
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => panic!("the channel stayed open"),
        }
    }
}

#[cfg(not(target_os = "ios"))]
fn is_link_local(address: &SocketAddr) -> bool {
    matches!(address, SocketAddr::V6(v6) if v6.ip().is_unicast_link_local())
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_browser_finds_a_service_told_after_it_started() {
    let service_type = fresh_service_type();
    let told = service("Kitchen speaker", 47_001, &[("id", "3f9a"), ("v", "1")]);
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");

    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    let found = appeared(&events, &told.instance);

    assert_eq!(found.service, as_found(&told));
    assert_ne!(found.addresses.len(), 0, "{found:?} has no address");
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_browser_finds_a_service_told_before_it_started() {
    let service_type = fresh_service_type();
    let told = service("Hall printer", 47_002, &[("id", "77")]);
    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");

    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
    let found = appeared(&events, &told.instance);

    assert_eq!(found.service, as_found(&told));
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_service_whose_advertiser_is_dropped_is_gone_at_once() {
    let service_type = fresh_service_type();
    let told = service("Garden light", 47_003, &[]);
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
    let advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    appeared(&events, &told.instance);

    let dropped = Instant::now();
    drop(advertiser);

    // The addresses may still be coming in, one by one, as changes.
    let mut next = next_about(&events, &told.instance);
    while let Some(Event::Changed(_)) = next {
        next = next_about(&events, &told.instance);
    }
    assert_eq!(next, Some(Event::Gone(told.instance)));
    // Without the goodbye, the record would stay until it expires, in two minutes.
    assert!(dropped.elapsed() < PATIENCE);
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn the_longest_names_and_pairs_cross_the_network_unchanged() {
    let service_type = fresh_service_type();
    let instance = format!("{}a.\\", "😀".repeat(15));
    // On the iOS way, the system takes a pair one byte shorter than DNS-SD allows.
    let long = "a".repeat(if cfg!(any(target_os = "ios", jeopseon_dns_sd)) {
        252
    } else {
        253
    });
    let told = service(
        &instance,
        47_004,
        &[("k", &long), ("Mixed Case", "값 = value")],
    );
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");

    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    let found = appeared(&events, &told.instance);

    assert_eq!(found.service, as_found(&told));
}

/// macOS's own responder, mDNSResponder, tells each link-local address on its own interface, as mdns-sd does not.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a network that carries multicast, and macOS's dns-sd"]
fn a_link_local_address_found_is_connected_to_through_the_interface_it_was_heard_on() {
    use std::net::{Ipv6Addr, TcpListener, TcpStream};
    use std::process::{Child, Command, Stdio};

    /// dns-sd telling a service until it is dropped, even when the test fails first.
    struct Responder(Child);

    impl Drop for Responder {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let service_type = fresh_service_type();
    // An IPv6 listener on every interface, so each IPv6 address found can be tried.
    let listener = TcpListener::bind((Ipv6Addr::UNSPECIFIED, 0)).expect("a port is free");
    let port = listener
        .local_addr()
        .expect("the listener has an address")
        .port();
    let instance = InstanceName::new("Study lamp").expect("the test name keeps the rules");
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
    let _responder = Command::new("dns-sd")
        .args(["-R", instance.as_str()])
        .arg(service_type.as_str().trim_end_matches("local."))
        .args(["local", &port.to_string()])
        .stdout(Stdio::null())
        .spawn()
        .map(Responder)
        .expect("dns-sd starts");

    let found = settled(&events, &instance);

    let link_local: Vec<&SocketAddr> = found
        .addresses
        .iter()
        .filter(|address| is_link_local(address))
        .collect();
    assert_ne!(link_local.len(), 0, "{found:?} has no link-local address");
    for address in link_local {
        TcpStream::connect_timeout(address, PATIENCE)
            .unwrap_or_else(|error| panic!("{address} cannot be connected to: {error}"));
    }
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn two_browsers_of_one_type_both_find_a_service() {
    let service_type = fresh_service_type();
    let told = service("Front door", 47_008, &[("id", "5")]);
    let (_first, first_events) = Browser::start(&service_type).expect("the browser starts");
    let (_second, second_events) = Browser::start(&service_type).expect("the browser starts");

    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");

    assert_eq!(
        appeared(&first_events, &told.instance).service,
        as_found(&told)
    );
    assert_eq!(
        appeared(&second_events, &told.instance).service,
        as_found(&told)
    );
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_browser_dropped_beside_an_advertiser_leaves_the_service_told() {
    let service_type = fresh_service_type();
    let told = service("Back door", 47_009, &[]);
    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    let (browser, events) = Browser::start(&service_type).expect("the browser starts");
    appeared(&events, &told.instance);

    drop(browser);
    closes(&events);

    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
    assert_eq!(appeared(&events, &told.instance).service, as_found(&told));
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_dropped_browser_closes_its_channel() {
    let service_type = fresh_service_type();
    let (browser, events) = Browser::start(&service_type).expect("the browser starts");

    drop(browser);

    closes(&events);
}

/// What only the mdns-sd way does: on iOS, a service is told with every address of this host.
#[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
mod mdns_sd_only {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

    use jeopseon::discovery::Addresses;

    use super::*;

    /// The address this host sends mDNS from, found without sending anything.
    fn multicast_source() -> IpAddr {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a port is free");
        socket
            .connect((Ipv4Addr::new(224, 0, 0, 251), 5353))
            .expect("this host has a route for multicast");
        socket.local_addr().expect("the socket has an address").ip()
    }

    #[test]
    #[ignore = "needs a network that carries multicast"]
    fn an_advertiser_tells_no_link_local_address() {
        let service_type = fresh_service_type();
        let told = service("Porch camera", 47_005, &[]);
        let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
        let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");

        let found = settled(&events, &told.instance);

        assert!(
            !found.addresses.iter().any(is_link_local),
            "{found:?} has a link-local address"
        );
    }

    #[test]
    #[ignore = "needs a network that carries multicast"]
    fn a_service_told_on_ipv4_is_found_on_ipv4_addresses_only() {
        let service_type = fresh_service_type();
        let told = service("Attic fan", 47_006, &[]);
        let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
        let _advertiser = Advertiser::start_on(&service_type, &told, Addresses::Ipv4)
            .expect("the advertiser starts");

        let found = settled(&events, &told.instance);

        assert!(
            found.addresses.iter().all(SocketAddr::is_ipv4),
            "{found:?} has an IPv6 address"
        );
    }

    #[test]
    #[ignore = "needs a network that carries multicast"]
    fn a_service_told_on_one_address_is_found_on_that_address_only() {
        let service_type = fresh_service_type();
        let address = multicast_source();
        let told = service("Cellar pump", 47_007, &[]);
        let (_browser, events) = Browser::start(&service_type).expect("the browser starts");
        let _advertiser = Advertiser::start_on(&service_type, &told, Addresses::Only(address))
            .expect("the advertiser starts");

        let found = settled(&events, &told.instance);

        assert_eq!(found.addresses, [SocketAddr::new(address, 47_007)]);
    }
}

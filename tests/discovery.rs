//! The discovery contract on a real network: a service told and found on this machine. It needs a network that carries
//! multicast, so these tests are ignored; `cargo nextest run --all-features --run-ignored only` runs them.

use std::num::NonZeroU16;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jeopseon::discovery::{
    Advertiser, Browser, Event, Found, InstanceName, Service, ServiceType, Txt,
};

/// The longest a service may take to be found, or to go.
const PATIENCE: Duration = Duration::from_secs(10);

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

/// The next event about `instance`, or `None` when none comes in time or the channel closes.
fn next_about(events: &Receiver<Event>, instance: &InstanceName) -> Option<Event> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let event = events.recv_timeout(left).ok()?;
        let about = match &event {
            Event::Appeared(found) | Event::Changed(found) => &found.service.instance,
            Event::Gone(gone) => gone,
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

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_browser_finds_a_service_told_after_it_started() {
    let service_type = fresh_service_type();
    let told = service("Kitchen speaker", 47_001, &[("id", "3f9a"), ("v", "1")]);
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");

    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    let found = appeared(&events, &told.instance);

    assert_eq!(found.service, told);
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

    assert_eq!(found.service, told);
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
    let long = "a".repeat(253);
    let told = service(
        &instance,
        47_004,
        &[("k", &long), ("Mixed Case", "값 = value")],
    );
    let (_browser, events) = Browser::start(&service_type).expect("the browser starts");

    let _advertiser = Advertiser::start(&service_type, &told).expect("the advertiser starts");
    let found = appeared(&events, &told.instance);

    assert_eq!(found.service, told);
}

#[test]
#[ignore = "needs a network that carries multicast"]
fn a_dropped_browser_closes_its_channel() {
    let service_type = fresh_service_type();
    let (browser, events) = Browser::start(&service_type).expect("the browser starts");

    drop(browser);

    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .expect("the channel closes in time");
        match events.recv_timeout(left) {
            Ok(_) => {}
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => panic!("the channel stayed open"),
        }
    }
}

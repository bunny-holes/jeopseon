//! When a change is told. Going from one network to another takes many steps: a link goes, another comes, it gets an
//! address, and its router answers. Each is seen as it happens, and only what lasts is told.

use std::time::{Duration, Instant};

use crate::{Event, Router};

/// How long the router may be out of sight before its network is told as left. The systems write what they know of a
/// link anew now and then, and for a moment there is no router in it.
const GAP: Duration = Duration::from_millis(500);

/// How long another router has to be the one before its network is told.
const STEADY: Duration = Duration::from_millis(500);

/// How long no router has to be found before that is told: joining a Wi-Fi network and getting an address on it takes
/// a few seconds.
const STEADY_WITHOUT: Duration = Duration::from_secs(5);

/// How soon to look again while a change is settling. The systems tell most of its steps, but not all.
const AGAIN: Duration = Duration::from_millis(250);

/// How soon to ask a router again that did not answer: nothing tells when it would.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// What one look at the system found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Seen {
    /// The router of the physical link this computer goes out by.
    Router(Router),
    /// There is a router, and it has not said its hardware address. Only Windows has to ask it: macOS does so itself.
    Silent,
    /// No physical link leads to a router.
    Nothing,
}

impl Seen {
    fn router(self) -> Option<Router> {
        match self {
            Self::Router(router) => Some(router),
            Self::Silent | Self::Nothing => None,
        }
    }
}

/// What was told last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Told {
    Nothing,
    Left,
    Settled(Option<Router>),
}

/// Takes what each look found, and says what there is to tell.
pub(crate) struct Settling {
    /// What the last look found, and since when every look finds it.
    seen: Option<(Seen, Instant)>,
    told: Told,
}

impl Settling {
    pub(crate) fn new() -> Self {
        Self {
            seen: None,
            told: Told::Nothing,
        }
    }

    /// Takes what a look at `now` found. What there is to tell, if anything.
    pub(crate) fn see(&mut self, seen: Seen, now: Instant) -> Option<Event> {
        let since = match self.seen {
            Some((before, since)) if before == seen => since,
            Some(_) | None => now,
        };
        self.seen = Some((seen, since));
        let lasted = now.saturating_duration_since(since);
        let router = seen.router();
        let tell = match self.told {
            Told::Settled(told) if told == router => return None,
            Told::Settled(_) if router.is_none() && lasted < GAP => return None,
            Told::Settled(_) => Told::Left,
            // At the start nothing says that a change is under way, so a router is taken as it is.
            Told::Nothing if router.is_some() => Told::Settled(router),
            Told::Nothing | Told::Left if lasted < patience(router) => return None,
            Told::Nothing | Told::Left => Told::Settled(router),
        };
        self.told = tell;
        match tell {
            Told::Nothing => None,
            Told::Left => Some(Event::Left),
            Told::Settled(router) => Some(Event::Settled(router)),
        }
    }

    /// How soon to look again when the system says nothing before. `None` when all is told: its word is enough.
    pub(crate) fn look_again(&self) -> Option<Duration> {
        let (seen, _) = self.seen?;
        match self.told {
            Told::Settled(None) if seen == Seen::Silent => Some(ASK_AGAIN),
            Told::Settled(told) if told == seen.router() => None,
            Told::Nothing | Told::Left | Told::Settled(_) => Some(AGAIN),
        }
    }
}

fn patience(router: Option<Router>) -> Duration {
    if router.is_some() {
        STEADY
    } else {
        STEADY_WITHOUT
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn router(last: u8) -> Router {
        Router::from_claim(Ipv4Addr::new(192, 0, 2, last), &[2, 0, 0, 0, 0, last])
            .expect("one computer's addresses")
    }

    fn at(last: u8) -> Seen {
        Seen::Router(router(last))
    }

    fn on(last: u8) -> Event {
        Event::Settled(Some(router(last)))
    }

    /// Looks at the times given, in milliseconds after a start of its own.
    struct Looks {
        settling: Settling,
        start: Instant,
    }

    impl Looks {
        fn new() -> Self {
            Self {
                settling: Settling::new(),
                start: Instant::now(),
            }
        }

        fn at(&mut self, milliseconds: u64, seen: Seen) -> Option<Event> {
            self.settling
                .see(seen, self.start + Duration::from_millis(milliseconds))
        }
    }

    #[test]
    fn the_network_at_the_start_is_told_at_once_and_only_once() {
        let mut looks = Looks::new();

        assert_eq!(looks.at(0, at(1)), Some(on(1)));
        assert_eq!(looks.settling.look_again(), None, "the system will say");
        assert_eq!(looks.at(9000, at(1)), None);
    }

    #[test]
    fn no_router_at_the_start_is_told_only_once_none_has_come_for_a_while() {
        let mut looks = Looks::new();

        assert_eq!(looks.at(0, Seen::Nothing), None);
        assert_eq!(looks.settling.look_again(), Some(AGAIN));
        assert_eq!(looks.at(4900, Seen::Nothing), None);
        assert_eq!(looks.at(5000, Seen::Nothing), Some(Event::Settled(None)));
        assert_eq!(looks.settling.look_again(), None);

        // The link comes up late.
        assert_eq!(looks.at(60_000, at(1)), Some(Event::Left));
        assert_eq!(looks.at(60_500, at(1)), Some(on(1)));
    }

    #[test]
    fn another_router_ends_the_network_at_once_and_is_told_once_it_lasts() {
        let mut looks = Looks::new();
        let _ = looks.at(0, at(1));

        assert_eq!(looks.at(1000, at(2)), Some(Event::Left));
        assert_eq!(looks.settling.look_again(), Some(AGAIN));
        assert_eq!(looks.at(1400, at(2)), None, "it may still be passing by");
        assert_eq!(looks.at(1500, at(2)), Some(on(2)));
        assert_eq!(looks.settling.look_again(), None);
    }

    #[test]
    fn a_router_out_of_sight_for_a_moment_is_no_change() {
        let mut looks = Looks::new();
        let _ = looks.at(0, at(1));

        assert_eq!(looks.at(1000, Seen::Nothing), None);
        assert_eq!(
            looks.settling.look_again(),
            Some(AGAIN),
            "it has to be looked for: nothing may tell that it stays away"
        );
        assert_eq!(looks.at(1400, at(1)), None);
        assert_eq!(looks.settling.look_again(), None);
        // A later gap counts from its own beginning.
        assert_eq!(looks.at(9000, Seen::Nothing), None);
        assert_eq!(looks.at(9400, Seen::Nothing), None);
    }

    #[test]
    fn a_router_that_stays_away_ends_the_network_and_coming_back_is_told_again() {
        let mut looks = Looks::new();
        let _ = looks.at(0, at(1));
        let _ = looks.at(1000, Seen::Nothing);

        assert_eq!(looks.at(1500, Seen::Nothing), Some(Event::Left));
        assert_eq!(looks.at(3000, at(1)), None);
        assert_eq!(looks.at(3500, at(1)), Some(on(1)));
    }

    #[test]
    fn a_network_passed_on_the_way_is_not_told() {
        let mut looks = Looks::new();
        let _ = looks.at(0, at(1));

        assert_eq!(looks.at(1000, at(2)), Some(Event::Left));
        assert_eq!(looks.at(1300, at(3)), None);
        assert_eq!(looks.at(1600, at(2)), None);
        assert_eq!(looks.at(1900, at(3)), None);
        assert_eq!(looks.at(2400, at(3)), Some(on(3)));
    }

    #[test]
    fn a_router_that_never_answers_is_none_and_is_asked_again() {
        let mut looks = Looks::new();
        let _ = looks.at(0, at(1));
        let _ = looks.at(1000, Seen::Silent);

        assert_eq!(looks.at(1500, Seen::Silent), Some(Event::Left));
        assert_eq!(looks.at(5900, Seen::Silent), None);
        assert_eq!(looks.at(6000, Seen::Silent), Some(Event::Settled(None)));
        assert_eq!(looks.settling.look_again(), Some(ASK_AGAIN));

        assert_eq!(looks.at(16_000, at(1)), Some(Event::Left));
        assert_eq!(looks.at(16_500, at(1)), Some(on(1)));
    }
}

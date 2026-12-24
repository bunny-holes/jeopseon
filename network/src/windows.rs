//! The network on Windows, from the IP Helper functions: the default routes, and the hardware address each router
//! answers ARP with. None of it takes a permission, and a service sees the same as a signed-in user.

mod sys;

use std::sync::mpsc::{self, Sender};

pub(crate) use sys::Notices;

use crate::settling::Seen;
use crate::ways::{Way, to_ask};
use crate::{Error, Event, Router, watch};

pub(crate) fn watch(events: Sender<Event>) -> Result<Notices, Error> {
    let (word, changes) = mpsc::channel();
    let notices = Notices::start(word).map_err(Error::Failed)?;
    let mut last = None;
    watch::start(move || look(&mut last), changes, events)?;
    Ok(notices)
}

/// A way out, and the router that answered at its end.
type Answered = (Way, Router);

/// Finds the router of the link this computer goes out by. Waits for the ones that do not answer, a few seconds each.
fn look(last: &mut Option<Answered>) -> Seen {
    let ways = match sys::ways() {
        Ok(ways) => to_ask(ways),
        Err(error) => {
            tracing::debug!(%error, "the routes could not be read");
            Vec::new()
        }
    };
    *last = ways
        .iter()
        .find_map(|way| Some((*way, answer(way, last.as_ref())?)));
    match last {
        Some((_, router)) => Seen::Router(*router),
        None if ways.is_empty() => Seen::Nothing,
        None => Seen::Silent,
    }
}

/// The router at the end of `way`. Windows may still have an answer from the network before, whose router had the same
/// address, so it is asked anew, but for the way it answered on last: then a word of the system is most often about
/// some other route, and asking would make Windows forget the router for a moment.
fn answer(way: &Way, last: Option<&Answered>) -> Option<Router> {
    let same =
        |(before, _): &&Answered| before.interface == way.interface && before.router == way.router;
    last.filter(same)
        .and_then(|_| sys::known(way))
        .or_else(|| sys::ask(way))
}

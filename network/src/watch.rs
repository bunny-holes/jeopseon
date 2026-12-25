//! The watch, the same on every system: look, tell what there is to tell, and wait for the system's word that something
//! may have changed.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::settling::{Seen, Settling};
use crate::tailscale::Status;
use crate::{Error, Event};

/// A change comes in many words at once, one for each route or key. This long after the first, all are looked at
/// together.
const BURST: Duration = Duration::from_millis(50);

/// Starts the watch on a thread of its own. It ends once `changes` closes, when what the system tells is let go of, or
/// once the app lets go of its end of `events`.
pub(crate) fn start(
    look: impl FnMut() -> Seen + Send + 'static,
    changes: Receiver<()>,
    events: Sender<Event>,
) -> Result<(), Error> {
    on_its_own_thread("jeopseon network", move || run(look, &changes, &events))
}

/// Starts the watch of the Tailscale here, which ends as the other does. How it is needs no time to settle: it is off
/// while a network changes and on again after, or its addresses stay as they were.
pub(crate) fn start_tailscale(
    look: impl FnMut() -> Status + Send + 'static,
    changes: Receiver<()>,
    statuses: Sender<Status>,
) -> Result<(), Error> {
    on_its_own_thread("jeopseon tailscale", move || {
        run_tailscale(look, &changes, &statuses);
    })
}

fn on_its_own_thread(name: &str, run: impl FnOnce() + Send + 'static) -> Result<(), Error> {
    thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .map(drop)
        .map_err(|error| Error::Failed(format!("the watch's thread would not start: {error}")))
}

fn run_tailscale(
    mut look: impl FnMut() -> Status,
    changes: &Receiver<()>,
    statuses: &Sender<Status>,
) {
    let mut told = None;
    loop {
        let status = look();
        if told != Some(status) {
            told = Some(status);
            // The addresses stay out of the log.
            tracing::debug!(on = matches!(status, Status::On(_)), "Tailscale changed");
            if statuses.send(status).is_err() {
                return;
            }
        }
        if !wait(changes, None) {
            return;
        }
    }
}

/// Waits for the system's word, or for `at_most` when there is a time to look again without one. Whether to look again:
/// not once the watch is over.
fn wait(changes: &Receiver<()>, at_most: Option<Duration>) -> bool {
    let word = match at_most {
        Some(after) => changes.recv_timeout(after),
        None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
    };
    match word {
        Ok(()) => {
            thread::sleep(BURST);
            while changes.try_recv().is_ok() {}
            true
        }
        Err(RecvTimeoutError::Timeout) => true,
        Err(RecvTimeoutError::Disconnected) => false,
    }
}

fn run(mut look: impl FnMut() -> Seen, changes: &Receiver<()>, events: &Sender<Event>) {
    let mut settling = Settling::new();
    loop {
        let seen = look();
        if let Some(event) = settling.see(seen, Instant::now()) {
            // Which network it is stays out of the log.
            match event {
                Event::Left => tracing::debug!("the network changed"),
                Event::Settled(router) => {
                    tracing::debug!(has_router = router.is_some(), "the network settled");
                }
            }
            if events.send(event).is_err() {
                return;
            }
        }
        if !wait(changes, settling.look_again()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::mpsc;

    use super::*;
    use crate::Router;

    fn router() -> Router {
        Router::from_claim(Ipv4Addr::new(192, 0, 2, 1), &[2, 0, 0, 0, 0, 1])
            .expect("one computer's addresses")
    }

    #[test]
    fn the_watch_tells_the_network_and_ends_with_what_the_system_tells() {
        let (word, changes) = mpsc::channel();
        let (events, told) = mpsc::channel();
        start(|| Seen::Router(router()), changes, events).expect("a thread starts");

        assert_eq!(told.recv(), Ok(Event::Settled(Some(router()))));
        word.send(()).expect("the watch still hears");
        drop(word);

        assert_eq!(
            told.recv(),
            Err(mpsc::RecvError),
            "no news, and then the end"
        );
    }

    #[test]
    fn a_word_of_the_system_makes_the_watch_look_again() {
        let (word, changes) = mpsc::channel();
        let (events, told) = mpsc::channel();
        let (looked, looks) = mpsc::channel();
        let look = move || {
            looked.send(()).expect("the test counts the looks");
            Seen::Router(router())
        };
        start(look, changes, events).expect("a thread starts");
        looks.recv().expect("a first look");
        assert_eq!(told.recv(), Ok(Event::Settled(Some(router()))));

        for _ in 0..3 {
            word.send(()).expect("the watch hears");
        }

        looks.recv().expect("another look");
        drop(word);
        assert_eq!(told.recv(), Err(mpsc::RecvError));
        // One look for the three words, or two when the first was taken before the others came.
        assert!(looks.iter().count() <= 1);
    }

    #[test]
    fn tailscale_is_told_at_the_start_and_then_only_when_it_changes() {
        let (word, changes) = mpsc::channel();
        let (statuses, told) = mpsc::channel();
        let (now, answers) = mpsc::channel();
        let (looked, looks) = mpsc::channel();
        // Each look waits for the next answer, and says that it took it.
        let look = move || {
            let status = answers.recv().expect("the test answers each look");
            looked.send(()).expect("the test counts the looks");
            status
        };
        start_tailscale(look, changes, statuses).expect("a thread starts");
        now.send(Status::Off).expect("the watch looks");
        looks.recv().expect("it looked at the start");

        for status in [Status::Off, Status::NotInstalled] {
            word.send(()).expect("the watch hears");
            now.send(status).expect("the watch looks");
            looks.recv().expect("it looked again");
        }
        drop(word);

        assert_eq!(told.recv(), Ok(Status::Off));
        assert_eq!(
            told.recv(),
            Ok(Status::NotInstalled),
            "the same again is no news"
        );
        assert_eq!(told.recv(), Err(mpsc::RecvError), "and then the end");
    }
}

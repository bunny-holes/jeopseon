//! The mdns-sd daemons under the [`Advertiser`](super::Advertiser)s and [`Browser`](super::Browser)s of this process:
//! each a thread and sockets of its own. They share one daemon while what they hold in it does not clash, and a daemon
//! ends when the last one using it is dropped.

use std::collections::HashSet;
use std::fmt::Display;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use mdns_sd::ServiceDaemon;

use crate::discovery::Error;

/// The longest a drop waits for the daemon to report it has ended, or for a goodbye to be out. Each takes a few packets.
pub(super) const END_PATIENCE: Duration = Duration::from_secs(2);

/// The daemon this process shares, while something uses it.
static SHARED: Mutex<Weak<Daemon>> = Mutex::new(Weak::new());

/// One use of an mdns-sd daemon: the process's shared daemon when what the use holds in it is free there, or else a
/// daemon of its own.
pub(super) struct Use {
    daemon: Arc<Daemon>,
    holds: String,
}

impl Use {
    /// Starts a use that holds `holds` in its daemon, such as a browse of one type. mdns-sd keeps one browse of a type
    /// and one service of a name in a daemon, and a second would take the first's place, so a use that would clash in
    /// the shared daemon gets a daemon of its own. Names are compared without regard to ASCII case, as DNS compares
    /// them.
    pub(super) fn start(holds: &str) -> Result<Self, Error> {
        let holds = holds.to_ascii_lowercase();
        let shared = shared()?;
        let daemon = if lock(&shared.held).insert(holds.clone()) {
            shared
        } else {
            tracing::debug!(%holds, "the shared mDNS daemon holds the same already: starting one of its own");
            let own = Arc::new(Daemon::start()?);
            lock(&own.held).insert(holds.clone());
            own
        };
        Ok(Self { daemon, holds })
    }

    pub(super) fn mdns(&self) -> &ServiceDaemon {
        &self.daemon.mdns
    }
}

impl Drop for Use {
    /// Frees what the use held. Dropping the last use of a daemon ends it.
    fn drop(&mut self) {
        lock(&self.daemon.held).remove(&self.holds);
    }
}

/// An mdns-sd daemon: a thread and sockets of its own, ended when it is dropped.
struct Daemon {
    mdns: ServiceDaemon,
    /// What its uses hold in it.
    held: Mutex<HashSet<String>>,
}

impl Daemon {
    fn start() -> Result<Self, Error> {
        let mdns = ServiceDaemon::new().map_err(failed)?;
        Ok(Self {
            mdns,
            held: Mutex::default(),
        })
    }
}

impl Drop for Daemon {
    /// Ends the daemon and waits until it has, so what it still had to send is out before the drop returns, even when
    /// the app quits right after.
    fn drop(&mut self) {
        let ended = match self.mdns.shutdown() {
            Ok(ended) => ended,
            Err(error) => {
                tracing::debug!(%error, "the mDNS daemon could not be asked to end");
                return;
            }
        };
        if let Err(error) = ended.recv_timeout(END_PATIENCE) {
            tracing::debug!(%error, "the mDNS daemon did not report that it ended");
        }
    }
}

/// The process's shared daemon, started when nothing uses one.
fn shared() -> Result<Arc<Daemon>, Error> {
    let mut slot = lock(&SHARED);
    if let Some(daemon) = slot.upgrade() {
        return Ok(daemon);
    }
    let daemon = Arc::new(Daemon::start()?);
    *slot = Arc::downgrade(&daemon);
    Ok(daemon)
}

/// A lock held only to read or change a few values, so one that panicked left them whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn failed(error: impl Display) -> Error {
    Error::Failed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(one: &Use, other: &Use) -> bool {
        Arc::ptr_eq(&one.daemon, &other.daemon)
    }

    #[test]
    #[ignore = "opens mDNS sockets"]
    fn uses_that_hold_different_things_share_one_daemon() {
        let browse = Use::start("browse _a._tcp.local.").expect("a daemon starts");
        let service = Use::start("service x._a._tcp.local.").expect("a daemon starts");

        assert!(same(&browse, &service));
    }

    #[test]
    #[ignore = "opens mDNS sockets"]
    fn a_use_that_would_clash_gets_a_daemon_of_its_own_until_the_first_is_dropped() {
        let first = Use::start("browse _a._tcp.local.").expect("a daemon starts");
        let other = Use::start("service x._a._tcp.local.").expect("a daemon starts");

        let second = Use::start("browse _A._tcp.local.").expect("a daemon starts");
        assert!(!same(&first, &second));

        drop(first);
        let third = Use::start("browse _a._tcp.local.").expect("a daemon starts");
        assert!(same(&other, &third));
    }

    #[test]
    #[ignore = "opens mDNS sockets"]
    fn the_shared_daemon_ends_with_its_last_use() {
        let only = Use::start("browse _a._tcp.local.").expect("a daemon starts");
        let daemon = Arc::downgrade(&only.daemon);

        drop(only);

        assert!(daemon.upgrade().is_none());
        assert!(lock(&SHARED).upgrade().is_none());
    }
}

//! The mdns-sd daemon under an [`Advertiser`](super::Advertiser) or a [`Browser`](super::Browser): a thread and sockets
//! of its own, ended when it is dropped.

use std::fmt::Display;
use std::time::Duration;

use mdns_sd::ServiceDaemon;

use super::Error;

/// The longest a drop waits for the daemon to report it has ended. Ending sends the goodbyes first, which takes a few
/// packets.
const END_PATIENCE: Duration = Duration::from_secs(2);

pub(super) struct Daemon(ServiceDaemon);

impl Daemon {
    pub(super) fn start() -> Result<Self, Error> {
        ServiceDaemon::new().map(Self).map_err(failed)
    }

    pub(super) fn mdns(&self) -> &ServiceDaemon {
        &self.0
    }
}

impl Drop for Daemon {
    /// Ends the daemon and waits until it has, so its goodbyes are out before the drop returns, even when the app quits
    /// right after.
    fn drop(&mut self) {
        let ended = match self.0.shutdown() {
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

pub(super) fn failed(error: impl Display) -> Error {
    Error::Failed(error.to_string())
}

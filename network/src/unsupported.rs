//! Where the network is not told: everywhere but macOS and Windows.

use std::sync::mpsc::Sender;

use crate::{Error, Event};

/// Never made.
pub(crate) enum Notices {}

pub(crate) fn watch(_: Sender<Event>) -> Result<Notices, Error> {
    Err(Error::Unsupported)
}

//! Where this module neither captures nor puts in input: everywhere but macOS and Windows.

use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

use super::capture::Command;
use super::emulator::{Backend, Outcome};
use super::held::Held;
use super::secure::SecureDesktop;
use super::{Edge, Error, Event, Input, Permission};

const WHERE: &str = "input is captured and put in on macOS and Windows only";

/// No permission to ask for.
pub(super) fn permitted(_: Permission) -> bool {
    true
}

pub(super) fn ask(_: Permission) {}

/// Nothing to wake.
pub(super) struct Wake;

impl Wake {
    #[expect(
        clippy::unused_self,
        reason = "the same as where there is a thread to wake"
    )]
    pub(super) fn wake(&self) {}
}

pub(super) fn capture(
    _: Vec<Edge>,
    _: Sender<Event>,
    _: Receiver<Command>,
) -> Result<(Wake, JoinHandle<()>), Error> {
    Err(Error::Unsupported(WHERE))
}

/// Never made.
pub(super) struct Emulate;

impl Emulate {
    pub(super) fn new(_: SecureDesktop) -> Result<Emulate, Error> {
        Err(Error::Unsupported(WHERE))
    }
}

impl Backend for Emulate {
    fn put(&mut self, _: Input, _: &Held) -> Outcome {
        Outcome::Refused
    }

    fn enter(&mut self, _: Edge, _: f64, _: &Held) -> Outcome {
        Outcome::Refused
    }
}

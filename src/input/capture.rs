//! The capture: watches the edges of this computer's screen, and takes its mouse and keyboard when the pointer crosses
//! one.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use super::{Edge, Error, Event, platform};

/// Whether a capture runs in this process: only one may, as the pointer it holds is the one pointer.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The target for why capture ended and, on macOS, when local motion resumed. These lines carry no key code
/// or position, so an app can show them and keep the rest of the module's lines quiet.
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    expect(dead_code, reason = "nothing is captured elsewhere")
)]
pub(crate) const ENDED: &str = "jeopseon::input::capture";

/// What the app asks of the capture's thread.
#[derive(Debug)]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    expect(dead_code, reason = "no thread takes them elsewhere")
)]
pub(crate) enum Command {
    Watch(Vec<Edge>),
    /// Release, and give the cursor back where it crossed or, with an edge, that far along it.
    Release(Option<(Edge, f64)>),
    WatchOwnInput(bool),
    /// Only macOS has a cursor to hide from behind.
    #[cfg(target_os = "macos")]
    AllowPrivateCursorHiding(bool),
    Stop,
}

/// Captures this computer's mouse and keyboard when its pointer crosses a watched edge of the screen, until the app
/// releases them or the OS takes them away. Dropping it releases them, if captured, and stops it.
///
/// It runs on a thread of its own, and tells what happens on the channel [`Capture::start`] returns: see [`Event`].
/// One capture runs in a process at a time.
pub struct Capture {
    commands: Sender<Command>,
    wake: platform::Wake,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Starts watching `edges` of this computer's screen. The receiver hears what happens, until the capture is
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] while another capture runs in this process, [`Error::Permission`] on macOS without
    /// Accessibility or Input Monitoring, [`Error::Unsupported`] where this module captures nothing,
    /// [`Error::Failed`] when the OS or the thread would not start.
    pub fn start(edges: &[Edge]) -> Result<(Capture, Receiver<Event>), Error> {
        if RUNNING.swap(true, Ordering::AcqRel) {
            return Err(Error::Invalid(
                "a capture runs already in this process; one at a time",
            ));
        }
        let (events, hearing) = mpsc::channel();
        let (commands, taking) = mpsc::channel();
        match platform::capture(edges.to_vec(), events, taking) {
            Ok((wake, thread)) => Ok((
                Capture {
                    commands,
                    wake,
                    thread: Some(thread),
                },
                hearing,
            )),
            Err(error) => {
                RUNNING.store(false, Ordering::Release);
                Err(error)
            }
        }
    }

    /// Watches `edges` from now on, in place of those it watched.
    pub fn watch(&self, edges: &[Edge]) {
        self.send(Command::Watch(edges.to_vec()));
    }

    /// Ends the capture, if captured: [`Event::Released`] follows, after gesture cancellation and the ups of what was reported down.
    pub fn release(&self) {
        self.send(Command::Release(None));
    }

    /// Ends the capture, if captured, as [`Capture::release`] does, but gives the cursor back on a display at `edge`,
    /// `along` it as [`Event::Crossed`] measures, in place of where it crossed: where the pointer comes back from
    /// another computer. `along` outside 0 to 1 is taken as the nearer end; one that is not a number gives the cursor
    /// back where it crossed.
    pub fn release_to(&self, edge: Edge, along: f64) {
        self.send(Command::Release(Some((edge, along))));
    }

    /// With `true`, tells [`Event::OwnInput`] the next time this computer's own mouse or keyboard is used while not
    /// captured; with `false`, stops watching for it.
    pub fn watch_own_input(&self, on: bool) {
        self.send(Command::WatchOwnInput(on));
    }

    /// With `true`, lets the capture hide the cursor on macOS while the app is not in front, through the window
    /// server's private connection property `SetsCursorInBackground`, as Deskflow and lan-mouse do. Apple does not
    /// document it and may change or take it away in any release: then the cursor may stay in sight where it crossed,
    /// as it does with `false`, the default. It applies from the next crossing; with `false` the property is cleared
    /// once the cursor is shown again, and dropping the capture clears it. Elsewhere it changes nothing: Windows hides
    /// the cursor under a window of this module's anyway.
    pub fn allow_private_cursor_hiding(&self, on: bool) {
        #[cfg(target_os = "macos")]
        self.send(Command::AllowPrivateCursorHiding(on));
        #[cfg(not(target_os = "macos"))]
        let _ = on;
    }

    fn send(&self, command: Command) {
        // The thread ends only when the capture is dropped, so it hears this.
        if self.commands.send(command).is_ok() {
            self.wake.wake();
        }
    }
}

impl Drop for Capture {
    /// Releases the input, if captured, and stops watching, waiting for the capture's thread.
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("the capture's thread panicked");
        }
        RUNNING.store(false, Ordering::Release);
    }
}

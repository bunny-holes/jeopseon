//! Capture and emulation of mouse, keyboard and trackpad input. Capture starts when the pointer crosses a watched
//! edge. The receiving computer puts in each input as if a person used it there.
//!
//! - [`Capture`] watches the edges of this computer's screen. When this computer's pointer crosses one it watches, it
//!   captures: the cursor is held where it crossed, this computer's mouse and keyboard reach no program here, and what
//!   the user does comes as [`Event::Input`] over a `std::sync::mpsc` channel, from a thread of its own, until the app
//!   releases it or the OS takes the input away. Every [`Event::Crossed`] is followed by one [`Event::Released`]. It
//!   says where along the edge the pointer crossed, which [`Emulator::enter`] on the other computer and
//!   [`Capture::release_to`] on the way back take, so the pointer goes on at the same place of each screen.
//! - [`Emulator`] puts in [`Input`] from another computer, from a thread of its own. It never repeats a key by itself,
//!   cancels an open gesture and posts the up of every key and button it holds on [`Emulator::release_all`],
//!   when it is dropped and when its thread unwinds. A [`Releaser`] does it from a panic hook on another thread, and says
//!   whether the thread handled it, not whether the OS let each go. With `panic = "abort"`, or when the process ends
//!   without dropping it, what it holds may stay down: see [`Releaser`]. [`Emulator::take_refused`] tells which kinds of
//!   input the OS refused, with no value of any.
//!
//! No async runtime is needed. What goes between the computers, and when control moves, stays with the app: it carries
//! the [`Input`] a capture reports to the other computer's emulator, and takes control back (with [`Capture::release`])
//! when it decides, for example on a chord of keys it watches for.
//!
//! What the other computer sends is a claim. [`Emulator::put`] drops motion and scrolling that is not finite or larger
//! than a person makes, an up for what it does not hold and a repeat of a key that is not down, and holds at most a few
//! hundred inputs in wait: beyond that, ups and gesture finishes still get in.
//!
//! Input is marked with event source user data on macOS and `dwExtraInfo` for mouse and keyboard on Windows.
//! The Windows hook skips mouse events promoted from touch. A capture recognizes marked input: the pointer it moved reaching an edge is [`Event::Reached`], never a
//! crossing, and only unmarked input is [`Event::OwnInput`].
//!
//! ```no_run
//! use jeopseon::input::{Capture, Edge, Emulator, Event, Input};
//!
//! // On the computer in control: watch the right edge.
//! let (capture, events) = Capture::start(&[Edge::Right])?;
//! // On the computer beside it: put in what comes.
//! let emulator = Emulator::start()?;
//!
//! for event in events {
//!     match event {
//!         Event::Crossed { edge, along } => {
//!             println!("captured at the {edge:?} edge");
//!             // Sent to the other computer, whose pointer comes in over its left side at the same place.
//!             emulator.enter(Edge::Left, along);
//!         }
//!         // Sent to the other computer, which puts it in.
//!         Event::Input(input) => emulator.put(input),
//!         Event::Released => {
//!             emulator.release_all();
//!             break;
//!         }
//!         _ => {}
//!     }
//! }
//! # drop(capture);
//! # Ok::<(), jeopseon::input::Error>(())
//! ```
//!
//! # On each platform
//!
//! | | macOS | Windows | Linux, iOS and the rest |
//! | --- | --- | --- | --- |
//! | Binds | Core Graphics: `core-graphics` 0.25 and `objc2-core-graphics` 0.3; the Dock tap and the window server's private `SetsCursorInBackground`, looked up at run time and used only when the app asks, in macos/sys.rs | Win32: `windows-sys` 0.61, from one file of unsafe code | Nothing: [`Error::Unsupported`] |
//! | Capture | A HID event tap and a session tap for gestures | `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks | No |
//! | [`Gesture`] | Capture and post system and app gestures | Put in each gesture as the keys and the wheel that do the same there; rotation and smart zoom do nothing | No |
//! | Cursor while captured | Held where it crossed, hidden as far as the system lets a process that may not be in front | Held in the middle of the display under a one-pixel window with an empty cursor, and confined there | No |
//! | Emulation | `CGEventPost` at the HID and session locations | `SendInput`, keys by scan code, motion as absolute moves | No |
//! | Permissions | Accessibility and Input Monitoring ([`permitted`], [`ask`]) | None | No |
//! | Input it cannot see | Keys while Secure Input is on (a password field, a terminal's secure entry) | Input for an elevated window, unless the app is elevated or has UI Access; the secure desktop (lock screen, Ctrl+Alt+Del, UAC), unless the app runs as SYSTEM in the session | No |
//!
//! Both bindings are to the OS's own interfaces; the mechanism on top (edges, what is held, repeats, marks, the bounded
//! queue) is a Rust implementation written here, after reading how other programs do it, as `docs/input.md` tells.
//! A safe binding for arbitrary event types on macOS or low-level hooks on Windows could replace the corresponding
//! calls in each platform's sys.rs. None of the bindings' types is in this module's API.
//!
//! The Mac's trackpad settings decide which swipes reach the Dock. Their event fields are undocumented. If the
//! session tap is unavailable or macOS no longer delivers those events, swipes stay here. Windows takes no touchpad input
//! from a program, so a gesture goes in there as what a Windows precision touchpad does for the same intent: a swipe
//! once the fingers lift, a pinch as Ctrl and the wheel at the pointer (`docs/input.md`, "Trackpad gestures").
//!
//! macOS: [`Capture::start`] needs Accessibility and Input Monitoring, [`Emulator::start`] needs Accessibility; each
//! returns [`Error::Permission`] when one is missing, and [`ask`] shows the system's prompt. The cursor cannot be
//! hidden by a process the system does not count as in front without a private interface, which is used only when the
//! app asks with [`Capture::allow_private_cursor_hiding`]: without it, the cursor may stay in sight where it crossed. Nor may the system keep the mouse from moving it: a cursor that a motion moves while
//! captured is put back, motion after motion, however far it ran, for as long as the capture lasts: where the cursor
//! is here never ends a capture. Secure Input is not detected; while it is on, keys stay on this
//! computer.
//!
//! Why each capture ended is one line in the log under the target `jeopseon::input::capture`, at `info`. On macOS
//! another line times local motion after release. These carry no key code or position, so an app can show them and
//! keep the module's other lines, some of which name keys, quiet.
//!
//! Windows: an emulator puts nothing into a window of a higher integrity level, and the OS does not say so. Capture and
//! emulation follow the desktop that takes input when the process may open it: a process running as SYSTEM in the
//! user's session, as a service starts one, captures and puts in on the secure desktop (the lock screen, the sign-in
//! screen, Ctrl+Alt+Del, an elevation prompt) too, and back. Another process stays on its own desktop: nothing is put
//! in or captured on the secure desktop, and a capture there ends with [`Event::Released`]. A capture that follows ends
//! with [`Event::Released`] too, since what was down stays on the desktop it left. An app running as SYSTEM leaves the
//! secure desktop to the person at this computer with [`Emulator::start_without_secure_desktop`].

mod capture;
#[cfg(any(target_os = "macos", windows, test))]
mod edge;
mod emulator;
mod gesture;
#[cfg(any(target_os = "macos", windows, test))]
mod grab;
mod held;
mod key;
#[cfg(any(windows, test))]
mod meaning;
mod queue;
mod secure;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(target_os = "macos", windows)))]
use unsupported as platform;
#[cfg(windows)]
use windows as platform;

pub use capture::Capture;
pub use emulator::{Emulator, Refused, Releaser};
pub use gesture::{Gesture, Phase, SystemMotion};
pub use key::Key;

/// The constant this module marks the input it puts in with: the macOS event source user data, the Windows
/// `dwExtraInfo`. "jeop" in ASCII.
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    expect(dead_code, reason = "nothing is put in elsewhere")
)]
const MARK: u32 = 0x6A65_6F70;

/// A mouse button.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Button {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The middle button, often the wheel pressed.
    Middle,
    /// The fourth button, which goes back in a browser.
    Back,
    /// The fifth button, which goes forward in a browser.
    Forward,
}

/// What a person did with the mouse, trackpad or keyboard of the computer in control, for the computer the pointer is on.
///
/// Distances are in points: macOS points, and on Windows physical pixels divided by the scale of the display the
/// pointer is on. Scrolling is positive away from the user (up) and to the right.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// The pointer moved by this much. Relative: the receiving computer goes on from where its own cursor is.
    Motion {
        /// To the right.
        dx: f64,
        /// Down.
        dy: f64,
    },
    /// A button went down.
    ButtonDown(Button),
    /// A button went up.
    ButtonUp(Button),
    /// A key went down, or, with `repeat`, the OS of the computer in control repeated a key held down. The receiving
    /// computer never repeats a key by itself: it puts a repeat in as the OS's own.
    KeyDown {
        /// Which key.
        key: Key,
        /// A repeat of a key already down.
        repeat: bool,
    },
    /// A key went up.
    KeyUp(Key),
    /// A wheel turned by notches, in the 120ths Windows uses: one notch is 120. A precise touchpad on Windows turns it
    /// by less.
    Wheel {
        /// To the right.
        dx: i32,
        /// Away from the user.
        dy: i32,
    },
    /// Smooth scrolling, as a touchpad or a Magic Mouse does it, in points.
    Scroll {
        /// To the right.
        dx: f64,
        /// Away from the user.
        dy: f64,
    },
    /// One step of a trackpad gesture, or a single smart zoom.
    Gesture(Gesture),
}

impl Input {
    /// What kind of input this is, with none of its values.
    pub fn kind(self) -> Kind {
        match self {
            Input::Motion { .. } => Kind::Motion,
            Input::ButtonDown(_) | Input::ButtonUp(_) => Kind::Button,
            Input::KeyDown { .. } | Input::KeyUp(_) => Kind::Key,
            Input::Wheel { .. } => Kind::Wheel,
            Input::Scroll { .. } => Kind::Scroll,
            Input::Gesture(_) => Kind::Gesture,
        }
    }
}

/// A kind of [`Input`], with none of its values: no key, no position, no amount. What an app can log or show about
/// input without saying what was typed or where the pointer went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// [`Input::Motion`], and the cursor moved in by [`Emulator::enter`].
    Motion,
    /// [`Input::ButtonDown`] and [`Input::ButtonUp`].
    Button,
    /// [`Input::KeyDown`] and [`Input::KeyUp`].
    Key,
    /// [`Input::Wheel`].
    Wheel,
    /// [`Input::Scroll`].
    Scroll,
    /// [`Input::Gesture`].
    Gesture,
}

/// A side of this computer's screen: of all its displays together, where no other display lies beyond.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Edge {
    /// The left side.
    Left,
    /// The right side.
    Right,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
}

/// What a [`Capture`] tells.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Event {
    /// This computer's own pointer crossed a watched edge, and the capture began: the cursor is held where it crossed,
    /// and what the user does comes as [`Event::Input`] until [`Event::Released`].
    Crossed {
        /// The edge it crossed.
        edge: Edge,
        /// Where along that edge, over all displays together: 0 at the top or left end, 1 at the bottom or right end.
        /// The same fraction is the same place on another computer's screen of any size, for
        /// [`Emulator::enter`] and [`Capture::release_to`].
        along: f64,
    },
    /// The pointer, moved by input this module put in, reached a watched edge. Nothing is captured. Told once each time
    /// it gets there.
    Reached {
        /// The edge it reached.
        edge: Edge,
        /// Where along that edge, as for [`Event::Crossed`].
        along: f64,
    },
    /// What the user did while captured.
    Input(Input),
    /// The capture ended: the app called [`Capture::release`], or the OS took the input away (the tap or the hooks were
    /// stopped, the desktop that takes input changed). Keys and buttons reported down and not yet up were reported up
    /// just before, and an open gesture was cancelled. The cursor is back where it crossed, or where
    /// [`Capture::release_to`] put it.
    Released,
    /// This computer's own mouse or keyboard was used, not input this module put in: a person here. Told once after
    /// each [`Capture::watch_own_input`]`(true)`, and never while captured.
    OwnInput,
}

/// A permission the OS asks the user for before a program may capture or put in input. Only macOS has them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Permission {
    /// System Settings › Privacy & Security › Accessibility: to put input in, and to hold back the input it captures.
    Accessibility,
    /// System Settings › Privacy & Security › Input Monitoring: to see the keyboard and mouse it captures.
    InputMonitoring,
}

/// Whether the OS has given this process `permission`. Always true where the OS asks for none.
///
/// macOS gives and takes Accessibility while the process runs, and this says how it is now, at the cost of an event tap
/// made and dropped: ask once a second or so, not for each event. Let go of a running [`Capture`] when it is taken away.
/// A change of Input Monitoring counts only once the process starts again, and until then this says what it was.
pub fn permitted(permission: Permission) -> bool {
    platform::permitted(permission)
}

/// Asks the OS to show its prompt for `permission`, which leads the user to System Settings. Returns at once; the user
/// answers there, and a later [`Capture::start`] or [`Emulator::start`] succeeds. Does nothing where the OS asks for
/// no permission, or when it is given already.
pub fn ask(permission: Permission) {
    platform::ask(permission);
}

/// What can go wrong in capture or emulation.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A value the app gave is wrong. Says which.
    #[error("{0}")]
    Invalid(&'static str),
    /// The OS has not given this process a permission it asks the user for. [`ask`] shows its prompt.
    #[error("the OS has not given the permission {0:?}")]
    Permission(Permission),
    /// This module does not capture or put in input on this platform. Says where it does.
    #[error("{0}")]
    Unsupported(&'static str),
    /// The OS would not start capturing or putting in input. Says what it reported.
    #[error("input failed: {0}")]
    Failed(String),
}

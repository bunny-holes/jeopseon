//! Capture on Windows: low-level keyboard and mouse hooks on a thread of their own, which waits in its message loop.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::sys::{self, Blank, Desktop, Hooked, Hooks, InputDesktop, Message, Timer};
use crate::input::capture::{Command, ENDED};
use crate::input::edge::{self, Rect};
use crate::input::emulator;
use crate::input::grab::{Grab, Raw, Verdict};
use crate::input::{Edge, Error, Event, Key, key};

/// How often the capture's thread reads the displays again, and looks whether the desktop that takes input changed.
const TICK: Duration = Duration::from_millis(250);

/// The virtual keys of Pause and Num Lock, which share the scan code 0x45: told apart by their virtual key.
const VK_PAUSE: u32 = 0x13;
const VK_NUMLOCK: u32 = 0x90;

/// Wakes the capture's thread to read the app's commands.
pub(crate) struct Wake(u32);

impl Wake {
    pub(crate) fn wake(&self) {
        if !sys::wake(self.0) {
            tracing::debug!("the capture's thread could not be woken");
        }
    }
}

pub(crate) fn capture(
    edges: Vec<Edge>,
    events: Sender<Event>,
    commands: Receiver<Command>,
) -> Result<(Wake, JoinHandle<()>), Error> {
    let (started, starting) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("jeopseon input capture".into())
        .spawn(move || run(&edges, events, &commands, &started))
        .map_err(|error| Error::Failed(format!("the capture's thread would not start: {error}")))?;
    match starting.recv() {
        Ok(Ok(id)) => Ok((Wake(id), thread)),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => {
            let _ = thread.join();
            Err(Error::Failed(
                "the capture's thread ended as it started".into(),
            ))
        }
    }
}

/// The capture's thread: sets the hooks, and waits for messages, in which Windows calls them.
fn run(
    edges: &[Edge],
    events: Sender<Event>,
    commands: &Receiver<Command>,
    started: &SyncSender<Result<u32, Error>>,
) {
    if !sys::see_physical_pixels() {
        tracing::debug!("the capture's thread could not see the displays in physical pixels");
    }
    let hooking = Rc::new(RefCell::new(Hooking {
        grab: Grab::new(edges),
        events,
        out: Vec::new(),
        displays: sys::displays(),
        held: None,
        scale: 1.0,
        blank: Blank::new(),
    }));
    let mut hooks = match hook(&hooking) {
        Ok(hooks) => Some(hooks),
        Err(why) => {
            let _ = started.send(Err(Error::Failed(why)));
            return;
        }
    };
    // The desktop this thread moved to, kept open while it is there. None while it is on the one it started on.
    let mut desktop: Option<Desktop> = None;
    let timer = Timer::start(TICK);
    if timer.is_none() {
        tracing::debug!(
            "no timer: the displays are read once, and a change of desktop goes unseen"
        );
    }
    if started.send(Ok(sys::this_thread())).is_err() {
        return;
    }
    tracing::debug!(?edges, "capturing");
    loop {
        match sys::next() {
            Message::Wake => {}
            Message::Timer => {
                hooking.borrow_mut().read_displays();
                follow(&hooking, &mut hooks, &mut desktop);
            }
            Message::Quit => {
                hooking.borrow_mut().end(Ended::Quit, None);
                break;
            }
        }
        for command in commands.try_iter() {
            let mut hooking = hooking.borrow_mut();
            match command {
                Command::Watch(edges) => hooking.grab.watch(&edges),
                Command::Release(to) => hooking.end(Ended::Released, to),
                Command::WatchOwnInput(on) => hooking.grab.watch_own_input(on),
                Command::Stop => {
                    hooking.end(Ended::Stopped, None);
                    drop(hooks);
                    tracing::debug!("capture stopped");
                    return;
                }
            }
        }
    }
    drop(hooks);
}

/// Sets this thread's hooks, which hand what they see to `hooking`.
fn hook(hooking: &Rc<RefCell<Hooking>>) -> Result<Hooks, String> {
    let in_hooks = Rc::clone(hooking);
    // A hook called while the thread is busy with its state, which cannot be, lets the event through.
    Hooks::install(move |hooked| {
        in_hooks
            .try_borrow_mut()
            .is_ok_and(|mut hooking| hooking.see(hooked))
    })
}

/// Follows the desktop that takes input. When it is another this process may open, the hooks and the blank window move
/// there: Windows moves no thread that has either on its desktop. When it is one this process may not open, the hooks
/// see none of its input, so a capture ends there rather than lose an up. Hooks that could not be set again are tried at
/// the next tick.
fn follow(
    hooking: &Rc<RefCell<Hooking>>,
    hooks: &mut Option<Hooks>,
    desktop: &mut Option<Desktop>,
) {
    match InputDesktop::now() {
        InputDesktop::Here => {}
        InputDesktop::Closed => {
            let mut hooking = hooking.borrow_mut();
            if hooking.held.is_some() {
                hooking.end(Ended::ClosedDesktop, None);
            }
        }
        InputDesktop::There(other) => {
            {
                let mut hooking = hooking.borrow_mut();
                if hooking.held.is_some() {
                    hooking.end(Ended::OtherDesktop, None);
                }
                hooking.blank = None;
            }
            *hooks = None;
            match other.enter() {
                // The desktop it was on before is closed as it is dropped here.
                Ok(entered) => {
                    *desktop = Some(entered);
                    tracing::info!("capture follows the desktop that takes input");
                }
                Err(why) => tracing::warn!(why, "capture stays on its desktop"),
            }
            hooking.borrow_mut().blank = Blank::new();
        }
    }
    if hooks.is_none() {
        *hooks = hook(hooking)
            .inspect_err(|why| tracing::warn!(why, "the hooks could not be set again"))
            .ok();
    }
}

/// What the hooks and the capture's thread share, on that thread.
struct Hooking {
    grab: Grab,
    events: Sender<Event>,
    /// What the grab says, on its way to the app.
    out: Vec<Event>,
    displays: Vec<Rect>,
    /// While captured: where the cursor is held, in the middle of the display it crossed from, and where it crossed.
    held: Option<((i32, i32), (f64, f64))>,
    /// Physical pixels to a point, on the display the cursor is held on.
    scale: f64,
    /// Hides the cursor while held, when Windows made it.
    blank: Option<Blank>,
}

impl Hooking {
    /// What to do with what a hook saw: true keeps it from the programs.
    fn see(&mut self, hooked: Hooked) -> bool {
        let (raw, marked) = match hooked {
            Hooked::Move { x, y, marked } => {
                // The cursor is where the last move left it; this one is the step from there. Windows may report a
                // point off the screen, at an edge: it stands where the cursor would stop.
                let from = sys::cursor().unwrap_or((x, y));
                let (dx, dy) = (f64::from(x - from.0), f64::from(y - from.1));
                let to = (f64::from(x), f64::from(y));
                let at = edge::onto(&self.displays, to).unwrap_or(to);
                let raw = if self.held.is_some() {
                    Raw::Motion {
                        at,
                        dx: dx / self.scale,
                        dy: dy / self.scale,
                    }
                } else {
                    Raw::Motion { at, dx, dy }
                };
                (raw, marked)
            }
            Hooked::Button {
                button,
                down,
                marked,
            } => (Raw::Button { button, down }, marked),
            Hooked::Wheel {
                delta,
                horizontal,
                marked,
            } => {
                let raw = if horizontal {
                    Raw::Wheel { dx: delta, dy: 0 }
                } else {
                    Raw::Wheel { dx: 0, dy: delta }
                };
                (raw, marked)
            }
            Hooked::Key {
                vk,
                scan,
                extended,
                up,
                marked,
            } => {
                let key = key_of(vk, scan, extended);
                (
                    Raw::Key {
                        key,
                        down: !up,
                        repeat: false,
                    },
                    marked,
                )
            }
        };
        self.grab.entries(emulator::entries());
        let verdict = self.grab.see(raw, marked, &self.displays, &mut self.out);
        self.send();
        match verdict {
            Verdict::Pass => false,
            Verdict::Swallow => true,
            Verdict::Capture { at } => {
                self.hold(at);
                true
            }
        }
    }

    fn send(&mut self) {
        for event in self.out.drain(..) {
            // The app may have stopped listening; the capture goes on until dropped.
            let _ = self.events.send(event);
        }
    }

    /// Holds the cursor in the middle of the display `at` is on, where there is room to move every way, and hides
    /// it. The hooks keep each move from it, so it stays.
    fn hold(&mut self, at: (f64, f64)) {
        let display = self
            .displays
            .iter()
            .find(|display| display.contains(at))
            .or(self.displays.first());
        let middle = display.map_or(at, Rect::middle);
        let middle = (pixel(middle.0), pixel(middle.1));
        self.scale = sys::scale(middle);
        if !sys::set_cursor(middle) {
            tracing::debug!("the cursor could not be held in the middle");
        }
        if let Some(blank) = &self.blank {
            blank.show_at(middle);
        }
        self.held = Some((middle, at));
    }

    /// Ends the capture, if captured, puts the cursor back where it crossed or, with `to`, that far along that edge,
    /// and says why it ended.
    fn end(&mut self, why: Ended, to: Option<(Edge, f64)>) {
        if self.grab.end(&mut self.out).is_some() {
            tracing::info!(target: ENDED, "the capture ended: {}", why.said());
        }
        if let Some((_, crossed)) = self.held.take() {
            let (x, y) = to
                .and_then(|(edge, along)| edge::entry(&self.displays, edge, along))
                .unwrap_or(crossed);
            if let Some(blank) = &self.blank {
                blank.hide();
            }
            if !sys::set_cursor((pixel(x), pixel(y))) {
                tracing::debug!("the cursor could not be put back");
            }
        }
        self.send();
    }

    fn read_displays(&mut self) {
        self.displays = sys::displays();
    }
}

/// Why a capture ended.
#[derive(Clone, Copy)]
enum Ended {
    /// The app released it.
    Released,
    /// The capture was dropped.
    Stopped,
    /// The thread's message loop was told to quit.
    Quit,
    /// Another desktop takes the input, one this process may open: the capture ends there and follows it.
    OtherDesktop,
    /// Another desktop takes the input, one this process may not open, as the secure desktop is to all but SYSTEM.
    ClosedDesktop,
}

impl Ended {
    fn said(self) -> &'static str {
        match self {
            Ended::Released => "the app released it",
            Ended::Stopped => "the capture was stopped",
            Ended::Quit => "the capture's thread was told to quit",
            Ended::OtherDesktop => "another desktop takes the input; following it",
            Ended::ClosedDesktop => "another desktop this process may not open takes the input",
        }
    }
}

/// The key a hook's event is, by its scan code; Pause and Num Lock by their virtual key.
fn key_of(vk: u32, scan: u32, extended: bool) -> Option<Key> {
    match vk {
        VK_PAUSE => Key::from_usage(0x48),
        VK_NUMLOCK => Key::from_usage(0x53),
        _ => {
            // A key put in by its virtual key alone comes with no scan code.
            let code = if scan == 0 {
                sys::scan_code(vk)
            } else {
                scan | if extended { 0xE000 } else { 0 }
            };
            u16::try_from(code).ok().and_then(key::from_windows)
        }
    }
}

/// A whole pixel, which a display's coordinates keep far inside an `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a display's coordinates are far inside an i32"
)]
fn pixel(value: f64) -> i32 {
    value.round() as i32
}

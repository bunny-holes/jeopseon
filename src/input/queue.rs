//! The emulator's queue: what the app put in, waiting for the emulator's thread. Bounded, and fair to ups.

use std::collections::VecDeque;
use std::sync::mpsc::SyncSender;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use super::gesture::Open;
use super::held::{Held, Pressed};
use super::{Edge, Input, Phase};

/// How many inputs wait at most. Past it, motion, scrolling and downs are dropped; ups still get in, as many as there
/// are downs in the queue or put in, so the queue never holds more than this and one up for each key and button, plus one gesture finish.
pub(crate) const CAPACITY: usize = 256;

/// What the emulator's thread is to do next.
#[derive(Debug)]
pub(crate) enum Command {
    /// Put this in.
    Put(Input),
    /// Put the cursor that far along this edge.
    Enter(Edge, f64),
    /// Let go of everything, then say so on the channel, if there is one.
    ReleaseAll(Option<SyncSender<()>>),
    /// Let go of everything and end.
    Stop,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Command>,
    /// Keys and buttons whose down got in after the last release: the ups and the repeats that may follow.
    accepted: Held,
    gesture: Open,
    /// The app dropped the emulator.
    stopped: bool,
    /// The emulator's thread let go of everything and ended.
    finished: bool,
}

#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding it leaves the queue whole: each change is one push or pop.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `input` for the emulator's thread, or drops it: past [`CAPACITY`], an up for a down that did not get
    /// in, a repeat of a key that is not down, a second down of a key without the repeat mark or of a button, or once
    /// the emulator has stopped. Motion and
    /// scrolling join the motion or scrolling just before them while it waits. Returns whether it got in.
    pub(crate) fn put(&self, input: Input) -> bool {
        let mut state = self.lock();
        if state.stopped || state.finished {
            return false;
        }
        let full = state.waiting.len() >= CAPACITY;
        match input {
            Input::Gesture(step) => {
                let finish = matches!(step.phase(), Some(Phase::Ended | Phase::Cancelled));
                if (full && !finish) || !state.gesture.accept(step) {
                    return false;
                }
            }
            Input::KeyDown { key, repeat } => {
                // A repeat is for a key that is down; a down for a key that is down is a repeat, and says so.
                if full || repeat != state.accepted.contains(Pressed::Key(key)) {
                    return false;
                }
                state.accepted.press(Pressed::Key(key));
            }
            Input::ButtonDown(button) => {
                if full || !state.accepted.press(Pressed::Button(button)) {
                    return false;
                }
            }
            Input::KeyUp(key) => {
                if !state.accepted.lift(Pressed::Key(key)) {
                    return false;
                }
            }
            Input::ButtonUp(button) => {
                if !state.accepted.lift(Pressed::Button(button)) {
                    return false;
                }
            }
            Input::Motion { .. } | Input::Wheel { .. } | Input::Scroll { .. } => {
                if let Some(Command::Put(last)) = state.waiting.back_mut()
                    && let Some(joined) = join(*last, input)
                {
                    *last = joined;
                    return true;
                }
                if full {
                    return false;
                }
            }
        }
        state.waiting.push_back(Command::Put(input));
        self.ready.notify_one();
        true
    }

    /// Adds a move of the cursor to `along` `edge`, after what waits, or drops it once the emulator has stopped. It
    /// takes the place of motion just before it, which it would undo. Returns whether it got in.
    pub(crate) fn enter(&self, edge: Edge, along: f64) -> bool {
        let mut state = self.lock();
        if state.stopped || state.finished {
            return false;
        }
        if matches!(
            state.waiting.back(),
            Some(Command::Put(Input::Motion { .. }) | Command::Enter(..))
        ) {
            state.waiting.pop_back();
        }
        state.waiting.push_back(Command::Enter(edge, along));
        self.ready.notify_one();
        true
    }

    /// Drops what waits to be put in and asks the emulator's thread to let go of everything before what comes next.
    /// `done` hears when it has; at once when the thread has ended, which let go of everything as it did.
    pub(crate) fn release_all(&self, done: Option<SyncSender<()>>) {
        let mut state = self.lock();
        if state.finished {
            if let Some(done) = done {
                // The waiting side may have given up; then nobody is to hear.
                let _ = done.try_send(());
            }
            return;
        }
        state
            .waiting
            .retain(|command| !matches!(command, Command::Put(_) | Command::Enter(..)));
        state.accepted.clear();
        state.gesture = Open::default();
        state.waiting.push_back(Command::ReleaseAll(done));
        self.ready.notify_one();
    }

    /// Drops what waits to be put in and asks the emulator's thread to let go of everything and end.
    pub(crate) fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        state
            .waiting
            .retain(|command| !matches!(command, Command::Put(_) | Command::Enter(..)));
        state.waiting.push_back(Command::Stop);
        self.ready.notify_one();
    }

    /// The next command, once there is one.
    pub(crate) fn take(&self) -> Command {
        let mut state = self.lock();
        loop {
            if let Some(command) = state.waiting.pop_front() {
                return command;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Whether the app dropped the emulator.
    #[cfg(test)]
    pub(crate) fn stopped(&self) -> bool {
        self.lock().stopped
    }

    /// The emulator's thread let go of everything and ends: tells whoever waits for a release, and takes nothing
    /// more.
    pub(crate) fn finish(&self) {
        let mut state = self.lock();
        state.finished = true;
        for command in state.waiting.drain(..) {
            if let Command::ReleaseAll(Some(done)) = command {
                let _ = done.try_send(());
            }
        }
    }
}

/// `last` and `next` as one input, when both are motion, or the same kind of scrolling.
fn join(last: Input, next: Input) -> Option<Input> {
    match (last, next) {
        (Input::Motion { dx, dy }, Input::Motion { dx: x, dy: y }) => Some(Input::Motion {
            dx: dx + x,
            dy: dy + y,
        }),
        (Input::Scroll { dx, dy }, Input::Scroll { dx: x, dy: y }) => Some(Input::Scroll {
            dx: dx + x,
            dy: dy + y,
        }),
        (Input::Wheel { dx, dy }, Input::Wheel { dx: x, dy: y }) => Some(Input::Wheel {
            dx: dx.saturating_add(x),
            dy: dy.saturating_add(y),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::{CAPACITY, Command, Queue};
    use crate::input::{Button, Edge, Input, Key};

    fn key(usage: u16) -> Key {
        Key::from_usage(usage).expect("a usage the keyboard page has")
    }

    fn down(usage: u16) -> Input {
        Input::KeyDown {
            key: key(usage),
            repeat: false,
        }
    }

    fn waiting(queue: &Queue) -> Vec<Input> {
        queue
            .lock()
            .waiting
            .iter()
            .filter_map(|command| match command {
                Command::Put(input) => Some(*input),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_up_or_a_repeat_without_its_down_is_dropped() {
        let queue = Queue::default();
        assert!(!queue.put(Input::KeyUp(key(0x04))));
        assert!(!queue.put(Input::KeyDown {
            key: key(0x04),
            repeat: true
        }));
        assert!(!queue.put(Input::ButtonUp(Button::Left)));
        assert!(queue.put(down(0x04)));
        assert!(
            !queue.put(down(0x04)),
            "a second down without the repeat mark"
        );
        assert!(queue.put(Input::KeyDown {
            key: key(0x04),
            repeat: true
        }));
        assert!(queue.put(Input::ButtonDown(Button::Left)));
        assert!(
            !queue.put(Input::ButtonDown(Button::Left)),
            "a button goes down once"
        );
        assert!(queue.put(Input::KeyUp(key(0x04))));
        assert!(!queue.put(Input::KeyUp(key(0x04))), "and up once");
    }

    #[test]
    fn after_a_release_a_late_repeat_or_up_waits_for_a_new_down() {
        let queue = Queue::default();
        let repeat = Input::KeyDown {
            key: key(0x04),
            repeat: true,
        };
        assert!(queue.put(down(0x04)));
        assert!(queue.put(Input::ButtonDown(Button::Left)));
        queue.release_all(None);
        assert!(
            !queue.put(repeat),
            "a repeat sent before the release was heard"
        );
        assert!(!queue.put(Input::ButtonUp(Button::Left)), "an up too");
        assert!(queue.put(Input::ButtonDown(Button::Left)), "a new down");
        assert!(
            queue.put(down(0x04)),
            "a new down, not taken for a second one"
        );
        assert!(queue.put(repeat), "and its repeat");
        assert!(queue.put(Input::KeyUp(key(0x04))));
    }

    #[test]
    fn motion_waiting_joins_into_one() {
        let queue = Queue::default();
        assert!(queue.put(Input::Motion { dx: 1.0, dy: 2.0 }));
        assert!(queue.put(Input::Motion { dx: 3.0, dy: -1.0 }));
        assert!(queue.put(Input::Wheel { dx: 0, dy: 120 }));
        assert!(queue.put(Input::Wheel {
            dx: 0,
            dy: i32::MAX
        }));
        assert_eq!(
            waiting(&queue),
            [
                Input::Motion { dx: 4.0, dy: 1.0 },
                Input::Wheel {
                    dx: 0,
                    dy: i32::MAX
                }
            ]
        );
    }

    #[test]
    fn a_gesture_always_gets_its_finish_and_release_forgets_its_beginning() {
        use crate::input::{Gesture, Phase};
        let step = |phase| Input::Gesture(Gesture::Magnify { phase, delta: 0.01 });
        for finish in [Phase::Ended, Phase::Cancelled] {
            let queue = Queue::default();
            assert!(queue.put(step(Phase::Began)));
            for _ in 1..CAPACITY {
                assert!(queue.put(step(Phase::Changed)));
            }
            assert!(!queue.put(step(Phase::Changed)));
            assert!(queue.put(step(finish)));
            assert!(!queue.put(step(finish)));
            assert!(!queue.put(step(Phase::Began)));
            queue.release_all(None);
            assert!(queue.put(step(Phase::Began)));
            queue.release_all(None);
            assert!(!queue.put(step(finish)));
        }
    }

    #[test]
    fn when_full_only_ups_get_in() {
        let queue = Queue::default();
        assert!(queue.put(down(0xE1)));
        for at in 0..CAPACITY - 1 {
            let button = if at % 2 == 0 {
                Input::ButtonDown(Button::Left)
            } else {
                Input::ButtonUp(Button::Left)
            };
            assert!(queue.put(button));
        }
        assert!(!queue.put(down(0x04)), "a down");
        assert!(!queue.put(Input::Wheel { dx: 0, dy: 120 }), "scrolling");
        assert!(
            !queue.put(Input::KeyDown {
                key: key(0xE1),
                repeat: true
            }),
            "a repeat"
        );
        assert!(
            queue.put(Input::KeyUp(key(0xE1))),
            "but the up of a down that got in"
        );
        assert!(queue.put(Input::ButtonUp(Button::Left)));
        assert_eq!(waiting(&queue).len(), CAPACITY + 2);
    }

    #[test]
    fn a_release_drops_what_waits_and_comes_before_what_follows() {
        let queue = Queue::default();
        assert!(queue.put(down(0x04)));
        let (done, heard) = mpsc::sync_channel(1);
        queue.release_all(Some(done));
        assert!(
            !queue.put(Input::KeyUp(key(0x04))),
            "its down is let go by the release"
        );
        assert!(queue.put(down(0x05)));
        assert!(matches!(queue.take(), Command::ReleaseAll(Some(_))));
        assert!(matches!(queue.take(), Command::Put(Input::KeyDown { .. })));
        queue.stop();
        assert!(!queue.put(down(0x06)), "stopped");
        queue.finish();
        assert!(
            heard.try_recv().is_err(),
            "the release taken is answered by the thread"
        );
        let (done, heard) = mpsc::sync_channel(1);
        queue.release_all(Some(done));
        assert!(heard.try_recv().is_ok(), "once finished, at once");
    }

    #[test]
    fn an_entry_takes_the_place_of_motion_before_it_and_a_release_drops_it() {
        let queue = Queue::default();
        assert!(queue.put(down(0x04)));
        assert!(queue.put(Input::Motion { dx: 3.0, dy: 0.0 }));
        assert!(queue.enter(Edge::Left, 0.5));
        assert!(queue.enter(Edge::Left, 0.75));
        let waiting = |queue: &Queue| {
            queue
                .lock()
                .waiting
                .iter()
                .map(|command| match command {
                    Command::Put(input) => format!("{input:?}"),
                    Command::Enter(edge, along) => format!("enter {edge:?} {along}"),
                    _ => "other".into(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            waiting(&queue),
            [format!("{:?}", down(0x04)), "enter Left 0.75".into()]
        );
        assert!(queue.put(Input::Motion { dx: 1.0, dy: 0.0 }));
        assert_eq!(waiting(&queue).len(), 3, "motion after an entry stays");
        queue.release_all(None);
        assert_eq!(waiting(&queue), ["other"]);
        queue.stop();
        assert!(!queue.enter(Edge::Top, 0.0), "stopped");
    }
}

//! The emulator: puts in what the app gives it, from a thread of its own, and lets go of all it holds when it must.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Duration;

use super::gesture::Open;
use super::held::{Held, Pressed};
use super::queue::{Command, Queue};
use super::secure::SecureDesktop;
use super::{Edge, Error, Input, Kind, platform};

/// The most a motion or a smooth scroll moves, in points, on either axis: more than a person makes between two
/// inputs, less than what would throw the pointer across any screen many times over.
const MOST_MOTION: f64 = 10_000.0;

/// The most a wheel turns in one input, in 120ths: a hundred notches.
const MOST_WHEEL: u32 = 12_000;

/// How many entries an emulator of this process has made: a capture here starts over at an edge after each, as the
/// pointer has come in anew.
static ENTRIES: AtomicU64 = AtomicU64::new(0);

/// How many entries an emulator of this process has made so far.
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    expect(dead_code, reason = "nothing is captured elsewhere")
)]
pub(crate) fn entries() -> u64 {
    ENTRIES.load(Ordering::Acquire)
}

/// Puts in the mouse and keyboard of another computer, as if a person used them here.
///
/// [`Emulator::put`] hands an input to the emulator's thread and returns at once. The thread puts it in through the
/// OS: keys by where they are, not by what they type, so the layout here decides what they type. It keeps what is
/// down, never repeats a key by itself (a repeat comes as [`Input::KeyDown`] with `repeat`), and lets go of every key
/// and button it holds, last down first up, on [`Emulator::release_all`], when the emulator is dropped, and, where
/// panics unwind, when the thread unwinds from a panic of its own. A [`Releaser`] does the same from where the emulator
/// is out of reach, a panic hook. Letting go is posting an up for each to the OS: an up the OS refuses is logged and
/// not tried again.
///
/// No up is posted when the process ends without the emulator dropped: `std::process::exit`, a signal, a crash, or a
/// panic with `panic = "abort"`, where no drop runs. To end cleanly, drop it, which returns once the ups are posted
/// and the thread has ended, or call [`Releaser::release_all`] and read its answer, before the process ends; the
/// [`Releaser`] says what a panic hook can do.
///
/// What it is given is a claim from another computer: see the [module](super) for what it drops.
pub struct Emulator {
    queue: Arc<Queue>,
    refusals: Arc<Refusals>,
    thread: Option<JoinHandle<()>>,
}

impl Emulator {
    /// Starts an emulator and its thread.
    ///
    /// # Errors
    ///
    /// [`Error::Permission`] on macOS without Accessibility, [`Error::Unsupported`] where this module puts nothing in,
    /// [`Error::Failed`] when the OS or the thread would not start.
    pub fn start() -> Result<Emulator, Error> {
        Emulator::start_with(|| platform::Emulate::new(SecureDesktop::Served))
    }

    /// Starts an emulator that leaves the secure desktop of Windows alone: the lock screen, the sign-in screen,
    /// Ctrl+Alt+Del and elevation prompts. While one of them is on the screen it puts in only the up of a key or button
    /// that was down, and refuses the rest. It is for a process running as SYSTEM, which [`Emulator::start`] serves
    /// there too. Another process never gets there, and other systems have no such desktop: there the two are the same.
    ///
    /// Windows shows elevation prompts among the windows of the apps when it is told not to dim the desktop for them. A
    /// process running as SYSTEM reaches those either way.
    ///
    /// # Errors
    ///
    /// As [`Emulator::start`].
    pub fn start_without_secure_desktop() -> Result<Emulator, Error> {
        Emulator::start_with(|| platform::Emulate::new(SecureDesktop::LeftAlone))
    }

    /// Starts an emulator whose thread puts input in through what `make` makes there.
    pub(crate) fn start_with<B, F>(make: F) -> Result<Emulator, Error>
    where
        B: Backend,
        F: FnOnce() -> Result<B, Error> + Send + 'static,
    {
        let queue = Arc::new(Queue::default());
        let refusals = Arc::new(Refusals::default());
        let (started, starting) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("jeopseon input emulator".into())
            .spawn({
                let queue = Arc::clone(&queue);
                let refusals = Arc::clone(&refusals);
                move || match make() {
                    Ok(backend) => {
                        // start waits for this, and holds the other end until it hears.
                        let _ = started.send(Ok(()));
                        run(backend, &queue, &refusals);
                    }
                    Err(error) => {
                        let _ = started.send(Err(error));
                    }
                }
            })
            .map_err(|error| {
                Error::Failed(format!("the emulator's thread would not start: {error}"))
            })?;
        match starting.recv() {
            Ok(Ok(())) => Ok(Emulator {
                queue,
                refusals,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(Error::Failed(
                    "the emulator's thread ended as it started".into(),
                ))
            }
        }
    }

    /// Puts `input` in, after what was put before. Returns at once.
    ///
    /// Dropped, with a log: motion or scrolling not finite or past what a person makes, an up for what is not down,
    /// a repeat of a key that is not down, a second down of a key without the repeat mark or of a button, and, while a
    /// few hundred inputs wait, motion, scrolling, gesture beginnings and changes, and downs.
    /// Gestures also need finite, bounded values and a matching beginning before a change or finish.
    /// A key with no code on this OS is dropped by the thread.
    pub fn put(&self, input: Input) {
        if let Err(why) = claim(input) {
            tracing::debug!(?input, why, "input dropped");
        } else if !self.queue.put(input) {
            tracing::debug!(?input, "input dropped: out of sequence or too many waiting");
        }
    }

    /// Puts the cursor on a display at `edge` of this computer's screen, `along` it as [`Event::Crossed`] measures,
    /// after what was put before: where the pointer comes in from another computer, at the same place it left that
    /// one. Returns at once. Motion still waiting before it is dropped, as this would undo it. `along` outside 0 to 1
    /// is taken as the nearer end; one that is not a number is dropped, with a log.
    ///
    /// [`Event::Crossed`]: super::Event::Crossed
    pub fn enter(&self, edge: Edge, along: f64) {
        if along.is_nan() {
            tracing::debug!(?edge, "entry dropped: not a place along the edge");
        } else if !self.queue.enter(edge, along.clamp(0.0, 1.0)) {
            tracing::debug!(?edge, "entry dropped: the emulator has stopped");
        }
    }

    /// The kinds of input the OS refused since the last call, each once, with no value of any input in it: what an app
    /// can say about input that came and was not put in, as `put` returns before the OS has it. Taking them starts
    /// the count again.
    ///
    /// Refused is what the OS turned down, or would not make an event for, a cursor it would not move in among the
    /// motions; on Windows also input that met a desktop this process may not open. Not what was dropped as a claim or as too much (those are logged), nor what has no
    /// counterpart here: a key with no code on this OS, or a gesture this OS has nothing for. Nor what an emulator that
    /// leaves the secure desktop alone kept off it. And not what the OS took
    /// without a word and let come to nothing: macOS's posting answers nothing, and Windows says nothing when input
    /// meets a window of a higher integrity level.
    pub fn take_refused(&self) -> Refused {
        self.refusals.take()
    }

    /// Cancels any open gesture and lets go of every key and button this emulator holds.
    /// What waits to be put in is dropped before handling any later input. Returns at once.
    pub fn release_all(&self) {
        self.queue.release_all(None);
    }

    /// A [`Releaser`] for this emulator.
    pub fn releaser(&self) -> Releaser {
        Releaser {
            queue: Arc::clone(&self.queue),
            thread: self.thread.as_ref().map(|thread| thread.thread().id()),
        }
    }
}

impl Drop for Emulator {
    /// Lets go of everything the emulator holds and stops its thread, waiting for it.
    fn drop(&mut self) {
        self.queue.stop();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("the emulator's thread panicked; it let go of what it held as it ended");
        }
    }
}

/// Lets go of every key and button an [`Emulator`] holds, from anywhere: a panic hook, another thread. Cloned freely;
/// it does nothing more once the emulator is dropped.
///
/// In a panic hook, it works for a panic on any thread but the emulator's own, with `panic = "unwind"` and with
/// `panic = "abort"` alike: the emulator's thread posts the ups while the hook waits, and a true answer says it did
/// before the process goes on or aborts. A panic on the emulator's own thread (in a call to the OS) runs the hook there,
/// where it cannot wait for itself and answers false at once: with unwinding, the thread posts the ups as it unwinds,
/// after the hook; with abort, no up is posted, and what it held stays down until pressed and let go on this computer.
#[derive(Clone)]
pub struct Releaser {
    queue: Arc<Queue>,
    /// The emulator's thread, which cannot wait for itself.
    thread: Option<ThreadId>,
}

impl Releaser {
    /// Asks the emulator to let go of every key and button it holds, as [`Emulator::release_all`] does, and waits at
    /// most `patience` for its thread to handle that.
    ///
    /// True: the thread has handled it, posting an up for each key and button it held; or, at once, the emulator had
    /// ended, which did the same as it ended. True does not say the OS let each go: an up the OS refuses is logged and
    /// not tried again, macOS's posting answers nothing, and Windows says nothing when input meets a window of a higher
    /// integrity level.
    ///
    /// False: not confirmed, which is not to say it failed. `patience` ran out, the call ran on the emulator's own
    /// thread (below), or that thread panicked while handling this release. The ups may still be posted after: the
    /// release waits its turn and is handled while the process lives, a thread that panicked posts them as it unwinds,
    /// and with `panic = "abort"` the thread may post some or all of them before the process ends.
    ///
    /// On the emulator's own thread, as in a panic hook for a panic there, it does not wait for itself: it returns
    /// false at once. Where panics unwind, the thread posts the ups as it unwinds; where they abort, it posts none.
    pub fn release_all(&self, patience: Duration) -> bool {
        let (done, hearing) = mpsc::sync_channel(1);
        self.queue.release_all(Some(done));
        if self.thread == Some(thread::current().id()) {
            // The thread that would let go is this one, stopped here: waiting would hold it for all of `patience`.
            return hearing.try_recv().is_ok();
        }
        hearing.recv_timeout(patience).is_ok()
    }
}

/// How an OS puts input in.
pub(crate) trait Backend {
    /// Puts `input` in. `held` is what is down once it is in: the keys whose modifiers an event carries, the
    /// buttons a motion drags with.
    fn put(&mut self, input: Input, held: &Held) -> Outcome;

    /// Moves the cursor onto a display at `edge`, `along` it (0 to 1), dragging what `held` holds down. Refused
    /// also with no display to move it onto.
    fn enter(&mut self, edge: Edge, along: f64, held: &Held) -> Outcome;
}

/// What became of an input handed to a [`Backend`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Handed to the OS. Not that it took effect: macOS's posting answers nothing.
    Posted,
    /// Nothing to put in: a key with no code on this OS, a gesture it has nothing for, scrolling still less than a
    /// unit, a repeat of a key the OS does not repeat, or what is kept off a secure desktop that is left alone.
    #[cfg_attr(
        not(any(target_os = "macos", windows, test)),
        expect(
            dead_code,
            reason = "only the OSes with emulation have nothing to put in"
        )
    )]
    Nothing,
    /// The OS refused it or would not make its event.
    Refused,
}

impl Outcome {
    /// Posted when `posted`, else refused.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn of_posting(posted: bool) -> Outcome {
        if posted {
            Outcome::Posted
        } else {
            Outcome::Refused
        }
    }
}

/// The kinds of input the OS refused, from [`Emulator::take_refused`]. It holds no value of any input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refused(u8);

impl Refused {
    const KINDS: [Kind; 6] = [
        Kind::Motion,
        Kind::Button,
        Kind::Key,
        Kind::Wheel,
        Kind::Scroll,
        Kind::Gesture,
    ];

    /// True when the OS refused nothing.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether the OS refused input of this kind.
    pub fn contains(self, kind: Kind) -> bool {
        self.0 & Refused::bit(kind) != 0
    }

    /// Each kind the OS refused, once.
    pub fn kinds(self) -> impl Iterator<Item = Kind> {
        Refused::KINDS
            .into_iter()
            .filter(move |&kind| self.contains(kind))
    }

    fn bit(kind: Kind) -> u8 {
        1 << Refused::KINDS
            .iter()
            .position(|&each| each == kind)
            .expect("every kind is in the list")
    }
}

/// What the emulator's thread found refused, until the app takes it.
#[derive(Default)]
struct Refusals(AtomicU8);

impl Refusals {
    fn note(&self, kind: Kind) {
        self.0.fetch_or(Refused::bit(kind), Ordering::Relaxed);
    }

    fn take(&self) -> Refused {
        Refused(self.0.swap(0, Ordering::Relaxed))
    }
}

/// Checks a claim of another computer: what is not finite or past what a person makes is wrong.
fn claim(input: Input) -> Result<(), &'static str> {
    match input {
        Input::Gesture(step) => step.valid().then_some(()).ok_or("gesture out of range"),
        Input::Motion { dx, dy } | Input::Scroll { dx, dy } => {
            if dx.is_finite()
                && dy.is_finite()
                && dx.abs() <= MOST_MOTION
                && dy.abs() <= MOST_MOTION
            {
                Ok(())
            } else {
                Err("motion or scrolling not finite, or past what a person makes")
            }
        }
        Input::Wheel { dx, dy } => {
            if dx.unsigned_abs() <= MOST_WHEEL && dy.unsigned_abs() <= MOST_WHEEL {
                Ok(())
            } else {
                Err("a wheel turned past what a person turns it")
            }
        }
        Input::KeyDown { .. } | Input::KeyUp(_) | Input::ButtonDown(_) | Input::ButtonUp(_) => {
            Ok(())
        }
    }
}

/// Takes commands until told to stop. However it ends, `Putting` lets go of all it holds as it is dropped.
fn run<B: Backend>(backend: B, queue: &Queue, refusals: &Refusals) {
    let mut putting = Putting {
        backend,
        held: Held::default(),
        gesture: Open::default(),
        queue,
        refusals,
    };
    loop {
        match queue.take() {
            Command::Put(input) => putting.put(input),
            Command::Enter(edge, along) => putting.enter(edge, along),
            Command::ReleaseAll(done) => {
                putting.release();
                if let Some(done) = done {
                    // Whoever asked may have stopped waiting.
                    let _ = done.try_send(());
                }
            }
            Command::Stop => return,
        }
    }
}

/// What the emulator's thread holds through the OS. Lets go of it all when dropped, on a panic too.
struct Putting<'a, B: Backend> {
    backend: B,
    held: Held,
    gesture: Open,
    queue: &'a Queue,
    refusals: &'a Refusals,
}

impl<B: Backend> Putting<'_, B> {
    /// Hands `input` to the OS, and notes a refusal for the app.
    fn hand(&mut self, input: Input) -> Outcome {
        let outcome = self.backend.put(input, &self.held);
        if outcome == Outcome::Refused {
            self.refusals.note(input.kind());
        }
        outcome
    }

    fn put(&mut self, input: Input) {
        if let Input::Gesture(step) = input {
            let mut next = self.gesture;
            if next.accept(step) {
                if self.hand(input) != Outcome::Refused {
                    self.gesture = next;
                } else if let Some(cancel) = self.gesture.cancel() {
                    tracing::warn!("the OS refused a gesture step, cancelling");
                    self.hand(Input::Gesture(cancel));
                } else {
                    tracing::debug!(?step, "the OS did not take the gesture");
                }
            }
            return;
        }
        let Some((pressed, down)) = Pressed::of(input) else {
            if self.hand(input) == Outcome::Refused {
                tracing::trace!(?input, "the OS did not take the input");
            }
            return;
        };
        if down {
            let held = self.held.contains(pressed);
            let input = match input {
                // A repeat comes marked, for a key that is down; a second down without the mark changes nothing.
                Input::KeyDown { repeat, .. } if repeat != held => {
                    tracing::debug!(
                        ?input,
                        "a repeat of a key not down, or a second down unmarked, dropped"
                    );
                    return;
                }
                Input::ButtonDown(_) if held => {
                    tracing::debug!(?input, "a second down of a button, dropped");
                    return;
                }
                _ => input,
            };
            self.held.press(pressed);
            // A repeat the OS leaves out keeps the key held; a first down that did not go in does not hold it.
            let outcome = self.hand(input);
            if outcome != Outcome::Posted && !held {
                self.held.lift(pressed);
                tracing::debug!(
                    ?input,
                    ?outcome,
                    "the OS did not take the input, or has no key for it"
                );
            }
        } else if self.held.lift(pressed) {
            if self.hand(input) == Outcome::Refused {
                tracing::warn!(?input, "the OS did not take an up");
            }
        } else {
            tracing::debug!(?input, "an up for what is not down, dropped");
        }
    }

    fn enter(&mut self, edge: Edge, along: f64) {
        // Counted first, so the capture sees it by the time it sees the pointer there.
        ENTRIES.fetch_add(1, Ordering::AcqRel);
        if self.backend.enter(edge, along, &self.held) == Outcome::Refused {
            self.refusals.note(Kind::Motion);
            tracing::debug!(?edge, "the OS did not move the cursor in");
        }
    }

    /// Lets go of everything held, last down first up.
    fn release(&mut self) {
        if let Some(cancel) = self.gesture.cancel()
            && self.hand(Input::Gesture(cancel)) == Outcome::Refused
        {
            tracing::warn!("the OS did not take a gesture cancellation");
        }
        while let Some(pressed) = self.held.pop() {
            let up = pressed.up();
            if self.hand(up) == Outcome::Refused {
                tracing::warn!(input = ?up, "the OS did not take an up");
            }
        }
    }
}

impl<B: Backend> Drop for Putting<'_, B> {
    fn drop(&mut self) {
        self.release();
        self.queue.finish();
    }
}

#[cfg(test)]
mod tests {
    use std::panic;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{Backend, Emulator, MOST_MOTION, Outcome};
    use crate::input::held::Held;
    use crate::input::{Button, Edge, Input, Key, Kind};

    // cargo test runs these tests concurrently, but a process has only one panic hook.
    static HOOK: Mutex<()> = Mutex::new(());

    /// Puts input in a list, and entries in another, and panics on a wheel.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<Input>>>, Arc<Mutex<Vec<(Edge, f64)>>>);

    impl Fake {
        fn seen(&self) -> Vec<Input> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        /// Waits until it has seen `count` inputs; a second at most.
        fn wait(&self, count: usize) -> Vec<Input> {
            let start = Instant::now();
            while self.seen().len() < count && start.elapsed() < Duration::from_secs(1) {
                thread::sleep(Duration::from_millis(1));
            }
            self.seen()
        }
    }

    impl Backend for Fake {
        fn put(&mut self, input: Input, _: &Held) -> Outcome {
            assert!(
                !matches!(input, Input::Wheel { .. }),
                "the fake OS panics on a wheel"
            );
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(input);
            Outcome::Posted
        }

        fn enter(&mut self, edge: Edge, along: f64, _: &Held) -> Outcome {
            self.1
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((edge, along));
            Outcome::Posted
        }
    }

    fn start(fake: &Fake) -> Emulator {
        let fake = fake.clone();
        Emulator::start_with(move || Ok(fake)).expect("a fake starts")
    }

    fn key(usage: u16) -> Key {
        Key::from_usage(usage).expect("a usage the keyboard page has")
    }

    fn down(usage: u16) -> Input {
        Input::KeyDown {
            key: key(usage),
            repeat: false,
        }
    }

    /// Refuses every key, scroll and entry, has nothing for a magnification, and takes the rest. Counts the inputs it
    /// was given.
    struct Refusing(Arc<AtomicUsize>);

    impl Refusing {
        /// An emulator whose OS refuses, once `inputs` were put in through it.
        fn after(inputs: &[Input], put: impl FnOnce(&Emulator)) -> Emulator {
            let given = Arc::new(AtomicUsize::new(0));
            let emulator = Emulator::start_with({
                let given = Arc::clone(&given);
                move || Ok(Refusing(given))
            })
            .expect("a fake starts");
            put(&emulator);
            for &input in inputs {
                emulator.put(input);
            }
            let start = Instant::now();
            while given.load(Ordering::Acquire) < inputs.len()
                && start.elapsed() < Duration::from_secs(1)
            {
                thread::sleep(Duration::from_millis(1));
            }
            emulator
        }
    }

    impl Backend for Refusing {
        fn put(&mut self, input: Input, _: &Held) -> Outcome {
            self.0.fetch_add(1, Ordering::Release);
            match input {
                Input::KeyDown { .. } | Input::KeyUp(_) | Input::Scroll { .. } => Outcome::Refused,
                Input::Gesture(_) => Outcome::Nothing,
                _ => Outcome::Posted,
            }
        }

        fn enter(&mut self, _: Edge, _: f64, _: &Held) -> Outcome {
            Outcome::Refused
        }
    }

    #[test]
    fn the_app_takes_each_kind_the_os_refused_once() {
        use crate::input::{Gesture, Phase};
        // The last is not refused, so all that is was noted by the time the OS is given it.
        let inputs = [
            down(0x04),
            down(0x05),
            Input::Scroll { dx: 0.0, dy: 3.0 },
            Input::Motion { dx: 1.0, dy: 0.0 },
            Input::Gesture(Gesture::Magnify {
                phase: Phase::Began,
                delta: 0.1,
            }),
        ];
        let emulator = Refusing::after(&inputs, |_| {});
        let refused = emulator.take_refused();
        assert_eq!(
            refused.kinds().collect::<Vec<_>>(),
            [Kind::Key, Kind::Scroll]
        );
        assert!(
            !refused.contains(Kind::Gesture),
            "nothing to put in is not a refusal"
        );
        assert!(
            emulator.take_refused().is_empty(),
            "taking them starts the count again"
        );
    }

    #[test]
    fn a_cursor_the_os_would_not_move_in_is_a_refused_motion() {
        let button = [Input::ButtonDown(Button::Left)];
        let emulator = Refusing::after(&button, |emulator| emulator.enter(Edge::Left, 0.5));
        assert_eq!(
            emulator.take_refused().kinds().collect::<Vec<_>>(),
            [Kind::Motion]
        );
    }

    #[test]
    fn release_and_drop_cancel_once_at_the_last_progress() {
        use crate::input::{Gesture, Phase, SystemMotion};
        let swipe = |phase, progress| {
            Input::Gesture(Gesture::System {
                phase,
                motion: SystemMotion::Vertical,
                progress,
                velocity: 0.0,
            })
        };
        let fake = Fake::default();
        let emulator = start(&fake);
        for n in [0, 3] {
            emulator.put(swipe(Phase::Began, f64::NAN));
            emulator.put(swipe(Phase::Began, 0.0));
            emulator.put(swipe(Phase::Changed, 0.25));
            fake.wait(n + 2);
            if n == 0 {
                emulator.release_all();
                emulator.put(swipe(Phase::Ended, 0.25));
            }
        }
        drop(emulator);
        assert_eq!(
            fake.seen(),
            [
                swipe(Phase::Began, 0.0),
                swipe(Phase::Changed, 0.25),
                swipe(Phase::Cancelled, 0.25)
            ]
            .repeat(2)
        );
    }

    #[test]
    fn dropping_it_lets_go_of_what_it_holds_last_down_first_up() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(down(0xE1));
        emulator.put(Input::ButtonDown(Button::Left));
        emulator.put(down(0x04));
        fake.wait(3);
        drop(emulator);
        assert_eq!(
            fake.seen(),
            [
                down(0xE1),
                Input::ButtonDown(Button::Left),
                down(0x04),
                Input::KeyUp(key(0x04)),
                Input::ButtonUp(Button::Left),
                Input::KeyUp(key(0xE1)),
            ]
        );
    }

    #[test]
    fn a_panic_where_the_app_holds_it_lets_go() {
        let fake = Fake::default();
        let watching = fake.clone();
        let app = thread::spawn(move || {
            let emulator = start(&fake);
            emulator.put(down(0x04));
            fake.wait(1);
            panic!("the app panics, holding the emulator");
        });
        assert!(app.join().is_err());
        assert_eq!(watching.seen(), [down(0x04), Input::KeyUp(key(0x04))]);
    }

    #[test]
    fn a_panic_on_its_thread_lets_go() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(down(0x04));
        emulator.put(Input::ButtonDown(Button::Right));
        let rotate = |phase| {
            Input::Gesture(crate::input::Gesture::Rotate {
                phase,
                degrees: 0.0,
            })
        };
        emulator.put(rotate(crate::input::Phase::Began));
        emulator.put(Input::Wheel { dx: 0, dy: 120 });
        let seen = fake.wait(6);
        assert_eq!(
            seen,
            [
                down(0x04),
                Input::ButtonDown(Button::Right),
                rotate(crate::input::Phase::Began),
                rotate(crate::input::Phase::Cancelled),
                Input::ButtonUp(Button::Right),
                Input::KeyUp(key(0x04)),
            ]
        );
        emulator.put(down(0x05));
        assert!(
            emulator.releaser().release_all(Duration::from_secs(1)),
            "ended, so let go"
        );
        drop(emulator);
        assert_eq!(fake.seen(), seen, "nothing more once ended");
    }

    #[test]
    fn a_releaser_lets_go_from_a_panic_hook() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(down(0x04));
        fake.wait(1);
        let releaser = emulator.releaser();
        let _guard = HOOK.lock().unwrap_or_else(PoisonError::into_inner);
        let hook = panic::take_hook();
        let app = thread::current().id();
        panic::set_hook(Box::new(move |_| {
            if thread::current().id() == app {
                releaser.release_all(Duration::from_secs(1));
            }
        }));
        let panicked = panic::catch_unwind(|| panic!("a panic the hook hears"));
        let _ = panic::take_hook();
        panic::set_hook(hook);
        assert!(panicked.is_err());
        assert_eq!(fake.seen(), [down(0x04), Input::KeyUp(key(0x04))]);
        drop(emulator);
    }

    #[test]
    fn an_entry_moves_the_cursor_in_its_turn_and_a_wrong_one_is_dropped() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(down(0x04));
        emulator.enter(Edge::Left, 0.25);
        emulator.put(Input::KeyUp(key(0x04)));
        emulator.enter(Edge::Top, f64::NAN);
        emulator.enter(Edge::Right, 3.0);
        emulator.put(down(0x05));
        assert_eq!(fake.wait(3).len(), 3);
        drop(emulator);
        assert_eq!(
            *fake.1.lock().unwrap_or_else(PoisonError::into_inner),
            [(Edge::Left, 0.25), (Edge::Right, 1.0)]
        );
    }

    #[test]
    fn it_never_repeats_by_itself_and_drops_what_has_no_down() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(Input::KeyDown {
            key: key(0x04),
            repeat: true,
        });
        emulator.put(Input::KeyUp(key(0x05)));
        emulator.put(Input::ButtonUp(Button::Middle));
        emulator.put(down(0x06));
        emulator.put(down(0x06));
        emulator.put(Input::KeyDown {
            key: key(0x06),
            repeat: true,
        });
        emulator.put(Input::KeyUp(key(0x06)));
        emulator.put(Input::Motion {
            dx: f64::NAN,
            dy: 0.0,
        });
        emulator.put(Input::Motion {
            dx: MOST_MOTION * 2.0,
            dy: 0.0,
        });
        emulator.put(Input::Scroll {
            dx: 0.0,
            dy: f64::INFINITY,
        });
        // Dropping drops what still waits: wait for it.
        fake.wait(3);
        drop(emulator);
        assert_eq!(
            fake.seen(),
            [
                down(0x06),
                Input::KeyDown {
                    key: key(0x06),
                    repeat: true
                },
                Input::KeyUp(key(0x06)),
            ]
        );
    }

    /// What a [`Gate`] was given, with the buttons and keys held as it was.
    #[derive(Clone, PartialEq, Debug)]
    struct Put {
        input: Input,
        keys: Vec<Key>,
        buttons: Vec<Button>,
    }

    /// An OS that takes each input only when the test lets it: it tells the test what it is putting in, then waits for
    /// a word to go on. So the test knows where the emulator's thread is while the app puts, releases and drops.
    struct Gate {
        entered: mpsc::Sender<Put>,
        go: mpsc::Receiver<()>,
    }

    impl Backend for Gate {
        fn put(&mut self, input: Input, held: &Held) -> Outcome {
            let put = Put {
                input,
                keys: held.keys().collect(),
                buttons: held.buttons().collect(),
            };
            // The test may have ended; then nobody hears and nobody holds the thread.
            let _ = self.entered.send(put);
            let _ = self.go.recv();
            Outcome::Posted
        }

        fn enter(&mut self, _: Edge, _: f64, _: &Held) -> Outcome {
            Outcome::Posted
        }
    }

    /// The test's side of a [`Gate`].
    struct Gatekeeper {
        entered: mpsc::Receiver<Put>,
        go: mpsc::Sender<()>,
    }

    impl Gatekeeper {
        /// What the emulator's thread is putting in now; it waits there until [`Gatekeeper::open`].
        fn next(&self) -> Put {
            self.entered
                .recv_timeout(Duration::from_secs(5))
                .expect("the emulator's thread puts something in")
        }

        fn open(&self) {
            let _ = self.go.send(());
        }

        /// Lets the thread go on, and says what it put in after, until it has nothing more.
        fn rest(&self) -> Vec<Input> {
            let mut rest = Vec::new();
            self.open();
            while let Ok(put) = self.entered.recv_timeout(Duration::from_millis(200)) {
                rest.push(put.input);
                self.open();
            }
            rest
        }
    }

    fn gated() -> (Emulator, Gatekeeper) {
        let (entered, entering) = mpsc::channel();
        let (go, going) = mpsc::channel();
        let emulator =
            Emulator::start_with(move || Ok(Gate { entered, go: going })).expect("a gate starts");
        (
            emulator,
            Gatekeeper {
                entered: entering,
                go,
            },
        )
    }

    fn repeat(usage: u16) -> Input {
        Input::KeyDown {
            key: key(usage),
            repeat: true,
        }
    }

    #[test]
    fn a_release_while_a_down_goes_in_lets_go_of_it_and_drops_what_comes_late() {
        let (emulator, gate) = gated();
        let releaser = emulator.releaser();
        emulator.put(down(0xE1));
        assert_eq!(gate.next().input, down(0xE1));
        // The thread is in the OS with the down: what the app does now waits for it.
        emulator.put(repeat(0xE1));
        emulator.put(Input::ButtonDown(Button::Left));
        emulator.release_all();
        assert!(
            !releaser.release_all(Duration::ZERO),
            "not let go while the down is still going in"
        );
        // What the other computer sent before it heard of the release comes after it.
        emulator.put(repeat(0xE1));
        emulator.put(Input::KeyUp(key(0xE1)));
        emulator.put(Input::ButtonUp(Button::Left));
        emulator.put(Input::Motion { dx: 1.0, dy: 0.0 });
        gate.open();
        assert_eq!(
            gate.next(),
            Put {
                input: Input::KeyUp(key(0xE1)),
                keys: vec![],
                buttons: vec![],
            },
            "the down is let go, and nothing that waited goes in first"
        );
        gate.open();
        assert_eq!(
            gate.next(),
            Put {
                input: Input::Motion { dx: 1.0, dy: 0.0 },
                keys: vec![],
                buttons: vec![],
            },
            "motion after the release drags nothing and carries no modifier"
        );
        assert_eq!(gate.rest(), [], "the late repeat and ups change nothing");
        assert!(
            releaser.release_all(Duration::from_secs(5)),
            "let go once the thread is free"
        );
        drop(emulator);
        assert_eq!(gate.rest(), [], "nothing held, nothing to let go");
    }

    #[test]
    fn a_drop_while_a_down_goes_in_lets_go_of_it_and_puts_in_nothing_that_waits() {
        let (emulator, gate) = gated();
        let queue = Arc::clone(&emulator.queue);
        let releaser = emulator.releaser();
        emulator.put(down(0x04));
        assert_eq!(gate.next().input, down(0x04));
        emulator.put(repeat(0x04));
        emulator.put(Input::ButtonDown(Button::Right));
        emulator.put(down(0xE0));
        let app = thread::spawn(move || drop(emulator));
        while !queue.stopped() {
            thread::yield_now();
        }
        assert_eq!(
            gate.rest(),
            [Input::KeyUp(key(0x04))],
            "only what went in is let go"
        );
        app.join()
            .expect("the drop returns once the thread has ended");
        assert!(
            releaser.release_all(Duration::ZERO),
            "ended, so let go, at once"
        );
        assert!(!queue.put(down(0x05)), "nothing more is taken");
    }

    #[test]
    fn a_releaser_from_another_thread_hears_only_once_all_is_let_go() {
        let (emulator, gate) = gated();
        emulator.put(down(0xE3));
        assert_eq!(gate.next().input, down(0xE3));
        gate.open();
        emulator.put(Input::ButtonDown(Button::Left));
        assert_eq!(gate.next().input, Input::ButtonDown(Button::Left));
        gate.open();
        emulator.put(repeat(0xE3));
        let put = gate.next();
        assert_eq!(
            put,
            Put {
                input: repeat(0xE3),
                keys: vec![key(0xE3)],
                buttons: vec![Button::Left],
            }
        );
        let releaser = emulator.releaser();
        let (heard, hearing) = mpsc::channel();
        let other = thread::spawn(move || {
            let _ = heard.send(releaser.release_all(Duration::from_secs(5)));
        });
        gate.open();
        assert_eq!(gate.next().input, Input::ButtonUp(Button::Left));
        assert!(
            hearing.try_recv().is_err(),
            "not told before the last up went in"
        );
        gate.open();
        assert_eq!(
            gate.next(),
            Put {
                input: Input::KeyUp(key(0xE3)),
                keys: vec![],
                buttons: vec![],
            }
        );
        gate.open();
        assert_eq!(
            hearing.recv_timeout(Duration::from_secs(5)),
            Ok(true),
            "told once both are up"
        );
        other.join().expect("the releaser returns");
        drop(emulator);
        assert_eq!(gate.rest(), []);
    }

    #[test]
    fn a_releaser_in_a_panic_hook_on_its_own_thread_does_not_wait_for_itself() {
        let fake = Fake::default();
        let emulator = start(&fake);
        emulator.put(down(0x04));
        fake.wait(1);
        let releaser = emulator.releaser();
        let (told, telling) = mpsc::channel();
        let _guard = HOOK.lock().unwrap_or_else(PoisonError::into_inner);
        let hook = panic::take_hook();
        panic::set_hook(Box::new(move |_| {
            if Some(thread::current().id()) != releaser.thread {
                return;
            }
            let start = Instant::now();
            let let_go = releaser.release_all(Duration::from_secs(30));
            let _ = told.send((let_go, start.elapsed()));
        }));
        // The fake OS panics on a wheel, on the emulator's own thread: the hook runs there.
        emulator.put(Input::Wheel { dx: 0, dy: 120 });
        let heard = telling.recv_timeout(Duration::from_secs(60));
        let _ = panic::take_hook();
        panic::set_hook(hook);
        let (let_go, waited) = heard.expect("the hook ran");
        assert!(
            waited < Duration::from_secs(5),
            "the hook waited {waited:?} for the thread it runs on"
        );
        assert!(
            !let_go,
            "nothing was let go yet: it is let go as the thread unwinds"
        );
        assert_eq!(
            fake.wait(2),
            [down(0x04), Input::KeyUp(key(0x04))],
            "let go as it unwound"
        );
        drop(emulator);
    }
}

//! Goes on with what an answer was the last time, while the answer is on its way.
//!
//! Some work asks one thing after another, as what it asks next goes by what it was told. Where who it asks is far away the time of the work is
//! that of the round trips, one after the other, though most of what it asks was asked before in the same words and is answered the same again.
//! So the work takes the answer of the last time ([`Past`]) for the answer now, asks all the same, and goes on at once to the next question,
//! which goes out behind the first. All of them take one round trip together.
//!
//! What is known from before is never an answer, only a guess at one. Before anything comes of the work, before anybody is told something or
//! something is changed, it waits for all the answers and looks whether each is what it was taken for ([`Ahead::begins_anew`],
//! [`Ahead::settle`]). Then the work is as good as one that waited each time: all it went by was asked after it began. When one is another, all
//! that followed from it is worth nothing, and the work begins anew. It is told then what came the first time, and asks only what it did not
//! ask yet: so a wrong guess costs no more than waiting would have.
//!
//! The answers may be of any kind, and of several: a work that asks a database and a file server has one [`Ahead`] for both, so that nothing is
//! changed in the one by a wrong guess at the other.
//!
//! ```
//! use std::sync::Arc;
//!
//! use jeopseon_ahead::{Ahead, Answer, Known, Past};
//!
//! #[derive(PartialEq)]
//! struct Text(String);
//!
//! impl Answer for Text {
//!     fn size(&self) -> usize {
//!         self.0.len()
//!     }
//! }
//!
//! /// Asks `question` of somebody far away.
//! async fn ask(question: String) -> std::io::Result<Text> {
//!     Ok(Text(question.to_uppercase()))
//! }
//!
//! async fn told(ahead: &Ahead, question: &str) -> std::io::Result<Arc<Text>> {
//!     let key = ahead.key(question);
//!     let guess = match ahead.knows(key) {
//!         Known::Told(text) => return Ok(text),
//!         Known::Guessed(text) => Some(text),
//!         Known::Nothing => None,
//!     };
//!     // Whoever really asks sends the question here, and has something of its own take what comes.
//!     let mut comes = ask(question.to_owned());
//!     if let Some(guess) = guess {
//!         match ahead.goes_by(key, &guess, comes) {
//!             Ok(()) => return Ok(guess),
//!             Err(waited_for) => comes = waited_for,
//!         }
//!     }
//!     Ok(ahead.hears(key, comes.await?))
//! }
//!
//! # futures_executor::block_on(async {
//! let past = Arc::new(Past::new(1 << 20, 1 << 16));
//! for _ in 0..2 {
//!     let ahead = Ahead::new(&past);
//!     loop {
//!         let name = told(&ahead, "who").await?;
//!         let place = told(&ahead, &name.0).await?;
//!         // Only then is it known that both are so.
//!         if !ahead.begins_anew().await {
//!             assert_eq!(place.0, "WHO");
//!             break;
//!         }
//!     }
//! }
//! # std::io::Result::Ok(())
//! # }).unwrap();
//! ```
#![forbid(unsafe_code)]

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasher as _, Hash, RandomState};
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;

/// How often in a row an answer was another than the one before until nobody goes by it any more, as one that tells the time. Somebody does again
/// once it was the same twice.
const WRONG: u8 = 2;

/// How often a work begins anew before it waits for each answer.
const TURNS: u8 = 4;

/// How many bytes an answer takes beside its own: its place on the shelf, its key and what the allocator adds. Without them as many answers could be
/// kept as somebody asks questions that have an empty one.
const PLACE: usize = 256;

/// Something that is asked for more than once.
pub trait Answer: Any + PartialEq + Send + Sync {
    /// How many bytes it takes to keep what it holds. What every answer takes is added to that.
    fn size(&self) -> usize;
}

/// An [`Answer`] of any kind.
type Something = Arc<dyn Any + Send + Sync>;

/// What tells a question from all others, and that the answer to it is a `T`. Nobody outside of the program can make two questions that are taken
/// for one another.
pub struct Key<T> {
    hash: u64,
    answer: PhantomData<fn() -> T>,
}

impl<T> Clone for Key<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Key<T> {}

impl<T> fmt::Debug for Key<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Key").field(&self.hash).finish()
    }
}

/// The answers of the last time, to all that was asked. Those nobody asked for go first when there is no room for others.
pub struct Past {
    shelves: Mutex<Shelves>,
    keys: RandomState,
    /// How many bytes one answer may have.
    largest: usize,
}

struct Shelves {
    /// What was asked for since the shelf was full the last time, and what was before that.
    recent: HashMap<u64, Kept>,
    older: HashMap<u64, Kept>,
    /// The bytes of the first, and how many it may have.
    size: usize,
    room: usize,
}

struct Kept {
    answer: Something,
    size: usize,
    /// How often in a row it was another than before.
    wrong: u8,
}

/// Takes what `mutex` holds, also when somebody panicked with it: nothing here is left half done.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl fmt::Debug for Past {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Past").finish_non_exhaustive()
    }
}

impl Shelves {
    fn take(&mut self, hash: u64) -> Option<Kept> {
        if let Some(kept) = self.recent.remove(&hash) {
            self.size -= kept.size;
            return Some(kept);
        }
        self.older.remove(&hash)
    }

    fn put(&mut self, hash: u64, kept: Kept) {
        if self.size + kept.size > self.room {
            self.older = std::mem::take(&mut self.recent);
            self.size = 0;
        }
        self.size += kept.size;
        self.recent.insert(hash, kept);
    }
}

impl Past {
    /// Keeps answers of `room` bytes together, and none of more than `largest`.
    #[must_use]
    pub fn new(room: usize, largest: usize) -> Self {
        Self {
            shelves: Mutex::new(Shelves {
                recent: HashMap::new(),
                older: HashMap::new(),
                size: 0,
                room: room / 2,
            }),
            keys: RandomState::new(),
            largest: largest.min(room / 2),
        }
    }

    /// The key of `question`, which is all that the answer depends on.
    pub fn key<T: Answer>(&self, question: &(impl Hash + ?Sized)) -> Key<T> {
        Key {
            hash: self.keys.hash_one((TypeId::of::<T>(), question)),
            answer: PhantomData,
        }
    }

    /// What was answered the last time, unless that is no guide.
    fn guess<T: Answer>(&self, key: Key<T>) -> Option<Arc<T>> {
        let mut shelves = locked(&self.shelves);
        let kept = shelves.take(key.hash)?;
        let guess = (kept.wrong < WRONG).then(|| Arc::clone(&kept.answer));
        shelves.put(key.hash, kept);
        guess?.downcast().ok()
    }

    /// Notes what was answered now.
    fn learn<T: Answer>(&self, key: Key<T>, answer: &Arc<T>) {
        let size = answer.size();
        let mut shelves = locked(&self.shelves);
        let before = shelves.take(key.hash);
        let wrong = before.map_or(0, |before| {
            if before.answer.downcast_ref() == Some(&**answer) {
                0
            } else {
                before.wrong.saturating_add(1)
            }
        });
        if size <= self.largest {
            let answer: Something = Arc::<T>::clone(answer);
            let kept = Kept {
                answer,
                size: size.saturating_add(PLACE),
                wrong,
            };
            shelves.put(key.hash, kept);
        }
    }

    fn forget<T>(&self, key: Key<T>) {
        locked(&self.shelves).take(key.hash);
    }
}

/// What is known of an answer before somebody asks for it.
#[derive(Debug)]
pub enum Known<T> {
    /// The work was told it already, or goes by it: it has the same answer whenever it asks.
    Told(Arc<T>),
    /// This is what it was the last time.
    Guessed(Arc<T>),
    /// It has to be waited for.
    Nothing,
}

/// An answer on its way. Nothing comes of it when it is what it was taken for.
type Coming = Pin<Box<dyn Future<Output = Option<Another>> + Send>>;

/// An answer that is another than it was taken for, or none at all.
struct Another {
    hash: u64,
    answer: Option<Something>,
}

/// What one work goes by.
pub struct Ahead {
    past: Arc<Past>,
    here: Mutex<Here>,
    /// The answers that somebody waits for: who else asks whether all is so waits for them too.
    coming: futures_util::lock::Mutex<FuturesUnordered<Coming>>,
}

struct Here {
    /// Whether it waits for each answer from here on.
    waits: bool,
    told: HashMap<u64, Something>,
    /// What nobody waits for yet.
    asked: Vec<Coming>,
    /// Whether an answer was another than it was taken for.
    is_wrong: bool,
    turns: u8,
}

impl fmt::Debug for Ahead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ahead").finish_non_exhaustive()
    }
}

impl Ahead {
    /// Of a work that begins, and goes by what is in the `past`.
    #[must_use]
    pub fn new(past: &Arc<Past>) -> Self {
        Self {
            past: Arc::clone(past),
            here: Mutex::new(Here {
                waits: false,
                told: HashMap::new(),
                asked: Vec::new(),
                is_wrong: false,
                turns: 0,
            }),
            coming: futures_util::lock::Mutex::new(FuturesUnordered::new()),
        }
    }

    /// As [`Past::key`].
    pub fn key<T: Answer>(&self, question: &(impl Hash + ?Sized)) -> Key<T> {
        self.past.key(question)
    }

    /// How many bytes an answer may have that is kept for the next time.
    pub fn largest(&self) -> usize {
        self.past.largest
    }

    /// Whether it still goes on before it has heard: what it is told then is not to be kept for others.
    pub fn foresees(&self) -> bool {
        !locked(&self.here).waits
    }

    /// What is known of the answer to the question of `key`.
    pub fn knows<T: Answer>(&self, key: Key<T>) -> Known<T> {
        let here = locked(&self.here);
        let told = here.told.get(&key.hash).map(Arc::clone);
        if let Some(told) = told.and_then(|told| told.downcast().ok()) {
            return Known::Told(told);
        }
        let guesses = !here.waits && here.turns < TURNS;
        let guess = guesses.then(|| self.past.guess(key)).flatten();
        guess.map_or(Known::Nothing, Known::Guessed)
    }

    /// Goes on with the `guess` at an answer that `comes`, or fails. That is only polled once somebody waits for it: the question is to be sent
    /// by then, and something else to take what comes.
    ///
    /// # Errors
    ///
    /// What `comes`, where the work waits for each answer by now ([`Self::settle`]), as something else of it may have come to that since it asked what is
    /// known: this one is to be waited for too, and [heard](Self::hears).
    pub fn goes_by<T, E, C>(&self, key: Key<T>, guess: &Arc<T>, comes: C) -> Result<(), C>
    where
        T: Answer,
        C: Future<Output = Result<T, E>> + Send + 'static,
    {
        let mut here = locked(&self.here);
        if here.waits {
            return Err(comes);
        }
        let (past, taken_for) = (Arc::clone(&self.past), Arc::clone(guess));
        let comes = async move {
            let answer = match comes.await {
                Ok(answer) if answer == *taken_for => {
                    past.learn(key, &taken_for);
                    return None;
                }
                Ok(answer) => {
                    let answer = Arc::new(answer);
                    past.learn(key, &answer);
                    Some(answer as Something)
                }
                Err(_) => {
                    past.forget(key);
                    None
                }
            };
            Some(Another {
                hash: key.hash,
                answer,
            })
        };
        here.told
            .insert(key.hash, Arc::<T>::clone(guess) as Something);
        here.asked.push(Box::pin(comes));
        Ok(())
    }

    /// Notes an answer that was waited for.
    pub fn hears<T: Answer>(&self, key: Key<T>, answer: T) -> Arc<T> {
        let answer = Arc::new(answer);
        self.past.learn(key, &answer);
        let mut here = locked(&self.here);
        if !here.waits {
            here.told
                .insert(key.hash, Arc::<T>::clone(&answer) as Something);
        }
        answer
    }

    /// Waits until all that the work went by is known, and tells whether all of it is so.
    pub async fn sure(&self) -> bool {
        let mut coming = self.coming.lock().await;
        // Who goes away in the middle leaves them there for the next.
        coming.extend(std::mem::take(&mut locked(&self.here).asked));
        while let Some(came) = coming.next().await {
            let Some(Another { hash, answer }) = came else {
                continue;
            };
            let mut here = locked(&self.here);
            here.is_wrong = true;
            match answer {
                Some(answer) => here.told.insert(hash, answer),
                // It is asked again, and whoever waits hears then why there is none.
                None => here.told.remove(&hash),
            };
        }
        !locked(&self.here).is_wrong
    }

    /// The same for one who changes something then: from here on each answer is waited for, and what was told before counts no more.
    pub async fn settle(&self) -> bool {
        loop {
            if !self.sure().await {
                return false;
            }
            let mut here = locked(&self.here);
            // Unless something was asked meanwhile.
            if here.asked.is_empty() {
                here.waits = true;
                here.told.clear();
                return true;
            }
        }
    }

    /// Waits as [`Self::sure`] does at the end of the work, and tells whether that has to begin anew, as something was another than it went by. What
    /// it was told by now it is told again then.
    pub async fn begins_anew(&self) -> bool {
        self.sure().await;
        let mut here = locked(&self.here);
        here.turns = here.turns.saturating_add(1);
        std::mem::take(&mut here.is_wrong)
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};
    use std::task::{Context, Waker};

    use futures_executor::block_on;

    use super::*;

    impl Answer for String {
        fn size(&self) -> usize {
            self.len()
        }
    }

    impl Answer for u8 {
        fn size(&self) -> usize {
            1
        }
    }

    /// With room for ten of the largest.
    fn past() -> Past {
        Past::new(10 * (100 + PLACE), 100)
    }

    fn text(text: &str) -> Arc<String> {
        Arc::new(text.to_owned())
    }

    #[test]
    fn what_is_another_each_time_is_no_guide() {
        let past = past();
        let key = past.key("time");
        assert_eq!(past.guess(key), None);
        for (now, guess) in [
            ("a", Some("a")),
            ("a", Some("a")),
            ("b", Some("b")),
            ("c", None),
            ("d", None),
            ("d", Some("d")),
        ] {
            past.learn(key, &text(now));
            assert_eq!(past.guess(key), guess.map(text), "{now}");
        }
    }

    #[test]
    fn what_nobody_asked_for_goes_when_there_is_no_room() {
        let past = past();
        let [first, second, last] = ["first", "second", "last"].map(|name| past.key(name));
        let large = text(&"a".repeat(100));
        past.learn(first, &large);
        past.learn(second, &large);
        for other in 0..9 {
            assert_eq!(past.guess(first), Some(Arc::clone(&large)), "{other}");
            past.learn(past.key(&other), &large);
        }
        assert_eq!(past.guess(second), None);
        // One that is too large is not kept, nor is what it was before.
        past.learn(last, &text("small"));
        past.learn(last, &text(&"a".repeat(101)));
        assert_eq!(past.guess(last), None);
    }

    #[test]
    fn answers_of_nothing_take_room_too() {
        let past = past();
        for question in 0..10_000 {
            past.learn(past.key(&question), &text(""));
        }
        let shelves = locked(&past.shelves);
        assert!(shelves.recent.len() + shelves.older.len() <= 10 * (100 + PLACE) / PLACE);
    }

    /// Asks for `question`, whose answer is `now`, or none.
    fn ask<T: Answer + Clone>(ahead: &Ahead, question: &str, now: Option<T>) -> Option<T> {
        let key = ahead.key(question);
        let told = match ahead.knows(key) {
            Known::Told(told) => told,
            Known::Guessed(guess) => {
                let comes = ready(now.ok_or("nobody answers"));
                assert!(ahead.goes_by(key, &guess, comes).is_ok());
                guess
            }
            Known::Nothing => ahead.hears(key, now?),
        };
        Some(told.as_ref().clone())
    }

    fn said(ahead: &Ahead, question: &str, now: &str) -> String {
        ask(ahead, question, Some(now.to_owned())).unwrap_or_default()
    }

    #[test]
    fn who_went_by_what_is_not_so_begins_anew_with_what_came() {
        let past = Arc::new(past());
        let first = Ahead::new(&past);
        assert_eq!(said(&first, "1", "a"), "a");
        assert_eq!(said(&first, "2", "b"), "b");
        assert!(!block_on(first.begins_anew()));

        let next = Ahead::new(&past);
        assert_eq!(said(&next, "1", "a"), "a");
        assert_eq!(said(&next, "2", "c"), "b");
        assert!(!block_on(next.sure()) && block_on(next.begins_anew()));
        // It is told what came, and asks nothing twice.
        assert_eq!(said(&next, "1", "z"), "a");
        assert_eq!(said(&next, "2", "z"), "c");
        assert!(block_on(next.sure()) && !block_on(next.begins_anew()));

        // Who changes something hears each time.
        let last = Ahead::new(&past);
        assert_eq!(said(&last, "1", "a"), "a");
        assert!(block_on(last.settle()) && !last.foresees());
        assert_eq!(said(&last, "1", "d"), "d");
        assert_eq!(said(&last, "1", "e"), "e");
    }

    #[test]
    fn answers_of_all_kinds_count_together() {
        let past = Arc::new(past());
        let first = Ahead::new(&past);
        assert_eq!(said(&first, "1", "a"), "a");
        // The same words, asked of another.
        assert_eq!(ask(&first, "1", Some(1_u8)), Some(1));

        let next = Ahead::new(&past);
        assert_eq!(said(&next, "1", "a"), "a");
        assert_eq!(ask(&next, "1", Some(2_u8)), Some(1));
        assert!(!block_on(next.settle()) && block_on(next.begins_anew()) && next.foresees());
        assert_eq!(ask(&next, "1", None), Some(2_u8));
        assert!(block_on(next.settle()) && !block_on(next.begins_anew()));
    }

    #[test]
    fn who_was_about_to_guess_waits_once_the_work_settled() {
        let past = Arc::new(past());
        said(&Ahead::new(&past), "1", "a");
        let ahead = Ahead::new(&past);
        let key = ahead.key("1");
        let Known::Guessed(guess) = ahead.knows::<String>(key) else {
            panic!("it is known from before");
        };
        assert!(block_on(ahead.settle()));
        // Something else of the work has changed something by now, which is not to be done once more for a wrong guess.
        let comes = ready(Ok::<_, ()>("b".to_owned()));
        let comes = ahead.goes_by(key, &guess, comes).expect_err("it waits");
        assert_eq!(block_on(comes).as_deref(), Ok("b"));
        assert!(!block_on(ahead.begins_anew()));
    }

    #[test]
    fn what_has_no_answer_any_more_is_guessed_at_once() {
        let past = Arc::new(past());
        said(&Ahead::new(&past), "1", "a");
        let ahead = Ahead::new(&past);
        assert_eq!(ask(&ahead, "1", None::<String>), Some("a".to_owned()));
        assert!(!block_on(ahead.sure()) && block_on(ahead.begins_anew()));
        assert_eq!(ask(&ahead, "1", None::<String>), None);
        let next = Ahead::new(&past);
        assert!(matches!(
            next.knows::<String>(past.key("1")),
            Known::Nothing
        ));
    }

    #[test]
    fn who_is_wrong_each_time_waits_in_the_end() {
        let past = Arc::new(past());
        let ahead = Ahead::new(&past);
        for turn in 0..TURNS {
            let question = turn.to_string();
            said(&Ahead::new(&past), &question, "before");
            assert_eq!(said(&ahead, &question, "now"), "before", "{turn}");
            assert!(!block_on(ahead.sure()) && block_on(ahead.begins_anew()));
        }
        said(&Ahead::new(&past), "last", "before");
        assert_eq!(said(&ahead, "last", "now"), "now");
    }

    #[test]
    fn who_goes_away_while_it_waits_leaves_nothing_unseen() {
        let past = Arc::new(past());
        said(&Ahead::new(&past), "1", "a");
        let ahead = Ahead::new(&past);
        let key = ahead.key("1");
        let comes = pending::<Result<_, ()>>();
        assert!(ahead.goes_by(key, &text("a"), comes).is_ok());
        {
            let sure = std::pin::pin!(ahead.sure());
            let polled = sure.poll(&mut Context::from_waker(Waker::noop()));
            assert!(polled.is_pending());
        }
        // What nobody has heard of is not known to be so.
        let sure = std::pin::pin!(ahead.sure());
        let polled = sure.poll(&mut Context::from_waker(Waker::noop()));
        assert!(polled.is_pending());
    }
}

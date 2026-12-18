//! Check a continuous stroke on one Mac, without a peer or synthetic input. Run by hand, not by the test suite.

#[cfg(not(target_os = "macos"))]
fn main() -> Result<(), &'static str> {
    Err("This check needs a Mac desktop.")
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    mac::run()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::io::{self, Write};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    use jeopseon::input::{Capture, Edge, Event, Input};
    use objc2_core_graphics::CGEvent;

    const LIMIT: Duration = Duration::from_millis(500);

    fn cursor_x() -> Result<f64, &'static str> {
        let event = CGEvent::new(None).ok_or("could not read the cursor")?;
        Ok(CGEvent::location(Some(&event)).x)
    }

    /// The deadline applies to the whole hold, even when the pointer keeps going outwards.
    fn reverse(capture: &Capture, events: &Receiver<Event>) -> Result<Instant, &'static str> {
        let deadline = Instant::now() + LIMIT;
        let mut requested = None;
        capture.watch(&[]);
        capture.watch_own_input(true);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(left) {
                Ok(Event::Input(Input::Motion { dx, .. })) => {
                    if dx < 0.0 && requested.is_none() {
                        requested = Some(Instant::now());
                        capture.release();
                    }
                }
                Ok(Event::Released) => return requested.ok_or("capture ended before reversal"),
                _ => break,
            }
        }
        Err("stroke interrupted or timed out; no sample")
    }

    pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut out = io::stdout();
        writeln!(
            out,
            "One stroke: reach the right edge, then slide left without lifting your finger.\n\
             Use only the trackpad. The edge captures mouse and keyboard for up to half a second."
        )?;
        let (capture, events) = Capture::start(&[])?;
        capture.allow_private_cursor_hiding(true);
        capture.watch(&[Edge::Right]);
        if !matches!(
            events.recv_timeout(Duration::from_secs(15)),
            Ok(Event::Crossed {
                edge: Edge::Right,
                ..
            })
        ) {
            return Err("no right-edge crossing; no sample".into());
        }
        let edge = cursor_x()?;
        let requested = reverse(&capture, &events)?;
        let released = Instant::now();
        // OwnInput can precede the window server moving the cursor. Check both, never log the position.
        if events.recv_timeout(LIMIT) != Ok(Event::OwnInput) {
            return Err("no local input within 500 ms of release".into());
        }
        let first = released.elapsed();
        while edge - cursor_x()? < 1.0 {
            if released.elapsed() >= LIMIT {
                return Err("local input arrived but no leftward motion within 500 ms".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let moved = released.elapsed();
        drop(capture);
        writeln!(
            out,
            "Request to release: {:.2?}. From release: first local input {:.2?}, cursor moved left {:.2?}.",
            released.duration_since(requested),
            first,
            moved
        )?;
        Ok(())
    }
}

//! macOS: an event tap and Core Graphics' events, through the safe bindings `core-graphics` (the tap, the displays,
//! the cursor) and `objc2-core-graphics` (the permissions, the event source, the events put in). The only unsafe code
//! is in `sys.rs`: the Dock's event types, which need a separate session tap through `objc2-core-graphics`, and the
//! window server's private property for hiding the cursor from behind, used only when the app asks.

mod capture;
mod cursor;
mod emulate;
mod gesture;
mod hold;
mod sys;

use std::time::{Duration, Instant};

use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult,
};
use objc2_core_graphics::{
    CGEvent, CGPreflightListenEventAccess, CGRequestListenEventAccess, CGRequestPostEventAccess,
};

pub(super) use capture::{Wake, capture};
pub(super) use emulate::Emulate;

use super::Permission;
use super::edge::Rect;

/// How long the displays read last are taken as they are: a display added or moved shows within this.
const DISPLAYS_STALE: Duration = Duration::from_secs(1);

/// The cursor in global points. Reading it does not post an event.
fn pointer() -> Option<(f64, f64)> {
    let event = CGEvent::new(None)?;
    let at = CGEvent::location(Some(&event));
    Some((at.x, at.y))
}

/// Compare the crossing and the cursor to within a point: the system can round fractional locations.
fn same_point((x, y): (f64, f64), at: (f64, f64)) -> bool {
    (x - at.0).abs() < 1.0 && (y - at.1).abs() < 1.0
}

/// Accessibility is the permission to post events and to hold them back, Input Monitoring the permission to listen to
/// them.
///
/// The preflight calls go on saying what was so when this process started. For Input Monitoring that is what it has: the
/// system applies a change once the process has ended. Accessibility comes and goes while the process runs.
pub(super) fn permitted(permission: Permission) -> bool {
    match permission {
        Permission::Accessibility => gives_a_tap_that_holds_back(),
        Permission::InputMonitoring => CGPreflightListenEventAccess(),
    }
}

/// Whether the system gives this process a tap that may hold events back, which it decides anew each time. The tap is
/// dropped at once. It is for a tablet's pen that comes near or leaves, so hardly ever does an event wait for it.
fn gives_a_tap_that_holds_back() -> bool {
    CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::TailAppendEventTap,
        CGEventTapOptions::Default,
        vec![CGEventType::TabletProximity],
        |_, _, _| CallbackResult::Keep,
    )
    .is_ok()
}

pub(super) fn ask(permission: Permission) {
    // Each says whether the permission is given already; the user's answer comes later, in System Settings.
    let _ = match permission {
        Permission::Accessibility => CGRequestPostEventAccess(),
        Permission::InputMonitoring => CGRequestListenEventAccess(),
    };
}

/// The active displays, in global points with the origin at the top left of the main display.
#[derive(Default)]
struct Displays {
    rects: Vec<Rect>,
    read: Option<Instant>,
}

impl Displays {
    fn get(&mut self) -> &[Rect] {
        if self
            .read
            .is_none_or(|read| read.elapsed() >= DISPLAYS_STALE)
        {
            match CGDisplay::active_displays() {
                Ok(ids) => {
                    self.rects = ids
                        .into_iter()
                        .map(|id| {
                            let bounds = CGDisplay::new(id).bounds();
                            Rect {
                                x: bounds.origin.x,
                                y: bounds.origin.y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                            }
                        })
                        .collect();
                }
                Err(error) => tracing::debug!(error, "the displays could not be read"),
            }
            self.read = Some(Instant::now());
        }
        &self.rects
    }
}

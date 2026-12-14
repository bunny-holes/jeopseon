//! The safe tap in `core-graphics` takes a closed event enum with no Dock control value. Use the open
//! event type of `objc2-core-graphics` for the session tap, on the same run loop as the HID tap.
#![expect(
    unsafe_code,
    reason = "no safe event tap binding for the Dock's event types and a Rust callback"
)]

use std::ffi::c_void;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::rc::Rc;

use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType,
};

use super::gesture::{Session, read};

const GESTURE: u32 = 29;
const DOCK_CONTROL: u32 = 30;

pub(super) fn ticks() -> u64 {
    unsafe extern "C" {
        fn mach_absolute_time() -> u64;
    }
    // SAFETY: the system clock takes no arguments and is available on every supported Mac.
    unsafe { mach_absolute_time() }
}

/// The port and source stop delivering before the last reference to the callback goes away.
pub(super) struct Tap<F> {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    _callback: Rc<F>,
}

impl<F> Drop for Tap<F> {
    fn drop(&mut self) {
        self.source.invalidate();
        self.port.invalidate();
    }
}

impl<F: Fn(Session) -> bool + 'static> Tap<F> {
    pub(super) fn listen(filter: F) -> Option<Self> {
        let run_loop = CFRunLoop::current()?;
        let callback = Rc::new(filter);
        // SAFETY: the callback borrows the Rc's stable allocation. Only this thread runs the source.
        // Tap stays on it and invalidates the source and port before dropping the Rc, even on unwind.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                (1 << DOCK_CONTROL) | (1 << GESTURE),
                Some(receive::<F>),
                Rc::as_ptr(&callback).cast_mut().cast(),
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        let tap = Self {
            port,
            source,
            _callback: callback,
        };
        // SAFETY: Core Foundation's default mode is an immutable process-lifetime constant.
        run_loop.add_source(Some(&tap.source), unsafe { kCFRunLoopDefaultMode });
        tap.enable();
        Some(tap)
    }

    pub(super) fn enable(&self) {
        CGEvent::tap_enable(&self.port, true);
    }
}

unsafe extern "C-unwind" fn receive<F: Fn(Session) -> bool>(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    context: *mut c_void,
) -> *mut CGEvent {
    let swallow = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: listen registered this exact F and keeps it alive until the source is invalidated.
        let filter = unsafe { &*context.cast::<F>() };
        let message = match kind {
            CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                Session::Disabled
            }
            _ => {
                // SAFETY: Quartz owns the incoming event for this call. Only borrow it for field reads.
                let Some(message) = read(kind.0, unsafe { event.as_ref() }) else {
                    return false;
                };
                message
            }
        };
        filter(message)
    }));
    if matches!(swallow, Ok(true)) {
        ptr::null_mut()
    } else {
        event.as_ptr()
    }
}

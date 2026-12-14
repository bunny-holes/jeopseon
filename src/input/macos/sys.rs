//! The only unsafe code of input on macOS, for two things no crate binds safely.
//!
//! The session tap for the Dock's event types: the safe tap in `core-graphics` takes a closed event enum with no Dock
//! control value, so this one uses the open event type of `objc2-core-graphics`, on the same run loop as the HID tap.
//!
//! The window server's private connection property `SetsCursorInBackground`, which lets this process hide the cursor
//! while another program is in front. Apple does not document it and nothing binds it: its two calls are looked up at
//! run time, so a macOS without them still loads, and used only when the app asks. What could replace it: a public
//! call that hides the cursor for a process that is not in front, if Apple adds one.
#![expect(
    unsafe_code,
    reason = "no safe event tap binding for the Dock's event types and a Rust callback, and the window server's \
              private calls have no binding; each call says why it is sound"
)]

use std::ffi::{CStr, c_char, c_void};
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::OnceLock;

use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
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

/// The window server's connection of this process.
type DefaultConnection = unsafe extern "C" fn() -> i32;

/// Sets a property of a connection, for a connection: an error code, zero on success.
type SetConnectionProperty = unsafe extern "C" fn(i32, i32, CFStringRef, CFTypeRef) -> i32;

/// `dlsym`'s handle that searches every image loaded (`RTLD_DEFAULT`, which `dlfcn.h` defines as -2).
const EVERY_IMAGE: *mut c_void = std::ptr::without_provenance_mut(usize::MAX - 1);

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

struct Calls {
    connection: DefaultConnection,
    set: SetConnectionProperty,
}

/// The calls, looked up once; `None` when this macOS has either no longer.
fn calls() -> Option<&'static Calls> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let connection = look_up(c"_CGSDefaultConnection")?;
            let set = look_up(c"CGSSetConnectionProperty")?;
            // SAFETY: both are functions of the window server, loaded with Core Graphics, of these signatures: a
            // connection id is a 32-bit integer, and the setter takes two of them, a CFString and a CF object, and
            // returns a 32-bit error code. Deskflow and lan-mouse call them so.
            let calls = unsafe {
                Calls {
                    connection: std::mem::transmute::<*mut c_void, DefaultConnection>(connection),
                    set: std::mem::transmute::<*mut c_void, SetConnectionProperty>(set),
                }
            };
            Some(calls)
        })
        .as_ref()
}

fn look_up(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: `name` is a nul-terminated string that outlives the call; `dlsym` only reads it, and returns null when
    // no image loaded has the symbol.
    let found = unsafe { dlsym(EVERY_IMAGE, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// Sets (`true`) or clears the property on this process's connection. Says whether the window server took it: false
/// too when this macOS has no such calls.
pub(crate) fn sets_cursor_in_background(on: bool) -> bool {
    let Some(calls) = calls() else {
        tracing::debug!("this macOS has no SetsCursorInBackground");
        return false;
    };
    let key = CFString::from_static_string("SetsCursorInBackground");
    let value = if on {
        CFBoolean::true_value()
    } else {
        CFBoolean::false_value()
    };
    // SAFETY: the connection call takes nothing and returns this process's connection, made on first use. The setter
    // reads the key and the value, both live for the whole call, and retains what it keeps.
    unsafe {
        let connection = (calls.connection)();
        (calls.set)(
            connection,
            connection,
            key.as_concrete_TypeRef(),
            value.as_CFTypeRef(),
        ) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::calls;

    /// Looks the calls up only, and sets nothing: this macOS has them.
    #[test]
    #[ignore = "asks the real window server's private calls"]
    fn the_calls_are_found() {
        assert!(calls().is_some());
    }
}

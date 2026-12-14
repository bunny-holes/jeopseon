//! The window server's private connection property `SetsCursorInBackground`, which lets this process hide the cursor
//! while another program is in front. Apple does not document it and nothing binds it: its two calls are looked up at
//! run time, so a macOS without them still loads, and called here, the only unsafe code of input on macOS. What could
//! replace it: a public call that hides the cursor for a process that is not in front, if Apple adds one.
#![expect(
    unsafe_code,
    reason = "the window server's private calls have no binding; each call says why it is sound"
)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};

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

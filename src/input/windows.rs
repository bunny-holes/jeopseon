//! Windows: low-level hooks on a thread of their own, the cursor, `SendInput` and touch injection, through `windows-sys`. Its calls are
//! all in `sys.rs`, the platform's one file of unsafe code; the rest is safe.

mod capture;
mod emulate;
mod sys;
mod touch;

pub(super) use capture::{Wake, capture};
pub(super) use emulate::Emulate;

use super::Permission;

/// Windows asks the user for no permission to capture or put in input.
pub(super) fn permitted(_: Permission) -> bool {
    true
}

pub(super) fn ask(_: Permission) {}

//! The only unsafe code here: a program is started in a session of its own.
//!
//! The standard library can do that too, but not in a stable release yet. With `CommandExt::setsid`
//! (rust-lang/rust#105376) this file goes.
#![expect(
    unsafe_code,
    reason = "what a new process does before it becomes the program is unsafe to choose, and the standard library has \
              no stable way to give it a session of its own"
)]

use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::Command;

use nix::unistd::setsid;

/// Has the program start in a session and a process group of its own. A session begins without a terminal.
pub(super) fn in_a_session_of_its_own(program: &mut Command) {
    let leave = || setsid().map(drop).map_err(io::Error::from);
    // SAFETY: the new process has one thread of the app and all of its locks, held or not, so nothing may be done in it
    // that takes one, and asking for memory does. `setsid` is a system call that POSIX allows there, and an error of it
    // is a number.
    unsafe { program.pre_exec(leave) };
}

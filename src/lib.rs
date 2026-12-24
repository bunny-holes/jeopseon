//! 접선 (*jeopseon*): the mechanisms the adapters of several apps share, beside each app's core.
//!
//! Each module wraps one proven crate behind jeopseon's own types, and is turned on by the Cargo feature of its name.
//! The ports, the traits that say what an app needs, stay in each app's core; an app uses a module inside the adapter
//! behind its own port. The README says how the modules are built and the contract every one of them keeps.
//!
//! | Module | Feature | Wraps |
//! | --- | --- | --- |
//! | [`discovery`] | `discovery` | `mdns-sd`; on iOS, `astro-dnssd`: tell the network about a service, and find the services of one type |
//! | [`input`] | `input` | Core Graphics on macOS, Win32 on Windows, with a Rust implementation written here: capture this computer's mouse and keyboard at an edge of its screen, and put in another computer's |
//! | [`remote_desktop`] | `remote_desktop` | Windows via `windows` to check and enable incoming Remote Desktop connections |
//! | [`tray`] | `tray` | AppKit on macOS and Win32 on Windows, with a Rust implementation written here to place and update a status icon and report clicks and menu choices |

#[cfg(feature = "discovery")]
pub mod discovery;
#[cfg(feature = "input")]
pub mod input;
#[cfg(feature = "remote_desktop")]
pub mod remote_desktop;
#[cfg(feature = "tray")]
pub mod tray;

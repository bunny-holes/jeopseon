//! 접선 (*jeopseon*): the mechanisms the adapters of several apps share, beside each app's core.
//!
//! Each module wraps one proven crate behind jeopseon's own types, and is turned on by the Cargo feature of its name.
//! The ports, the traits that say what an app needs, stay in each app's core; an app uses a module inside the adapter
//! behind its own port. The README says how the modules are built and the contract every one of them keeps.
//!
//! | Module | Feature | Wraps |
//! | --- | --- | --- |
//! | [`discovery`] | `discovery` | `mdns-sd`; on iOS, `astro-dnssd`: tell the network about a service, and find the services of one type |

#[cfg(feature = "discovery")]
pub mod discovery;

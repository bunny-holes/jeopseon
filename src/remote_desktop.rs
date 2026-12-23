//! Check whether this computer accepts Remote Desktop connections and turn that on.
//!
//! [`state`] and [`enable`] run to completion on the calling thread. The app chooses the thread,
//! when to check, and the order of calls. Serialize changes and enable only on trusted networks.
//! No session is opened. This checks local settings, not reachability from a particular client.
//!
//! ```no_run
//! use jeopseon::remote_desktop::{State, enable, state};
//!
//! if state()? == State::Disabled {
//!     // Once the user has asked for incoming connections.
//!     let after = enable()?;
//! }
//! # Ok::<(), jeopseon::remote_desktop::Error>(())
//! ```
//!
//! | | Windows | Other platforms |
//! | --- | --- | --- |
//! | Binds | Win32 and COM: `windows` | `State::Unsupported` |
//!
//! The mechanism is a Rust implementation written here. The `windows` crate binds to the OS.
//! A safe Rust binding to these same calls, found or written here, could replace the FFI in `sys.rs`.
//!
//! # What Windows reports
//!
//! - [Home editions](https://learn.microsoft.com/en-us/windows-server/remote/remote-desktop-services/remotepc/remote-desktop-allow-access)
//!   cannot host. The [connection policy](https://learn.microsoft.com/en-us/troubleshoot/windows-server/remote/rdp-error-general-troubleshooting)
//!   takes precedence over the local `fDenyTSConnections`. We check [service status](https://learn.microsoft.com/en-us/windows/win32/services/starting-a-service)
//!   through the service manager and [stop a service](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-controlservice)
//!   during recovery only if this call started it. Microsoft lists no supported client for
//!   [`Win32_TerminalServiceSetting`](https://learn.microsoft.com/en-us/windows/win32/termserv/win32-terminalservicesetting).
//! - [NLA policy](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-admx-terminalserver#ts-user-authentication-policy)
//!   can override [`UserAuthentication` on RDP-Tcp](https://learn.microsoft.com/en-us/troubleshoot/azure/virtual-machines/windows/cannot-connect-rdp-azure-vm).
//! - Check the [Remote Desktop group](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/unattend/networking-mpssvc-svc-firewallgroups-firewallgroup)
//!   [per profile](https://learn.microsoft.com/en-us/windows/win32/api/netfw/nf-netfw-inetfwpolicy2-isrulegroupenabled).
//!   The [combined query](https://learn.microsoft.com/en-us/windows/win32/api/netfw/nf-netfw-inetfwpolicy2-get_isrulegroupcurrentlyenabled)
//!   can succeed for just one. A [disabled firewall](https://learn.microsoft.com/en-us/windows/win32/api/netfw/nf-netfw-inetfwpolicy2-get_firewallenabled)
//!   lets traffic through. [Blocking all inbound traffic](https://learn.microsoft.com/en-us/windows/win32/api/netfw/nf-netfw-inetfwpolicy2-get_blockallinboundtraffic)
//!   overrides exceptions. [Enabling a missing group](https://learn.microsoft.com/en-us/windows/win32/api/netfw/nf-netfw-inetfwpolicy2-enablerulegroup)
//!   returns `S_FALSE`, so check the profiles again.

#[cfg(any(windows, test))]
mod decision;
#[cfg(windows)]
mod sys;

/// Whether this computer accepts incoming Remote Desktop connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Windows allows connections, `TermService` runs and every active firewall profile lets them in.
    Enabled,
    /// The local setting, service or firewall keeps connections off on at least one network.
    Disabled,
    /// Policy forbids incoming connections.
    BlockedByPolicy,
    /// This edition of Windows cannot host, or this is another OS.
    Unsupported,
}

/// A failure to read or change Remote Desktop settings.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Windows denied the required access.
    #[error("permission denied")]
    PermissionDenied,
    /// Policy disables Network Level Authentication (NLA).
    #[error("policy disables Network Level Authentication")]
    NlaDisabledByPolicy,
    /// `TermService` failed to start or did not reach the running state in time.
    #[error("Remote Desktop Services did not start")]
    ServiceNotRunning,
    /// At least one active firewall profile still blocks incoming connections.
    #[error("the firewall still blocks Remote Desktop")]
    FirewallBlocked,
    /// Another failure, with the reason.
    #[error("Remote Desktop failed: {0}")]
    Failed(String),
}

/// Read the current state without changing any settings.
///
/// # Errors
///
/// Returns an [`Error`] if a setting needed for the decision cannot be read.
pub fn state() -> Result<State, Error> {
    #[cfg(windows)]
    return sys::state();
    #[cfg(not(windows))]
    Ok(State::Unsupported)
}

/// Enable incoming connections only in [`State::Disabled`] and return the resulting state.
///
/// Requires administrative access to make changes. If policy disables NLA or an active firewall
/// blocks all inbound traffic, nothing changes. Otherwise the first write requires NLA. The call
/// verifies it before starting the service (up to five seconds of polling) and enabling the rule
/// group on active profiles that need it. Only a local denial is lifted, after these checks.
/// An existing local or policy allowance stays in effect throughout.
///
/// On failure, the call restores any local denial it lifted, reverses its firewall changes and
/// stops only a service it started. NLA can stay required. Windows can refuse a restoration or
/// another writer can change the settings concurrently. A failed restoration is reported in
/// [`Error::Failed`].
///
/// # Errors
///
/// Returns an [`Error`] if reading, securing or enabling the host fails.
pub fn enable() -> Result<State, Error> {
    #[cfg(windows)]
    return sys::enable();
    #[cfg(not(windows))]
    Ok(State::Unsupported)
}

#[cfg(all(test, not(windows)))]
#[test]
fn unsupported_away_from_windows() -> Result<(), Error> {
    assert_eq!(state()?, State::Unsupported);
    assert_eq!(enable()?, State::Unsupported);
    Ok(())
}

//! Contracts with the local Windows installation.

#![cfg(windows)]

use jeopseon::remote_desktop::{Error, State, enable, state};

#[test]
#[ignore = "reads the Windows edition, Remote Desktop settings, service and firewall"]
fn reads_local_state() -> Result<(), Error> {
    state().map(|_| ())
}

// With stable settings this writes nothing. Run only on an already enabled test machine.
// If it switches off between the two calls, enable may set UserAuthentication to 1,
// temporarily deny connections, start TermService, enable the Remote Desktop rule
// group on active profiles and clear fDenyTSConnections. A failure can leave it denied.
#[test]
#[ignore = "requires a Windows test machine already accepting Remote Desktop connections"]
fn already_enabled() -> Result<(), Error> {
    if state()? == State::Enabled {
        assert_eq!(enable()?, State::Enabled);
    }
    Ok(())
}

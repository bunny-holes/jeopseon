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
// start TermService, enable the Remote Desktop group on closed active profiles and
// clear a local fDenyTSConnections of 1. On failure it can reverse its own service,
// firewall and connection changes. NLA can stay required.
#[test]
#[ignore = "requires a Windows test machine already accepting Remote Desktop connections"]
fn already_enabled() -> Result<(), Error> {
    assert_eq!(
        state()?,
        State::Enabled,
        "this test requires a host already accepting connections, refusing to change it"
    );
    assert_eq!(enable()?, State::Enabled);
    Ok(())
}

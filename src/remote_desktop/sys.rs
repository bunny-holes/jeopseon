//! The local registry, service manager and Windows Firewall.
#![expect(
    unsafe_code,
    reason = "Win32 and firewall COM calls have no safe binding here"
)]

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    E_ACCESSDENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_PRIVILEGE_NOT_HELD,
    ERROR_SERVICE_ALREADY_RUNNING, RPC_E_CHANGED_MODE, VARIANT_TRUE,
};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC,
    NetFwPolicy2,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Services::{
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING, SERVICE_STATUS,
    SERVICE_STATUS_CURRENT_STATE, SERVICE_STOPPED, StartServiceW,
};
use windows::core::{BSTR, Error as WindowsError, HRESULT, Owned, PCWSTR, w};

use super::decision::{Access, Firewall, Profile, home};
use super::{Error, State};

const SERVER: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Terminal Server");
const LISTENER: PCWSTR =
    w!(r"SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp");
const POLICY: PCWSTR = w!(r"SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services");
const DENY: PCWSTR = w!("fDenyTSConnections");
const NLA: PCWSTR = w!("UserAuthentication");

fn failed(error: WindowsError) -> Error {
    let code = HRESULT::from(error);
    if code == E_ACCESSDENIED || code == ERROR_PRIVILEGE_NOT_HELD.to_hresult() {
        Error::PermissionDenied
    } else {
        Error::Failed(format!("{} ({code})", code.message()))
    }
}

fn edition() -> Result<String, Error> {
    let mut buffer = [0_u16; 128];
    let mut bytes = 256;
    // SAFETY: Both names are terminated. The byte count covers exactly the writable UTF-16 buffer.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("EditionID"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut bytes),
        )
    }
    .ok()
    .map_err(failed)?;
    let invalid = || Error::Failed("invalid Windows EditionID".into());
    let data = buffer
        .get(..bytes as usize / 2)
        .and_then(|s| s.strip_suffix(&[0]))
        .ok_or_else(invalid)?;
    let id = String::from_utf16(data).map_err(|_| invalid())?;
    if bytes % 2 != 0 || id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid());
    }
    Ok(id)
}

fn flag(key: PCWSTR, name: PCWSTR) -> Result<Option<bool>, Error> {
    let mut value = 0_u32;
    let mut bytes = 4;
    // SAFETY: Callers supply static terminated names. The buffer is one aligned DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut bytes),
        )
    };
    if matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    result.ok().map_err(failed)?;
    match (bytes, value) {
        (4, 0) => Ok(Some(false)),
        (4, 1) => Ok(Some(true)),
        _ => Err(Error::Failed("invalid Remote Desktop registry flag".into())),
    }
}

fn set(key: PCWSTR, name: PCWSTR, enabled: bool) -> Result<(), Error> {
    let mut handle = HKEY::default();
    let data = u32::from(enabled).to_le_bytes();
    // SAFETY: Both names are static and terminated. Only a newly opened key is owned,
    // and the four data bytes and handle live until RegSetValueExW returns.
    unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            key,
            None,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            &raw mut handle,
        )
        .ok()
        .map_err(failed)?;
        let handle = Owned::new(handle);
        RegSetValueExW(*handle, name, None, REG_DWORD, Some(&data))
            .ok()
            .map_err(failed)
    }
}

fn service(rights: u32) -> Result<Owned<SC_HANDLE>, Error> {
    // SAFETY: Null names select the local active database. The service name is terminated.
    // Each successful call transfers one handle to its own closing guard.
    unsafe {
        let manager = Owned::new(OpenSCManagerW(None, None, SC_MANAGER_CONNECT).map_err(failed)?);
        Ok(Owned::new(
            OpenServiceW(*manager, w!("TermService"), rights).map_err(failed)?,
        ))
    }
}

fn status(handle: &Owned<SC_HANDLE>) -> Result<SERVICE_STATUS_CURRENT_STATE, Error> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: The live service handle has query access and status is writable for the call.
    unsafe { QueryServiceStatus(**handle, &raw mut status) }.map_err(failed)?;
    Ok(status.dwCurrentState)
}

fn running() -> Result<bool, Error> {
    Ok(status(&service(SERVICE_QUERY_STATUS)?)? == SERVICE_RUNNING)
}

fn start() -> Result<(), Error> {
    let handle = service(SERVICE_QUERY_STATUS)?;
    match status(&handle)? {
        SERVICE_RUNNING => return Ok(()),
        SERVICE_START_PENDING => {}
        SERVICE_STOPPED => {
            let starter = service(SERVICE_START)?;
            // SAFETY: The live handle has start access. There are no arguments.
            if let Err(error) = unsafe { StartServiceW(*starter, None) }
                && error.code() != ERROR_SERVICE_ALREADY_RUNNING.to_hresult()
            {
                return Err(match failed(error) {
                    Error::PermissionDenied => Error::PermissionDenied,
                    _ => Error::ServiceNotRunning,
                });
            }
        }
        _ => return Err(Error::ServiceNotRunning),
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match status(&handle)? {
            SERVICE_RUNNING => return Ok(()),
            SERVICE_START_PENDING if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => return Err(Error::ServiceNotRunning),
        }
    }
}

fn profiles(policy: &INetFwPolicy2, group: &BSTR) -> Result<Firewall, Error> {
    // SAFETY: The interface remains in its creating apartment throughout the call.
    let mut active = unsafe { policy.CurrentProfileTypes() }.map_err(failed)?;
    let mut firewall = Firewall::default();
    for kind in [
        NET_FW_PROFILE2_DOMAIN,
        NET_FW_PROFILE2_PRIVATE,
        NET_FW_PROFILE2_PUBLIC,
    ] {
        if active & kind.0 == 0 {
            continue;
        }
        active &= !kind.0;
        // SAFETY: Each call gets exactly one active profile, on the creating thread,
        // and the group string lives through the query.
        let profile = unsafe {
            if !policy.get_FirewallEnabled(kind).map_err(failed)?.as_bool() {
                Profile::FirewallOff
            } else if policy
                .get_BlockAllInboundTraffic(kind)
                .map_err(failed)?
                .as_bool()
            {
                Profile::BlockAll
            } else {
                Profile::GroupEnabled(
                    policy
                        .IsRuleGroupEnabled(kind.0, group)
                        .map_err(failed)?
                        .as_bool(),
                )
            }
        };
        firewall.include(kind.0, profile);
    }
    if active != 0 {
        return Err(Error::Failed("unknown active firewall profile".into()));
    }
    Ok(firewall)
}

fn firewall(enable: bool) -> Result<Firewall, Error> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: Paired with one successful initialization on this thread, after COM objects drop.
            unsafe { CoUninitialize() };
        }
    }

    // SAFETY: No reserved argument. Reuse a caller's apartment without owning it on changed mode.
    let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _apartment = if result == RPC_E_CHANGED_MODE {
        None
    } else {
        result.ok().map_err(failed)?;
        Some(Apartment)
    };
    // SAFETY: COM is initialized here. The local policy object has no outer unknown.
    let policy: INetFwPolicy2 =
        unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }.map_err(failed)?;
    let group = BSTR::from("@FirewallAPI.dll,-28752");
    let current = profiles(&policy, &group)?;
    if !enable || current.open() {
        return Ok(current);
    }
    if current.blocked {
        return Err(Error::FirewallBlocked);
    }
    // SAFETY: Only known active profile bits are set. The group and apartment are still live.
    unsafe { policy.EnableRuleGroup(current.needed, &group, VARIANT_TRUE) }.map_err(failed)?;
    // S_FALSE (group absent) is a successful HRESULT. Check the effect, including profile changes.
    profiles(&policy, &group)
}

fn access() -> Result<Access, Error> {
    Access::read(flag(POLICY, DENY)?, || {
        flag(SERVER, DENY)?.ok_or_else(|| Error::Failed("missing fDenyTSConnections".into()))
    })
}

pub(super) fn state() -> Result<State, Error> {
    if home(&edition()?) {
        return Ok(State::Unsupported);
    }
    access()?.state(running, || firewall(false))
}

fn check_nla() -> Result<(), Error> {
    if flag(POLICY, NLA)? == Some(false) {
        return Err(Error::NlaDisabledByPolicy);
    }
    Ok(())
}

fn verify_enabled() -> Result<State, Error> {
    match access()? {
        Access::DeniedByPolicy => return Ok(State::BlockedByPolicy),
        Access::Local { denied: true } => {
            return Err(Error::Failed("Windows still denies connections".into()));
        }
        Access::Local { denied: false } | Access::AllowedByPolicy => {}
    }
    if !running()? {
        return Err(Error::ServiceNotRunning);
    }
    firewall(false)?.verify()?;
    Ok(State::Enabled)
}

pub(super) fn enable() -> Result<State, Error> {
    let before = state()?;
    if before != State::Disabled {
        return Ok(before);
    }
    check_nla()?;
    match access()? {
        Access::DeniedByPolicy => return Ok(State::BlockedByPolicy),
        Access::AllowedByPolicy => {
            return Err(Error::Failed(
                "policy prevents denying connections during setup".into(),
            ));
        }
        // A stopped service or a single closed profile can make a locally allowed host
        // look disabled. Close it before a service start or rule change can let anyone in.
        Access::Local { denied: false } => set(SERVER, DENY, true)?,
        Access::Local { denied: true } => {}
    }
    set(LISTENER, NLA, true)?;
    start()?;
    firewall(true)?.verify()?;
    check_nla()?;
    if flag(LISTENER, NLA)? != Some(true) {
        return Err(Error::Failed("NLA did not stay enabled".into()));
    }
    if !running()? {
        return Err(Error::ServiceNotRunning);
    }
    if flag(POLICY, DENY)? == Some(true) {
        return Ok(State::BlockedByPolicy);
    }
    set(SERVER, DENY, false)?;
    let after = verify_enabled();
    if !matches!(after, Ok(State::Enabled)) {
        // A concurrent change or a failed verification must not leave the local switch on.
        set(SERVER, DENY, true)?;
    }
    after
}

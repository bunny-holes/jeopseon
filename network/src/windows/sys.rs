//! The IP Helper calls, each behind a safe function. They have no safe binding, so they are called here through
//! `windows-sys`, and nowhere else.
#![expect(
    unsafe_code,
    reason = "the IP Helper functions have no safe binding; each call says why it is sound"
)]

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr;
use std::slice;
use std::sync::mpsc::Sender;

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, HANDLE, NO_ERROR, WIN32_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, FreeMibTable, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry,
    GetIpNetEntry2, GetUnicastIpAddressTable, MIB_IF_ROW2, MIB_IPFORWARD_ROW2,
    MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_IPNET_ROW2, MIB_NOTIFICATION_TYPE,
    MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE, NotifyIpInterfaceChange,
    NotifyRouteChange2, NotifyUnicastIpAddressChange, ResolveIpNetEntry2,
};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, IN_ADDR, IN_ADDR_0, SOCKADDR_IN, SOCKADDR_INET,
};

use crate::Router;
use crate::tailscale::Interface;
use crate::ways::Way;

/// The bit of `MIB_IF_ROW2::InterfaceAndOperStatusFlags` that says the interface is for hardware.
const HARDWARE_INTERFACE: u8 = 1;

/// Every default route over IPv4 that leads to a router by an interface that is up.
pub(super) fn ways() -> Result<Vec<Way>, String> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = ptr::null_mut();
    // SAFETY: Windows writes the pointer to a table it allocates, which `Table` frees.
    let result = unsafe { GetIpForwardTable2(AF_INET, &raw mut table) };
    match result {
        NO_ERROR => Ok(Table(table).rows().iter().filter_map(way).collect()),
        ERROR_NOT_FOUND => Ok(Vec::new()),
        error => Err(message(error)),
    }
}

/// Every interface that is up and has an address, with all of them.
pub(super) fn interfaces() -> Result<Vec<Interface>, String> {
    let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = ptr::null_mut();
    // SAFETY: Windows writes the pointer to a table it allocates, which `Table` frees.
    let result = unsafe { GetUnicastIpAddressTable(AF_UNSPEC, &raw mut table) };
    let table = match result {
        NO_ERROR => Table(table),
        ERROR_NOT_FOUND => return Ok(Vec::new()),
        error => return Err(message(error)),
    };
    let mut found: BTreeMap<u64, Vec<IpAddr>> = BTreeMap::new();
    for row in table.addresses() {
        if let Some(address) = ip(&row.Address) {
            // SAFETY: a LUID is 64 bits, which the union also shows as fields; every value of them is a number.
            let interface = unsafe { row.InterfaceLuid.Value };
            found.entry(interface).or_default().push(address);
        }
    }
    Ok(found
        .into_iter()
        .filter_map(|(luid, addresses)| {
            let hardware = is_hardware(NET_LUID_LH { Value: luid })?;
            Some(Interface {
                hardware,
                addresses,
            })
        })
        .collect())
}

/// Whether an interface is a piece of hardware. None for one that is not up.
fn is_hardware(luid: NET_LUID_LH) -> Option<bool> {
    let mut interface = MIB_IF_ROW2 {
        InterfaceLuid: luid,
        ..MIB_IF_ROW2::default()
    };
    // SAFETY: the row names an interface by its LUID, and Windows fills in the rest of it.
    let is_known = unsafe { GetIfEntry2(&raw mut interface) } == NO_ERROR;
    (is_known && interface.OperStatus == IfOperStatusUp)
        .then_some(interface.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0)
}

/// A table Windows allocated for one of the calls here, freed when dropped.
struct Table<T>(*mut T);

impl Table<MIB_IPFORWARD_TABLE2> {
    fn rows(&self) -> &[MIB_IPFORWARD_ROW2] {
        // SAFETY: the pointer is a table GetIpForwardTable2 filled in, which lives until `self` is dropped. Its rows
        // begin at `Table`, laid out as C lays them out, and there are `NumEntries` of them.
        unsafe {
            let count = (*self.0).NumEntries as usize;
            slice::from_raw_parts((&raw const (*self.0).Table).cast(), count)
        }
    }
}

impl Table<MIB_UNICASTIPADDRESS_TABLE> {
    fn addresses(&self) -> &[MIB_UNICASTIPADDRESS_ROW] {
        // SAFETY: as in `rows`, for a table GetUnicastIpAddressTable filled in.
        unsafe {
            let count = (*self.0).NumEntries as usize;
            slice::from_raw_parts((&raw const (*self.0).Table).cast(), count)
        }
    }
}

impl<T> Drop for Table<T> {
    fn drop(&mut self) {
        // SAFETY: a table the IP Helper functions allocated, freed once.
        unsafe { FreeMibTable(self.0.cast()) };
    }
}

fn way(route: &MIB_IPFORWARD_ROW2) -> Option<Way> {
    if route.DestinationPrefix.PrefixLength != 0 {
        return None;
    }
    let router = ipv4(&route.NextHop)?;
    // A tunnel's default route has no next hop: whoever is at its other end takes everything.
    if router.is_unspecified() {
        return None;
    }
    let hardware = is_hardware(route.InterfaceLuid)?;
    let mut ip = MIB_IPINTERFACE_ROW {
        Family: AF_INET,
        InterfaceLuid: route.InterfaceLuid,
        ..MIB_IPINTERFACE_ROW::default()
    };
    // SAFETY: the row names an interface by its LUID and the address family, and Windows fills in the rest of it.
    if unsafe { GetIpInterfaceEntry(&raw mut ip) } != NO_ERROR {
        return None;
    }
    Some(Way {
        // SAFETY: a LUID is 64 bits, which the union also shows as fields; every value of them is a number.
        interface: unsafe { route.InterfaceLuid.Value },
        router,
        metric: route.Metric.saturating_add(ip.Metric),
        hardware,
    })
}

fn ip(address: &SOCKADDR_INET) -> Option<IpAddr> {
    // SAFETY: every member of the union begins with the family, which says which one it is. Every value of 16 bytes is
    // an IPv6 address.
    let ipv6 = unsafe {
        (address.si_family == AF_INET6)
            .then(|| Ipv6Addr::from(address.Ipv6.sin6_addr.u.Byte))
            .map(IpAddr::V6)
    };
    ipv6.or_else(|| ipv4(address).map(IpAddr::V4))
}

fn ipv4(address: &SOCKADDR_INET) -> Option<Ipv4Addr> {
    // SAFETY: every member of the union begins with the family, which says which one it is.
    unsafe {
        (address.si_family == AF_INET)
            .then(|| Ipv4Addr::from(address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()))
    }
}

/// The router at the end of `way` as Windows knows it, without asking it.
pub(super) fn known(way: &Way) -> Option<Router> {
    let mut neighbour = neighbour(way);
    // SAFETY: the row names a neighbour by its address and interface, and Windows fills in the rest of it.
    let result = unsafe { GetIpNetEntry2(&raw mut neighbour) };
    answered(way, result, &neighbour)
}

/// Asks the router at the end of `way` for its hardware address, with ARP. Waits a few seconds when it does not answer.
pub(super) fn ask(way: &Way) -> Option<Router> {
    let mut neighbour = neighbour(way);
    // SAFETY: the row names a neighbour by its address and interface, and Windows fills in the rest of it. No source
    // address is given, so Windows picks it.
    let result = unsafe { ResolveIpNetEntry2(&raw mut neighbour, ptr::null()) };
    answered(way, result, &neighbour)
}

fn neighbour(way: &Way) -> MIB_IPNET_ROW2 {
    MIB_IPNET_ROW2 {
        Address: SOCKADDR_INET {
            Ipv4: SOCKADDR_IN {
                sin_family: AF_INET,
                sin_addr: IN_ADDR {
                    S_un: IN_ADDR_0 {
                        S_addr: u32::from_ne_bytes(way.router.octets()),
                    },
                },
                ..SOCKADDR_IN::default()
            },
        },
        InterfaceLuid: NET_LUID_LH {
            Value: way.interface,
        },
        ..MIB_IPNET_ROW2::default()
    }
}

fn answered(way: &Way, result: WIN32_ERROR, neighbour: &MIB_IPNET_ROW2) -> Option<Router> {
    if result != NO_ERROR {
        return None;
    }
    let length = neighbour.PhysicalAddressLength as usize;
    Router::from_claim(way.router, neighbour.PhysicalAddress.get(..length)?)
}

/// Windows's word of every change of one kind or another, until dropped.
pub(crate) struct Notices {
    /// What Windows gave for each kind of change it was asked to tell.
    asked: Vec<HANDLE>,
    /// What all of them say their word with. Made by `Box::into_raw`, and freed once none is told any more.
    word: *mut Sender<()>,
}

// SAFETY: a notification is cancelled from any thread, and nothing but the drop uses the handles and the sender's
// pointer. The sender itself is used by the callbacks alone, through a shared reference, which it allows (`Sync`).
unsafe impl Send for Notices {}

impl Notices {
    fn new(word: Sender<()>) -> Self {
        Self {
            asked: Vec::new(),
            word: Box::into_raw(Box::new(word)),
        }
    }

    /// Says `word` whenever a route or an interface may have changed.
    pub(super) fn of_routes(word: Sender<()>) -> Result<Self, String> {
        // A failure drops it, which cancels what was asked for and frees the sender.
        let mut notices = Self::new(word);
        notices.ask(|word, notice| {
            // SAFETY: route_changed has the signature asked for, and `word` lives until the notice is cancelled, in the
            // drop. Windows writes the handle.
            unsafe { NotifyRouteChange2(AF_INET, Some(route_changed), word, false, notice) }
        })?;
        notices.ask(|word, notice| {
            // SAFETY: as above, with interface_changed.
            unsafe {
                NotifyIpInterfaceChange(AF_INET, Some(interface_changed), word, false, notice)
            }
        })?;
        Ok(notices)
    }

    /// Says `word` whenever an address of this computer may have changed.
    pub(super) fn of_addresses(word: Sender<()>) -> Result<Self, String> {
        let mut notices = Self::new(word);
        notices.ask(|word, notice| {
            // SAFETY: as in `of_routes`, with address_changed.
            unsafe {
                NotifyUnicastIpAddressChange(AF_UNSPEC, Some(address_changed), word, false, notice)
            }
        })?;
        Ok(notices)
    }

    /// Asks Windows for one more kind of notice, with `ask`, which is given the word and where the handle goes.
    fn ask(
        &mut self,
        ask: impl FnOnce(*const c_void, *mut HANDLE) -> WIN32_ERROR,
    ) -> Result<(), String> {
        let mut notice = ptr::null_mut();
        match ask(self.word.cast_const().cast(), &raw mut notice) {
            NO_ERROR => {
                self.asked.push(notice);
                Ok(())
            }
            error => Err(message(error)),
        }
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        for notice in self.asked.drain(..) {
            // SAFETY: a handle one of the calls in `ask` returned, cancelled once. The callbacks hold nothing this
            // thread has, so waiting for one that runs cannot lock.
            unsafe { CancelMibChangeNotify2(notice) };
        }
        // SAFETY: Box::into_raw made it, and with every notice cancelled no callback uses it any more.
        drop(unsafe { Box::from_raw(self.word) });
    }
}

unsafe extern "system" fn route_changed(
    word: *const c_void,
    _route: *const MIB_IPFORWARD_ROW2,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `of_routes` gave this very pointer, and it lives until the notice is cancelled.
    unsafe { say(word) };
}

unsafe extern "system" fn interface_changed(
    word: *const c_void,
    _interface: *const MIB_IPINTERFACE_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `of_routes` gave this very pointer, and it lives until the notice is cancelled.
    unsafe { say(word) };
}

unsafe extern "system" fn address_changed(
    word: *const c_void,
    _address: *const MIB_UNICASTIPADDRESS_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `of_addresses` gave this very pointer, and it lives until the notice is cancelled.
    unsafe { say(word) };
}

/// Says the word.
///
/// # Safety
///
/// `word` points to a `Sender<()>` that lives for the call.
unsafe fn say(word: *const c_void) {
    // SAFETY: the caller says so.
    let word = unsafe { &*word.cast::<Sender<()>>() };
    // The watch may have ended, and then nobody needs to know.
    let _ = word.send(());
}

fn message(error: WIN32_ERROR) -> String {
    io::Error::from_raw_os_error(error.cast_signed()).to_string()
}

//! The IP Helper calls, each behind a safe function. They have no safe binding, so they are called here through
//! `windows-sys`, and nowhere else.
#![expect(
    unsafe_code,
    reason = "the IP Helper functions have no safe binding; each call says why it is sound"
)]

use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::ptr;
use std::slice;
use std::sync::mpsc::Sender;

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, HANDLE, NO_ERROR, WIN32_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, FreeMibTable, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry,
    GetIpNetEntry2, MIB_IF_ROW2, MIB_IPFORWARD_ROW2, MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW,
    MIB_IPNET_ROW2, MIB_NOTIFICATION_TYPE, NotifyIpInterfaceChange, NotifyRouteChange2,
    ResolveIpNetEntry2,
};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, SOCKADDR_IN, SOCKADDR_INET,
};

use crate::Router;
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

/// The routes Windows allocated for `GetIpForwardTable2`, freed when dropped.
struct Table(*mut MIB_IPFORWARD_TABLE2);

impl Table {
    fn rows(&self) -> &[MIB_IPFORWARD_ROW2] {
        // SAFETY: the pointer is a table GetIpForwardTable2 filled in, which lives until `self` is dropped. Its rows
        // begin at `Table`, laid out as C lays them out, and there are `NumEntries` of them.
        unsafe {
            let count = (*self.0).NumEntries as usize;
            slice::from_raw_parts((&raw const (*self.0).Table).cast(), count)
        }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: the table GetIpForwardTable2 allocated, freed once.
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
    let mut interface = MIB_IF_ROW2 {
        InterfaceLuid: route.InterfaceLuid,
        ..MIB_IF_ROW2::default()
    };
    // SAFETY: the row names an interface by its LUID, and Windows fills in the rest of it.
    if unsafe { GetIfEntry2(&raw mut interface) } != NO_ERROR
        || interface.OperStatus != IfOperStatusUp
    {
        return None;
    }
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
        hardware: interface.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0,
    })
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

/// Windows's word of every change of the routes and the interfaces, until dropped.
pub(crate) struct Notices {
    routes: HANDLE,
    interfaces: HANDLE,
    /// What both say their word with. Made by `Box::into_raw`, and freed once neither is told any more.
    word: *mut Sender<()>,
}

// SAFETY: a notification is cancelled from any thread, and nothing but the drop uses the handles and the sender's
// pointer. The sender itself is used by the callbacks alone, through a shared reference, which it allows (`Sync`).
unsafe impl Send for Notices {}

impl Notices {
    /// Says `word` whenever a route or an interface may have changed.
    pub(super) fn start(word: Sender<()>) -> Result<Self, String> {
        let word = Box::into_raw(Box::new(word));
        // From here on a failure drops it, which cancels what was asked for and frees the sender.
        let mut notices = Self {
            routes: ptr::null_mut(),
            interfaces: ptr::null_mut(),
            word,
        };
        // SAFETY: route_changed has the signature asked for, and `word` lives until the notice is cancelled, in the
        // drop. Windows writes the handle.
        let result = unsafe {
            NotifyRouteChange2(
                AF_INET,
                Some(route_changed),
                word.cast_const().cast(),
                false,
                &raw mut notices.routes,
            )
        };
        if result != NO_ERROR {
            return Err(message(result));
        }
        // SAFETY: as above, with interface_changed.
        let result = unsafe {
            NotifyIpInterfaceChange(
                AF_INET,
                Some(interface_changed),
                word.cast_const().cast(),
                false,
                &raw mut notices.interfaces,
            )
        };
        if result != NO_ERROR {
            return Err(message(result));
        }
        Ok(notices)
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        for notice in [self.routes, self.interfaces] {
            if !notice.is_null() {
                // SAFETY: a handle one of the two calls returned, cancelled once. The callbacks hold nothing this
                // thread has, so waiting for one that runs cannot lock.
                unsafe { CancelMibChangeNotify2(notice) };
            }
        }
        // SAFETY: Box::into_raw made it, and with both notices cancelled no callback uses it any more.
        drop(unsafe { Box::from_raw(self.word) });
    }
}

unsafe extern "system" fn route_changed(
    word: *const c_void,
    _route: *const MIB_IPFORWARD_ROW2,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `start` gave this very pointer, and it lives until the notice is cancelled.
    unsafe { say(word) };
}

unsafe extern "system" fn interface_changed(
    word: *const c_void,
    _interface: *const MIB_IPINTERFACE_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `start` gave this very pointer, and it lives until the notice is cancelled.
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

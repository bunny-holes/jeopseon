//! Telling the network about one service.

use std::fmt;
use std::net::IpAddr;

use mdns_sd::{IfKind, IfPredicate, ServiceInfo};

use super::daemon::{END_PATIENCE, Use, failed};
use super::{Error, Service, ServiceType};

/// Tells the network about one service until it is dropped.
///
/// The service is told with the addresses of this host that [`Addresses`] picks, kept current as they change, under a
/// host name made from its instance name. Dropping the advertiser sends a goodbye, so browsers tell the service gone at
/// once rather than when its records expire. The drop waits until the goodbye is out, two seconds at most, and, when
/// nothing else in the process shares its mDNS daemon, until the daemon has ended, as long again at most.
#[must_use = "dropping the advertiser takes the service back at once"]
pub struct Advertiser {
    daemon: Use,
    /// The service's full name in mDNS, the name a goodbye takes back.
    fullname: String,
}

/// Which addresses of this host an [`Advertiser`] tells: the ones its service waits on, so that no browser is sent where
/// nothing answers.
///
/// An IPv6 link-local address is never told. mdns-sd tells an address on every interface whose subnet holds it, and the
/// link-local subnet of every interface is the same `fe80::/64`, so a link-local address would be told on interfaces
/// where it reaches another host or none. Browsers reach the service on its other addresses.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
pub enum Addresses {
    /// Every address of this host: for a service that waits on all of them.
    #[default]
    All,
    /// Every IPv4 address of this host: for a service that waits on `0.0.0.0`, which takes no IPv6 connection.
    Ipv4,
    /// One address, told while this host has it: for a service that waits on that address alone.
    Only(IpAddr),
}

impl Advertiser {
    /// Starts telling the network about `service`, as a service of `service_type`, with every address of this host,
    /// as [`Addresses::All`].
    ///
    /// # Errors
    ///
    /// [`Error::Failed`] when mDNS cannot start here, such as when its sockets cannot be opened, or will not take the
    /// service.
    pub fn start(service_type: &ServiceType, service: &Service) -> Result<Self, Error> {
        Self::start_on(service_type, service, Addresses::All)
    }

    /// Starts telling the network about `service`, as a service of `service_type`, with the addresses of this host that
    /// `addresses` picks.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when `addresses` is [`Addresses::Only`] an address no service waits on alone: an unspecified,
    /// multicast, broadcast or IPv6 link-local one. [`Error::Failed`] when mDNS cannot start here, such as when its
    /// sockets cannot be opened, or will not take the service.
    pub fn start_on(
        service_type: &ServiceType,
        service: &Service,
        addresses: Addresses,
    ) -> Result<Self, Error> {
        let info = service_info(service_type, service, addresses)?;
        let fullname = info.get_fullname().to_owned();
        let daemon = Use::start(&format!("service {fullname}"))?;
        daemon.mdns().register(info).map_err(failed)?;
        tracing::debug!(%service_type, instance = %service.instance, ?addresses, "advertising");
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Advertiser {
    /// Takes the service back with a goodbye, and waits until it is out, so it is sent even when the app quits right
    /// after.
    fn drop(&mut self) {
        let said = match self.daemon.mdns().unregister(&self.fullname) {
            Ok(said) => said,
            Err(error) => {
                tracing::debug!(%error, "the mDNS daemon could not be asked for a goodbye");
                return;
            }
        };
        if let Err(error) = said.recv_timeout(END_PATIENCE) {
            tracing::debug!(%error, "the mDNS daemon did not report the goodbye");
        }
    }
}

impl fmt::Debug for Advertiser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Advertiser").finish_non_exhaustive()
    }
}

fn service_info(
    service_type: &ServiceType,
    service: &Service,
    addresses: Addresses,
) -> Result<ServiceInfo, Error> {
    let tells = told(addresses)?;
    let pairs: Vec<(&str, &str)> = service.txt.iter().collect();
    let info = ServiceInfo::new(
        service_type.as_str(),
        service.instance.as_str(),
        &service.instance.host_name(),
        // No address here: `enable_addr_auto` has mdns-sd tell the host's own, and follow them as they change.
        (),
        service.port.get(),
        &pairs[..],
    )
    .map_err(failed)?;
    let mut info = info.enable_addr_auto();
    // The service's own choice of the host's addresses, so it holds whatever else shares the daemon.
    info.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(
        move |interface| tells(interface.ip()),
    ))]);
    Ok(info)
}

/// Which addresses of this host `addresses` tells, as a test of each one, or why it cannot be told.
fn told(addresses: Addresses) -> Result<impl Fn(IpAddr) -> bool + Send + Sync + 'static, Error> {
    if let Addresses::Only(only) = addresses
        && !can_be_told(only)
    {
        return Err(Error::Invalid(
            "an address told alone is one a service can wait on: not unspecified, multicast, broadcast or IPv6 \
             link-local",
        ));
    }
    Ok(move |address| {
        can_be_told(address)
            && match addresses {
                Addresses::All => true,
                Addresses::Ipv4 => address.is_ipv4(),
                Addresses::Only(only) => address == only,
            }
    })
}

/// Whether an address can be told at all. One no service waits on cannot, and neither can an IPv6 link-local one, which
/// mdns-sd 0.22 would tell on every interface: it tells an address on each interface whose subnet holds it, and the
/// link-local subnet of every interface is the same `fe80::/64`.
fn can_be_told(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => !(v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast()),
        IpAddr::V6(v6) => !(v6.is_unspecified() || v6.is_multicast() || v6.is_unicast_link_local()),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;
    use crate::discovery::{InstanceName, Txt};

    fn ip(address: &str) -> IpAddr {
        address.parse().expect("a test address parses")
    }

    /// The addresses of a host with one of each kind, in the order mdns-sd might list them.
    const HOST: [&str; 7] = [
        "192.168.0.2",
        "169.254.0.7",
        "127.0.0.1",
        "::1",
        "fd00::5",
        "2001:db8::1",
        "fe80::1",
    ];

    /// The addresses of `HOST` that `addresses` tells.
    fn told_of_host(addresses: Addresses) -> Vec<&'static str> {
        let tells = told(addresses).expect("the addresses can be told");
        HOST.into_iter()
            .filter(|address| tells(ip(address)))
            .collect()
    }

    #[test]
    fn the_longest_service_the_rules_allow_is_one_mdns_takes() {
        let service_type =
            ServiceType::new("_fifteen-letter1._udp.local.").expect("the type keeps the rules");
        let service = Service {
            instance: InstanceName::new(format!("{}a.\\", "😀".repeat(15)))
                .expect("63 bytes keep the rules"),
            port: NonZeroU16::MAX,
            txt: Txt::new([("k", "a".repeat(253)), ("id", "1".to_owned())])
                .expect("the pairs keep the rules"),
        };

        let info = service_info(&service_type, &service, Addresses::All)
            .expect("mdns-sd takes the service");

        assert_eq!(info.get_port(), u16::MAX);
        assert_eq!(
            info.get_property_val_str("k"),
            Some("a".repeat(253).as_str())
        );
        assert!(info.is_addr_auto());
    }

    #[test]
    fn all_tells_every_address_but_an_ipv6_link_local_one() {
        assert_eq!(
            told_of_host(Addresses::All),
            [
                "192.168.0.2",
                "169.254.0.7",
                "127.0.0.1",
                "::1",
                "fd00::5",
                "2001:db8::1"
            ]
        );
    }

    #[test]
    fn ipv4_tells_every_ipv4_address() {
        assert_eq!(
            told_of_host(Addresses::Ipv4),
            ["192.168.0.2", "169.254.0.7", "127.0.0.1"]
        );
    }

    #[test]
    fn only_tells_that_address() {
        assert_eq!(
            told_of_host(Addresses::Only(ip("192.168.0.2"))),
            ["192.168.0.2"]
        );
        assert_eq!(told_of_host(Addresses::Only(ip("fd00::5"))), ["fd00::5"]);
        assert_eq!(
            told_of_host(Addresses::Only(ip("192.168.0.9"))),
            [] as [&str; 0]
        );
    }

    #[test]
    fn only_an_address_no_service_waits_on_alone_is_refused() {
        for address in [
            "0.0.0.0",
            "224.0.0.251",
            "255.255.255.255",
            "::",
            "ff02::fb",
            "fe80::1",
        ] {
            assert!(
                matches!(told(Addresses::Only(ip(address))), Err(Error::Invalid(_))),
                "{address} was taken"
            );
        }
    }
}

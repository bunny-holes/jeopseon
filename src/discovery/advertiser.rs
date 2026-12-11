//! Telling the network about one service.

use std::fmt;
use std::net::IpAddr;

use mdns_sd::{IfKind, IfPredicate, ServiceInfo};

use super::daemon::{Daemon, failed};
use super::{Error, Service, ServiceType};

/// Tells the network about one service until it is dropped.
///
/// The service is told with every address of this host but its IPv6 link-local ones, kept current as they change, under
/// a host name made from its instance name. A link-local address is left out because mdns-sd tells it on every
/// interface, not only its own, and on another one it reaches another host or none; a browser reaches the service on
/// the others. Dropping the advertiser sends a goodbye, so browsers tell the service gone at once rather than when its
/// records expire; the drop waits for that, two seconds at most.
#[must_use = "dropping the advertiser takes the service back at once"]
pub struct Advertiser {
    _daemon: Daemon,
}

impl Advertiser {
    /// Starts telling the network about `service`, as a service of `service_type`.
    ///
    /// # Errors
    ///
    /// [`Error::Failed`] when mDNS cannot start here, such as when its sockets cannot be opened, or will not take the
    /// service.
    pub fn start(service_type: &ServiceType, service: &Service) -> Result<Self, Error> {
        let daemon = Daemon::start()?;
        daemon
            .mdns()
            .register(service_info(service_type, service)?)
            .map_err(failed)?;
        tracing::debug!(%service_type, instance = %service.instance, "advertising");
        Ok(Self { _daemon: daemon })
    }
}

impl fmt::Debug for Advertiser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Advertiser").finish_non_exhaustive()
    }
}

fn service_info(service_type: &ServiceType, service: &Service) -> Result<ServiceInfo, Error> {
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
    info.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(|interface| {
        is_told(interface.ip())
    }))]);
    Ok(info)
}

/// Whether an address of this host is told. mdns-sd 0.22 tells an address on each interface whose subnet holds it, and
/// every interface's link-local subnet is the same `fe80::/64`: so an IPv6 link-local address would be told on every
/// interface, where it means another host or none, and is not told at all.
fn is_told(address: IpAddr) -> bool {
    !matches!(address, IpAddr::V6(v6) if v6.is_unicast_link_local())
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;
    use crate::discovery::{InstanceName, Txt};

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

        let info = service_info(&service_type, &service).expect("mdns-sd takes the service");

        assert_eq!(info.get_port(), u16::MAX);
        assert_eq!(
            info.get_property_val_str("k"),
            Some("a".repeat(253).as_str())
        );
        assert!(info.is_addr_auto());
    }

    #[test]
    fn every_address_but_an_ipv6_link_local_one_is_told() {
        for told in [
            "192.168.0.2",
            "169.254.0.7",
            "127.0.0.1",
            "::1",
            "fd00::5",
            "2001:db8::1",
        ] {
            assert!(
                is_told(told.parse().expect("a test address parses")),
                "{told}"
            );
        }
        assert!(!is_told("fe80::1".parse().expect("a test address parses")));
    }
}

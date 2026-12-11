//! Telling the network about one service.

use std::fmt;

use mdns_sd::ServiceInfo;

use super::daemon::{Daemon, failed};
use super::{Error, Service, ServiceType};

/// Tells the network about one service until it is dropped.
///
/// The service is told with every address of this host, kept current as they change, under a host name made from its
/// instance name. Dropping the advertiser sends a goodbye, so browsers tell the service gone at once rather than when
/// its records expire; the drop waits for that, two seconds at most.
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
    Ok(info.enable_addr_auto())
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
}

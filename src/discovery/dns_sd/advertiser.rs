//! Telling the network about one service through the system's DNS-SD.

use std::fmt;

use astro_dnssd::{DNSServiceBuilder, RegisteredDnsService, RegistrationError};

use super::{POLICY_DENIED, failed, regtype};
use crate::discovery::{Addresses, Error, Service, ServiceType};

/// The longest TXT pair, `key=value`, the system takes: one byte less than DNS-SD allows. `TXTRecordSetValue` refuses a
/// longer one, and astro-dnssd then leaves the pair out.
const PAIR_MAX_BYTES: usize = 254;

/// Tells the network about one service until it is dropped.
///
/// The system's mDNSResponder tells the service with every address of this host, kept current as they change, under
/// the host's own name; when another service of the type has its name, mDNSResponder renames this one, `name (2)`.
/// Dropping the advertiser takes the service back: mDNSResponder sends a goodbye, so browsers tell the service gone at
/// once rather than when its records expire. The drop does not wait.
#[must_use = "dropping the advertiser takes the service back at once"]
pub struct Advertiser {
    /// Held for its drop, which ends the registration.
    _registration: RegisteredDnsService,
}

impl Advertiser {
    /// Starts telling the network about `service`, as a service of `service_type`, with every address of this host,
    /// as [`Addresses::All`]. Waits until the system has taken it, 10 seconds at most.
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] when a TXT pair, `key=value`, is 255 bytes: on iOS it is at most 254. [`Error::Refused`]
    /// when the system refuses the app the local network. [`Error::Failed`] when the system's DNS-SD cannot be reached,
    /// will not take the service, or does not answer in time.
    pub fn start(service_type: &ServiceType, service: &Service) -> Result<Self, Error> {
        Self::start_on(service_type, service, Addresses::All)
    }

    /// Starts telling the network about `service`, as a service of `service_type`, with the addresses of this host that
    /// `addresses` picks: on iOS, every one, [`Addresses::All`]. Waits until the system has taken it, 10 seconds at
    /// most.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when `addresses` is [`Addresses::Only`] an address no service waits on alone: an unspecified,
    /// multicast, broadcast or IPv6 link-local one. [`Error::Unsupported`] when it is any other but [`Addresses::All`],
    /// and as [`Advertiser::start`]. [`Error::Refused`] and [`Error::Failed`] as [`Advertiser::start`].
    pub fn start_on(
        service_type: &ServiceType,
        service: &Service,
        addresses: Addresses,
    ) -> Result<Self, Error> {
        if addresses.checked()? != Addresses::All {
            return Err(Error::Unsupported(
                "on iOS, a service is told with every address of this host, `Addresses::All`",
            ));
        }
        if service
            .txt
            .iter()
            .any(|(key, value)| key.len() + 1 + value.len() > PAIR_MAX_BYTES)
        {
            return Err(Error::Unsupported(
                "on iOS, a TXT pair, `key=value`, is at most 254 bytes",
            ));
        }
        let mut told = DNSServiceBuilder::new(regtype(service_type), service.port.get())
            .with_name(service.instance.as_str());
        // With no pair, dns_sd tells the empty TXT record DNS-SD asks for.
        if service.txt.iter().next().is_some() {
            told = told.with_txt_record(
                service
                    .txt
                    .iter()
                    .map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect(),
            );
        }
        let registration = told.register().map_err(refused_or_failed)?;
        tracing::debug!(%service_type, instance = %service.instance, "advertising");
        Ok(Self {
            _registration: registration,
        })
    }
}

impl fmt::Debug for Advertiser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Advertiser").finish_non_exhaustive()
    }
}

fn refused_or_failed(error: RegistrationError) -> Error {
    match error {
        RegistrationError::ServiceError(POLICY_DENIED) => Error::Refused,
        // What astro-dnssd gives when no answer came in time.
        RegistrationError::ServiceError(0) => {
            failed("the system's DNS-SD did not answer within 10 seconds")
        }
        error => failed(error),
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;
    use std::num::NonZeroU16;

    use super::*;
    use crate::discovery::{InstanceName, Txt};

    fn ip(address: &str) -> IpAddr {
        address.parse().expect("a test address parses")
    }

    #[test]
    fn only_every_address_can_be_told_and_nothing_is_asked_of_the_system_otherwise() {
        let service_type =
            ServiceType::new("_example._tcp.local.").expect("the type keeps the rules");
        let service = Service {
            instance: InstanceName::new("Kitchen speaker").expect("the test name keeps the rules"),
            port: NonZeroU16::new(8080).expect("8080 is not 0"),
            txt: Txt::default(),
        };

        for addresses in [Addresses::Ipv4, Addresses::Only(ip("192.168.0.2"))] {
            assert!(matches!(
                Advertiser::start_on(&service_type, &service, addresses),
                Err(Error::Unsupported(_))
            ));
        }
        assert!(matches!(
            Advertiser::start_on(&service_type, &service, Addresses::Only(ip("fe80::1"))),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn a_pair_of_255_bytes_is_not_asked_of_the_system() {
        let service_type =
            ServiceType::new("_example._tcp.local.").expect("the type keeps the rules");
        let service = Service {
            instance: InstanceName::new("Kitchen speaker").expect("the test name keeps the rules"),
            port: NonZeroU16::new(8080).expect("8080 is not 0"),
            txt: Txt::new([("k", "a".repeat(253))]).expect("the pair keeps the rules"),
        };

        assert!(matches!(
            Advertiser::start(&service_type, &service),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn a_refusal_is_told_apart_from_a_failure() {
        assert_eq!(
            refused_or_failed(RegistrationError::ServiceError(POLICY_DENIED)),
            Error::Refused
        );
        for error in [
            RegistrationError::ServiceError(-65_563),
            RegistrationError::ServiceError(0),
            RegistrationError::InvalidString,
        ] {
            assert!(matches!(refused_or_failed(error), Error::Failed(_)));
        }
    }
}

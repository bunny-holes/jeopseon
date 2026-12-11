//! The way through the system's DNS-SD, on iOS: [`astro-dnssd`](https://crates.io/crates/astro-dnssd), a binding to
//! `dns_sd` in libSystem, which the system's mDNSResponder answers.

mod advertiser;
mod browser;
mod heard;

use std::fmt::Display;

pub use advertiser::Advertiser;
pub use browser::Browser;

use super::{Error, ServiceType};

/// `kDNSServiceErr_PolicyDenied` in `dns_sd.h`: the system refused the app the local network. astro-dnssd gives the
/// code, with no name for it.
const POLICY_DENIED: i32 = -65_570;

/// The service type as `dns_sd` takes it, `_name._tcp`: its domain, `local.`, is the one `dns_sd` takes when none is
/// given.
fn regtype(service_type: &ServiceType) -> &str {
    let text = service_type.as_str();
    text.strip_suffix(".local.").unwrap_or(text)
}

fn failed(error: impl Display) -> Error {
    Error::Failed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_type_is_given_without_its_domain() {
        let service_type =
            ServiceType::new("_example._tcp.local.").expect("the type keeps the rules");

        assert_eq!(regtype(&service_type), "_example._tcp");
    }
}

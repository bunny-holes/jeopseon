//! The names DNS-SD gives a service, checked against its rules.

use std::fmt;

use super::Error;

/// A service type: `_name._tcp.local.` or `_name._udp.local.`, such as `_example._tcp.local.`.
///
/// The name is 1 to 15 ASCII letters, digits and hyphens, at least one of them a letter, with no hyphen at either end and
/// no two together (RFC 6335, section 5.1).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ServiceType(String);

impl ServiceType {
    const NAME_MAX_LEN: usize = 15;

    /// The service type `text` writes.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when `text` is not a service type as above.
    pub fn new(text: &str) -> Result<Self, Error> {
        let name = text.strip_prefix('_').and_then(|rest| {
            rest.strip_suffix("._tcp.local.")
                .or_else(|| rest.strip_suffix("._udp.local."))
        });
        if name.is_some_and(is_service_name) {
            Ok(Self(text.to_owned()))
        } else {
            Err(Error::Invalid(
                "a service type is `_name._tcp.local.` or `_name._udp.local.`, its name 1 to 15 ASCII letters, \
                 digits and hyphens with a letter among them, no hyphen at either end and no two together",
            ))
        }
    }

    /// The service type as it is written, such as `_example._tcp.local.`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ServiceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_service_name(name: &str) -> bool {
    (1..=ServiceType::NAME_MAX_LEN).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && name.bytes().any(|b| b.is_ascii_alphabetic())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// The name of one service instance, the name people see: 1 to 63 bytes of UTF-8 with no control characters
/// (RFC 6763, section 4.1.1). Spaces, dots and every other visible character are allowed.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct InstanceName(String);

impl InstanceName {
    /// A DNS label holds 63 bytes.
    const MAX_BYTES: usize = 63;

    /// The instance name `name`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when `name` is empty, longer than 63 bytes, or has a control character.
    pub fn new(name: impl Into<String>) -> Result<Self, Error> {
        let name = name.into();
        let fits =
            (1..=Self::MAX_BYTES).contains(&name.len()) && !name.chars().any(char::is_control);
        if fits {
            Ok(Self(name))
        } else {
            Err(Error::Invalid(
                "an instance name is 1 to 63 bytes of UTF-8 with no control characters",
            ))
        }
    }

    /// The name as it is written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The host name an advertised instance's addresses are told under. Its ASCII letters and digits make the start of
    /// the label, for whoever reads the packets; a hash of the whole name ends it, so two instance names never share a
    /// host name, and none takes the name of the machine itself, which its OS answers for.
    ///
    /// Only mdns-sd tells addresses under a host name of jeopseon's; on iOS, the system tells them under its own.
    #[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
    pub(super) fn host_name(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};

        const HASH_LEN: usize = 16;
        const READABLE_MAX_LEN: usize = InstanceName::MAX_BYTES - 1 - HASH_LEN;

        let mut readable = String::with_capacity(READABLE_MAX_LEN);
        for c in self.0.chars() {
            if readable.len() == READABLE_MAX_LEN {
                break;
            }
            if c.is_ascii_alphanumeric() {
                readable.push(c.to_ascii_lowercase());
            } else if !readable.is_empty() && !readable.ends_with('-') {
                readable.push('-');
            }
        }
        let readable = readable.trim_end_matches('-');

        let mut hasher = DefaultHasher::new();
        self.0.hash(&mut hasher);
        let hash = hasher.finish();
        if readable.is_empty() {
            format!("{hash:0HASH_LEN$x}.local.")
        } else {
            format!("{readable}-{hash:0HASH_LEN$x}.local.")
        }
    }
}

impl fmt::Display for InstanceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(name: &str) -> InstanceName {
        InstanceName::new(name).expect("a test name keeps the rules")
    }

    #[test]
    fn a_service_type_is_an_underscored_name_and_a_protocol_in_local() {
        for text in [
            "_example._tcp.local.",
            "_x._udp.local.",
            "_a-b-c._tcp.local.",
            "_print3r._tcp.local.",
            "_fifteen-letter1._udp.local.",
        ] {
            let service_type = ServiceType::new(text).expect("the type keeps the rules");
            assert_eq!(service_type.as_str(), text);
        }
    }

    #[test]
    fn a_service_type_that_breaks_a_rule_is_refused() {
        for text in [
            "",
            "example._tcp.local.",
            "_example._sctp.local.",
            "_example._tcp.local",
            "_example._tcp",
            "_._tcp.local.",
            "_sixteen-letters1._tcp.local.",
            "_123._tcp.local.",
            "_-ab._tcp.local.",
            "_ab-._tcp.local.",
            "_a--b._tcp.local.",
            "_ex ample._tcp.local.",
            "_exämple._tcp.local.",
            "_a.b._tcp.local.",
            "_example._tcp.example.",
        ] {
            assert!(
                matches!(ServiceType::new(text), Err(Error::Invalid(_))),
                "{text:?} was taken"
            );
        }
    }

    #[test]
    fn an_instance_name_is_any_visible_text_up_to_63_bytes() {
        for name in [
            "Kitchen speaker".to_owned(),
            r"dots. and \backslashes\".to_owned(),
            "거실 스피커".to_owned(),
            "😀".repeat(15),
            "a".repeat(63),
        ] {
            assert_eq!(instance(&name).as_str(), name);
        }
    }

    #[test]
    fn an_instance_name_that_is_empty_too_long_or_has_a_control_character_is_refused() {
        for name in [
            String::new(),
            "a".repeat(64),
            "가".repeat(22),
            "line\nbreak".to_owned(),
            "bell\u{7}".to_owned(),
            "delete\u{7f}".to_owned(),
            "next\u{85}line".to_owned(),
        ] {
            assert!(
                matches!(InstanceName::new(name.clone()), Err(Error::Invalid(_))),
                "{name:?} was taken"
            );
        }
    }

    #[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
    #[test]
    fn the_host_name_is_the_instance_name_as_a_label_and_a_hash() {
        let host = instance("Kitchen speaker").host_name();

        assert!(host.starts_with("kitchen-speaker-"), "{host}");
        assert!(host.ends_with(".local."), "{host}");
        assert_ne!(instance("macbook").host_name(), "macbook.local.");
    }

    #[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
    #[test]
    fn every_instance_name_makes_a_host_label_mdns_can_carry() {
        for name in [
            "Kitchen speaker".to_owned(),
            "거실".to_owned(),
            "--".to_owned(),
            "a".repeat(63),
            "😀".repeat(15),
            "a.b".to_owned(),
            format!("{}é", "a".repeat(46)),
        ] {
            let host = instance(&name).host_name();
            let label = host
                .strip_suffix(".local.")
                .expect("a host name is in local.");

            assert!((1..=63).contains(&label.len()), "{host}");
            assert!(
                label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{host}"
            );
            assert!(!label.starts_with('-') && !label.ends_with('-'), "{host}");
        }
    }

    #[cfg(not(any(target_os = "ios", jeopseon_dns_sd)))]
    #[test]
    fn names_written_alike_get_different_host_names() {
        assert_ne!(
            instance("Room 1").host_name(),
            instance("room-1").host_name()
        );
        assert_ne!(instance("거실").host_name(), instance("침실").host_name());
    }
}

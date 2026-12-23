use super::{Error, State};

pub(super) fn home(edition: &str) -> bool {
    let id = edition.to_ascii_lowercase();
    id.starts_with("core") || id.starts_with("home") || id == "starter"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    DeniedByPolicy,
    AllowedByPolicy,
    Local { denied: bool },
}

impl Access {
    pub(super) fn read(
        policy: Option<bool>,
        local: impl FnOnce() -> Result<bool, Error>,
    ) -> Result<Self, Error> {
        Ok(match policy {
            Some(true) => Self::DeniedByPolicy,
            Some(false) => Self::AllowedByPolicy,
            None => Self::Local { denied: local()? },
        })
    }

    // Ask only for facts that can still change the answer. In particular, a policy
    // denial does not depend on access to the service manager or COM.
    pub(super) fn state(
        self,
        running: impl FnOnce() -> Result<bool, Error>,
        firewall: impl FnOnce() -> Result<Firewall, Error>,
    ) -> Result<State, Error> {
        Ok(match self {
            Self::DeniedByPolicy => State::BlockedByPolicy,
            Self::Local { denied: true } => State::Disabled,
            _ if running()? && firewall()?.open() => State::Enabled,
            _ => State::Disabled,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum Profile {
    FirewallOff,
    BlockAll,
    GroupEnabled(bool),
}

#[derive(Default)]
pub(super) struct Firewall {
    pub(super) needed: i32,
    pub(super) blocked: bool,
}

impl Firewall {
    pub(super) fn include(&mut self, bit: i32, profile: Profile) {
        match profile {
            Profile::FirewallOff | Profile::GroupEnabled(true) => {}
            Profile::BlockAll => self.blocked = true,
            Profile::GroupEnabled(false) => self.needed |= bit,
        }
    }

    pub(super) fn open(&self) -> bool {
        !self.blocked && self.needed == 0
    }

    pub(super) fn verify(&self) -> Result<(), Error> {
        if self.open() {
            Ok(())
        } else {
            Err(Error::FirewallBlocked)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_editions_do_not_host() {
        for id in [
            "Core",
            "CoreN",
            "CoreSingleLanguage",
            "CoreCountrySpecific",
            "Home",
        ] {
            assert!(home(id));
        }
        assert!(!home("Professional"));
        assert!(!home("ServerStandardCore"));
    }

    #[test]
    fn policy_overrides_local_in_both_directions() -> Result<(), Error> {
        let firewall = || Ok(Firewall::default());
        let denied = Access::read(Some(true), || Ok(false))?;
        assert_eq!(denied.state(|| Ok(true), firewall)?, State::BlockedByPolicy);
        let allowed = Access::read(Some(false), || Ok(true))?;
        assert_eq!(allowed.state(|| Ok(true), firewall)?, State::Enabled);
        assert_eq!(
            Access::read(None, || Ok(true))?.state(|| Ok(true), firewall)?,
            State::Disabled
        );
        assert!(Access::read(None, || Err(Error::PermissionDenied)).is_err());
        Ok(())
    }

    #[test]
    fn stopped_service_keeps_connections_off() -> Result<(), Error> {
        assert_eq!(
            Access::Local { denied: false }.state(|| Ok(false), || unreachable!())?,
            State::Disabled
        );
        Ok(())
    }

    #[test]
    fn unreadable_firewall_is_an_error() {
        let result = Access::AllowedByPolicy.state(|| Ok(true), || Err(Error::PermissionDenied));
        assert!(matches!(result, Err(Error::PermissionDenied)));
    }

    #[test]
    fn every_profile_must_allow_connections() -> Result<(), Error> {
        let mut firewall = Firewall::default();
        firewall.include(1, Profile::GroupEnabled(true));
        firewall.include(2, Profile::FirewallOff);
        assert!(firewall.open());
        firewall.include(4, Profile::GroupEnabled(false));
        assert_eq!(firewall.needed, 4);
        assert!(matches!(firewall.verify(), Err(Error::FirewallBlocked)));
        assert_eq!(
            Access::AllowedByPolicy.state(|| Ok(true), || Ok(firewall))?,
            State::Disabled
        );
        Ok(())
    }

    #[test]
    fn blocking_all_inbound_traffic_cannot_be_fixed_by_a_rule() {
        let mut firewall = Firewall::default();
        firewall.include(1, Profile::BlockAll);
        firewall.include(2, Profile::GroupEnabled(true));
        assert!(!firewall.open());
        assert_eq!(firewall.needed, 0);
    }
}

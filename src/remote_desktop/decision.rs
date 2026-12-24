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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    CheckNlaPolicy,
    RequireNla,
    VerifyNla,
    StartService,
    EnableGroup(i32),
    VerifyReady,
    AllowConnections,
    VerifyEnabled,
    RestoreDenial,
    DisableGroup(i32),
    UndoStart,
}

// Keep the order and the compensation for each change independent of Windows.
// Only a local denial belongs to us to lift, even if policy overrides a local denial.
pub(super) fn enable(
    access: Access,
    running: bool,
    firewall: &Firewall,
    mut run: impl FnMut(Step) -> Result<(), Error>,
) -> Result<State, Error> {
    if access == Access::DeniedByPolicy {
        return Ok(State::BlockedByPolicy);
    }
    let denied = matches!(access, Access::Local { denied: true });
    if !denied && running && firewall.open() {
        return Ok(State::Enabled);
    }

    run(Step::CheckNlaPolicy)?;
    if firewall.blocked {
        return Err(Error::FirewallBlocked);
    }
    run(Step::RequireNla)?;
    run(Step::VerifyNla)?;
    let mut undo = Vec::new();
    let result = (|| {
        if !running {
            // A start may time out after Windows accepts it. UndoStart checks ownership.
            undo.push(Step::UndoStart);
            run(Step::StartService)?;
        }
        if firewall.needed != 0 {
            // The call can fail after changing only part of the requested mask.
            undo.push(Step::DisableGroup(firewall.needed));
            run(Step::EnableGroup(firewall.needed))?;
        }
        if denied {
            run(Step::VerifyReady)?;
            run(Step::AllowConnections)?;
            undo.push(Step::RestoreDenial);
        }
        run(Step::VerifyEnabled)
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for step in undo.into_iter().rev() {
            if let Err(failure) = run(step) {
                failures.push(format!("{step:?} ({failure})"));
            }
        }
        if !failures.is_empty() {
            return Err(Error::Failed(format!(
                "{error}. Could not restore {}",
                failures.join(", ")
            )));
        }
        return Err(error);
    }
    Ok(State::Enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::{
        AllowConnections, CheckNlaPolicy, DisableGroup, EnableGroup, RequireNla, RestoreDenial,
        StartService, UndoStart, VerifyEnabled, VerifyNla, VerifyReady,
    };

    fn partial() -> Firewall {
        let mut firewall = Firewall::default();
        firewall.include(1, Profile::GroupEnabled(true));
        firewall.include(2, Profile::GroupEnabled(false));
        firewall
    }

    #[test]
    fn enabled_and_policy_blocked_hosts_need_no_steps() -> Result<(), Error> {
        for (access, expected) in [
            (Access::AllowedByPolicy, State::Enabled),
            (Access::Local { denied: false }, State::Enabled),
            (Access::DeniedByPolicy, State::BlockedByPolicy),
        ] {
            assert_eq!(
                enable(access, true, &Firewall::default(), |_| unreachable!())?,
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn failed_preparation_never_lifts_a_denial() {
        for failure in [StartService, EnableGroup(2), VerifyReady] {
            let result = enable(Access::Local { denied: true }, false, &partial(), |step| {
                assert!(!matches!(step, AllowConnections | RestoreDenial));
                if step == failure {
                    Err(Error::PermissionDenied)
                } else {
                    Ok(())
                }
            });
            assert!(matches!(result, Err(Error::PermissionDenied)));
        }
    }

    #[test]
    fn repair_only_the_closed_profile_without_touching_local_access() -> Result<(), Error> {
        let mut steps = Vec::new();
        let state = enable(Access::Local { denied: false }, true, &partial(), |step| {
            steps.push(step);
            Ok(())
        })?;
        assert_eq!(state, State::Enabled);
        assert_eq!(
            steps,
            [
                CheckNlaPolicy,
                RequireNla,
                VerifyNla,
                EnableGroup(2),
                VerifyEnabled
            ]
        );
        Ok(())
    }

    #[test]
    fn failed_repair_preserves_existing_access() {
        for failure in [EnableGroup(2), VerifyEnabled] {
            let mut open = 1;
            let result = enable(Access::Local { denied: false }, true, &partial(), |step| {
                match step {
                    EnableGroup(mask) => open |= mask,
                    DisableGroup(mask) => open &= !mask,
                    CheckNlaPolicy | RequireNla | VerifyNla | VerifyEnabled => {}
                    _ => panic!("unexpected change {step:?}"),
                }
                if step == failure {
                    Err(Error::FirewallBlocked)
                } else {
                    Ok(())
                }
            });
            assert!(matches!(result, Err(Error::FirewallBlocked)));
            assert_eq!(open, 1);
        }
    }

    #[test]
    fn local_denial_is_lifted_last_and_restored_on_failure() {
        let mut steps = Vec::new();
        let result = enable(Access::Local { denied: true }, false, &partial(), |step| {
            steps.push(step);
            if step == VerifyEnabled {
                Err(Error::ServiceNotRunning)
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(Error::ServiceNotRunning)));
        assert_eq!(
            steps,
            [
                CheckNlaPolicy,
                RequireNla,
                VerifyNla,
                StartService,
                EnableGroup(2),
                VerifyReady,
                AllowConnections,
                VerifyEnabled,
                RestoreDenial,
                DisableGroup(2),
                UndoStart,
            ]
        );
    }

    #[test]
    fn policy_allows_repair_of_a_stopped_service() -> Result<(), Error> {
        let mut steps = Vec::new();
        let state = enable(
            Access::AllowedByPolicy,
            false,
            &Firewall::default(),
            |step| {
                steps.push(step);
                Ok(())
            },
        )?;
        assert_eq!(state, State::Enabled);
        assert_eq!(
            steps,
            [
                CheckNlaPolicy,
                RequireNla,
                VerifyNla,
                StartService,
                VerifyEnabled
            ]
        );
        Ok(())
    }

    #[test]
    fn block_all_prevents_every_write() {
        let mut firewall = partial();
        firewall.include(4, Profile::BlockAll);
        let result = enable(Access::Local { denied: true }, false, &firewall, |step| {
            assert_eq!(step, CheckNlaPolicy);
            Ok(())
        });
        assert!(matches!(result, Err(Error::FirewallBlocked)));
    }

    #[test]
    fn nla_must_be_allowed_and_verified_before_opening_anything() {
        for failure in [CheckNlaPolicy, VerifyNla] {
            let result = enable(Access::AllowedByPolicy, false, &partial(), |step| {
                assert!(matches!(step, CheckNlaPolicy | RequireNla | VerifyNla));
                if step == failure {
                    Err(Error::NlaDisabledByPolicy)
                } else {
                    Ok(())
                }
            });
            assert!(matches!(result, Err(Error::NlaDisabledByPolicy)));
        }
    }

    #[test]
    fn continue_rollback_if_a_restore_fails() {
        let mut stopped = false;
        let result = enable(Access::AllowedByPolicy, false, &partial(), |step| {
            match step {
                VerifyEnabled => return Err(Error::FirewallBlocked),
                DisableGroup(2) => return Err(Error::PermissionDenied),
                UndoStart => stopped = true,
                RestoreDenial | AllowConnections => panic!("policy owns access"),
                _ => {}
            }
            Ok(())
        });
        assert!(matches!(result, Err(Error::Failed(_))));
        assert!(stopped);
    }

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

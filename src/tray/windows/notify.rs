//! The version 4 notification area protocol, independent of the window and message loop.

use std::cell::Cell;

use super::Error;

pub(super) const ID: u32 = 1;

// windows-sys omits the NIN_KEYSELECT macro from shellapi.h.
#[cfg(windows)]
use windows_sys::Win32::UI::{
    Shell::{NIN_SELECT, NINF_KEY},
    WindowsAndMessaging::WM_CONTEXTMENU,
};

// The same wire values for running the protocol tests off Windows.
#[cfg(not(windows))]
const NIN_SELECT: u32 = 0x0400;
#[cfg(not(windows))]
const NINF_KEY: u32 = 1;
#[cfg(not(windows))]
const WM_CONTEXTMENU: u32 = 0x007b;

const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const DUPLICATE_KEY_MS: u32 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Click,
    Menu,
}

#[derive(Default)]
pub(super) struct Notifications {
    last_key: Cell<Option<u32>>,
}

impl Notifications {
    // Version 4 packs the icon ID and notification into the upper and lower words of lParam.
    pub(super) fn action(&self, param: isize, time_ms: u32) -> Option<Action> {
        let words = param.cast_unsigned() & 0xffff_ffff;
        let packed = u32::try_from(words).expect("two 16-bit words");
        if packed >> 16 != ID {
            return None;
        }
        match packed & 0xffff {
            NIN_SELECT => {
                self.last_key.set(None);
                Some(Action::Click)
            }
            NIN_KEYSELECT => {
                // Enter can deliver two adjacent notifications. Use queue time so a busy window
                // does not collapse distinct presses when it catches up. The clock wraps at 32 bits.
                if self
                    .last_key
                    .get()
                    .is_some_and(|last| time_ms.wrapping_sub(last) < DUPLICATE_KEY_MS)
                {
                    return None;
                }
                self.last_key.set(Some(time_ms));
                Some(Action::Click)
            }
            WM_CONTEXTMENU => {
                self.last_key.set(None);
                Some(Action::Menu)
            }
            // The shell may also send the underlying mouse messages for the same activation.
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Start,
    Update,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    Add,
    Version4,
    Modify,
    Delete,
}

impl Change {
    pub(super) fn apply(
        self,
        mut send: impl FnMut(Request) -> bool,
        taskbar_present: impl FnOnce() -> bool,
    ) -> Result<(), Error> {
        if self != Self::Update && send(Request::Add) {
            if !send(Request::Version4) {
                // Never leave a legacy icon that would deliver a different callback format.
                send(Request::Delete);
                return Err(Error::System("NIM_SETVERSION"));
            }
            return Ok(());
        }
        // A DPI change can broadcast TaskbarCreated while the old icon still exists.
        if self != Self::Start && send(Request::Modify) {
            return Ok(());
        }
        if taskbar_present() {
            return Err(Error::System("Shell_NotifyIconW"));
        }
        // Keep the window and latest state. Explorer will announce the new taskbar.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Request::{Add, Delete, Modify, Version4};

    #[test]
    fn only_the_semantic_notification_activates_the_icon() {
        let events = Notifications::default();
        // Left down, up, select, right down, up, context menu. Ignore another icon's select.
        let sequence = [
            0x1_0201, 0x1_0202, 0x1_0400, 0x1_0204, 0x1_0205, 0x1_007b, 0x2_0400,
        ];
        let actions: Vec<_> = sequence
            .into_iter()
            .filter_map(|msg| events.action(msg, 1))
            .collect();
        assert_eq!(actions, [Action::Click, Action::Menu]);
        assert_eq!(events.action(0x1_0400, 2), Some(Action::Click));
        assert_eq!(events.action(0x1_0400, 3), Some(Action::Click));
    }

    #[test]
    fn repeated_key_notification_is_one_activation_even_across_clock_wrap() {
        let events = Notifications::default();
        assert_eq!(events.action(0x1_0401, u32::MAX - 5), Some(Action::Click));
        assert_eq!(events.action(0x1_0401, 2), None);
        assert_eq!(events.action(0x1_0401, 100), Some(Action::Click));
        assert_eq!(events.action(0x1_007b, 101), Some(Action::Menu));
        assert_eq!(events.action(0x1_0401, 102), Some(Action::Click));
    }

    #[test]
    fn every_add_sets_the_version_and_a_failed_version_leaves_no_legacy_icon() {
        for change in [Change::Start, Change::Restore] {
            let mut calls = vec![];
            assert!(
                change
                    .apply(
                        |op| {
                            calls.push(op);
                            true
                        },
                        || true
                    )
                    .is_ok()
            );
            assert_eq!(calls, [Add, Version4]);
            calls.clear();
            assert!(
                change
                    .apply(
                        |op| {
                            calls.push(op);
                            op != Version4
                        },
                        || true
                    )
                    .is_err()
            );
            assert_eq!(calls, [Add, Version4, Delete]);
        }
    }

    #[test]
    fn a_missing_taskbar_defers_start_and_updates_but_a_present_one_reports_failures() {
        for change in [Change::Start, Change::Update, Change::Restore] {
            assert!(change.apply(|_| false, || false).is_ok());
            assert!(change.apply(|_| false, || true).is_err());
        }
        let mut calls = vec![];
        assert!(
            Change::Restore
                .apply(
                    |op| {
                        calls.push(op);
                        op == Modify
                    },
                    || true
                )
                .is_ok()
        );
        assert_eq!(calls, [Add, Modify]);
    }
}

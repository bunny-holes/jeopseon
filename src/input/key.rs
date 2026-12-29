//! Keys, named by their USB HID usage, and the tables that turn them into each OS's key codes and back.

/// A key of a keyboard, named by its usage on the keyboard page (0x07) of the USB HID usage tables.
///
/// A usage names a key by where it is, not by what it types: [`Key::from_usage`]`(0x04)` is the key that types "a" on
/// a US layout and "q" on a French one. What a key types is up to the layout of the computer it is put in. The
/// modifiers are 0xE0 to 0xE7: left Control, Shift, Alt (Option) and GUI (Command, Windows), then the right ones.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key(u8);

impl Key {
    /// The key with this usage, or `None` when the keyboard page has no key there: 0x00 to 0x03, which say there is no
    /// key or that the keyboard failed, 0xA5 to 0xAF, 0xDE and 0xDF, and above 0xE7.
    pub fn from_usage(usage: u16) -> Option<Key> {
        let usage = u8::try_from(usage).ok()?;
        matches!(usage, 0x04..=0xA4 | 0xB0..=0xDD | 0xE0..=0xE7).then_some(Key(usage))
    }

    /// The usage of this key on the keyboard page.
    pub fn usage(self) -> u16 {
        u16::from(self.0)
    }
}

/// The keys of the shortcuts a gesture goes in as where the OS takes no gesture put in.
#[cfg(any(windows, test))]
impl Key {
    pub(crate) const D: Key = Key(0x07);
    pub(crate) const ESCAPE: Key = Key(0x29);
    pub(crate) const TAB: Key = Key(0x2B);
    pub(crate) const RIGHT_ARROW: Key = Key(0x4F);
    pub(crate) const LEFT_ARROW: Key = Key(0x50);
    pub(crate) const LEFT_CONTROL: Key = Key(0xE0);
    pub(crate) const LEFT_GUI: Key = Key(0xE3);
    pub(crate) const RIGHT_CONTROL: Key = Key(0xE4);
}

/// Each key the Mac has a virtual key code for (`kVK_…` in Carbon's `Events.h`), with that code, in usage order.
#[cfg(any(target_os = "macos", test))]
const MAC: &[(u8, u16)] = &[
    (0x04, 0x00), // a
    (0x05, 0x0B), // b
    (0x06, 0x08), // c
    (0x07, 0x02), // d
    (0x08, 0x0E), // e
    (0x09, 0x03), // f
    (0x0A, 0x05), // g
    (0x0B, 0x04), // h
    (0x0C, 0x22), // i
    (0x0D, 0x26), // j
    (0x0E, 0x28), // k
    (0x0F, 0x25), // l
    (0x10, 0x2E), // m
    (0x11, 0x2D), // n
    (0x12, 0x1F), // o
    (0x13, 0x23), // p
    (0x14, 0x0C), // q
    (0x15, 0x0F), // r
    (0x16, 0x01), // s
    (0x17, 0x11), // t
    (0x18, 0x20), // u
    (0x19, 0x09), // v
    (0x1A, 0x0D), // w
    (0x1B, 0x07), // x
    (0x1C, 0x10), // y
    (0x1D, 0x06), // z
    (0x1E, 0x12), // 1
    (0x1F, 0x13), // 2
    (0x20, 0x14), // 3
    (0x21, 0x15), // 4
    (0x22, 0x17), // 5
    (0x23, 0x16), // 6
    (0x24, 0x1A), // 7
    (0x25, 0x1C), // 8
    (0x26, 0x19), // 9
    (0x27, 0x1D), // 0
    (0x28, 0x24), // Return
    (0x29, 0x35), // Escape
    (0x2A, 0x33), // Backspace (Delete on a Mac)
    (0x2B, 0x30), // Tab
    (0x2C, 0x31), // Space
    (0x2D, 0x1B), // -
    (0x2E, 0x18), // =
    (0x2F, 0x21), // [
    (0x30, 0x1E), // ]
    (0x31, 0x2A), // \
    (0x32, 0x2A), // the key beside Return on an ISO keyboard, where the Mac has its \
    (0x33, 0x29), // ;
    (0x34, 0x27), // '
    (0x35, 0x32), // `
    (0x36, 0x2B), // ,
    (0x37, 0x2F), // .
    (0x38, 0x2C), // /
    (0x39, 0x39), // Caps Lock
    (0x3A, 0x7A), // F1
    (0x3B, 0x78), // F2
    (0x3C, 0x63), // F3
    (0x3D, 0x76), // F4
    (0x3E, 0x60), // F5
    (0x3F, 0x61), // F6
    (0x40, 0x62), // F7
    (0x41, 0x64), // F8
    (0x42, 0x65), // F9
    (0x43, 0x6D), // F10
    (0x44, 0x67), // F11
    (0x45, 0x6F), // F12
    (0x49, 0x72), // Insert, where the Mac has Help
    (0x4A, 0x73), // Home
    (0x4B, 0x74), // Page Up
    (0x4C, 0x75), // Delete (forward)
    (0x4D, 0x77), // End
    (0x4E, 0x79), // Page Down
    (0x4F, 0x7C), // Right
    (0x50, 0x7B), // Left
    (0x51, 0x7D), // Down
    (0x52, 0x7E), // Up
    (0x53, 0x47), // Num Lock, where the Mac has Clear
    (0x54, 0x4B), // keypad /
    (0x55, 0x43), // keypad *
    (0x56, 0x4E), // keypad -
    (0x57, 0x45), // keypad +
    (0x58, 0x4C), // keypad Enter
    (0x59, 0x53), // keypad 1
    (0x5A, 0x54), // keypad 2
    (0x5B, 0x55), // keypad 3
    (0x5C, 0x56), // keypad 4
    (0x5D, 0x57), // keypad 5
    (0x5E, 0x58), // keypad 6
    (0x5F, 0x59), // keypad 7
    (0x60, 0x5B), // keypad 8
    (0x61, 0x5C), // keypad 9
    (0x62, 0x52), // keypad 0
    (0x63, 0x41), // keypad .
    (0x64, 0x0A), // the key beside left Shift on an ISO keyboard (ISO section)
    (0x65, 0x6E), // Application (context menu)
    (0x67, 0x51), // keypad =
    (0x68, 0x69), // F13
    (0x69, 0x6B), // F14
    (0x6A, 0x71), // F15
    (0x6B, 0x6A), // F16
    (0x6C, 0x40), // F17
    (0x6D, 0x4F), // F18
    (0x6E, 0x50), // F19
    (0x6F, 0x5A), // F20
    (0x7F, 0x4A), // Mute
    (0x80, 0x48), // Volume Up
    (0x81, 0x49), // Volume Down
    (0x85, 0x5F), // keypad , (JIS)
    (0x87, 0x5E), // International 1: Ro, the JIS underscore
    (0x89, 0x5D), // International 3: Yen
    (0x90, 0x68), // LANG1: Kana, Hangul
    (0x91, 0x66), // LANG2: Eisu, Hanja
    (0xE0, 0x3B), // left Control
    (0xE1, 0x38), // left Shift
    (0xE2, 0x3A), // left Alt (Option)
    (0xE3, 0x37), // left GUI (Command)
    (0xE4, 0x3E), // right Control
    (0xE5, 0x3C), // right Shift
    (0xE6, 0x3D), // right Alt (Option)
    (0xE7, 0x36), // right GUI (Command)
];

/// The Mac's virtual key code for `key`, or `None` when the Mac has no such key (Print Screen, Scroll Lock, Pause
/// and others).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn to_mac(key: Key) -> Option<u16> {
    MAC.iter()
        .find(|(usage, _)| *usage == key.0)
        .map(|(_, code)| *code)
}

/// The key with the Mac's virtual key code `code`, or `None` for a code no key here has (the Fn key, for one).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn from_mac(code: u16) -> Option<Key> {
    MAC.iter()
        .find(|(_, mac)| *mac == code)
        .map(|(usage, _)| Key(*usage))
}

/// Each key Windows has a scan code for, with that code in scan code set 1 as Windows' keyboard messages carry it
/// (0xE0 in the high byte for an extended key), in usage order. From Microsoft's "Keyboard Input" overview, its table
/// of scan codes.
#[cfg(any(windows, test))]
const WINDOWS: &[(u8, u16)] = &[
    (0x04, 0x1E),   // a
    (0x05, 0x30),   // b
    (0x06, 0x2E),   // c
    (0x07, 0x20),   // d
    (0x08, 0x12),   // e
    (0x09, 0x21),   // f
    (0x0A, 0x22),   // g
    (0x0B, 0x23),   // h
    (0x0C, 0x17),   // i
    (0x0D, 0x24),   // j
    (0x0E, 0x25),   // k
    (0x0F, 0x26),   // l
    (0x10, 0x32),   // m
    (0x11, 0x31),   // n
    (0x12, 0x18),   // o
    (0x13, 0x19),   // p
    (0x14, 0x10),   // q
    (0x15, 0x13),   // r
    (0x16, 0x1F),   // s
    (0x17, 0x14),   // t
    (0x18, 0x16),   // u
    (0x19, 0x2F),   // v
    (0x1A, 0x11),   // w
    (0x1B, 0x2D),   // x
    (0x1C, 0x15),   // y
    (0x1D, 0x2C),   // z
    (0x1E, 0x02),   // 1
    (0x1F, 0x03),   // 2
    (0x20, 0x04),   // 3
    (0x21, 0x05),   // 4
    (0x22, 0x06),   // 5
    (0x23, 0x07),   // 6
    (0x24, 0x08),   // 7
    (0x25, 0x09),   // 8
    (0x26, 0x0A),   // 9
    (0x27, 0x0B),   // 0
    (0x28, 0x1C),   // Enter
    (0x29, 0x01),   // Escape
    (0x2A, 0x0E),   // Backspace
    (0x2B, 0x0F),   // Tab
    (0x2C, 0x39),   // Space
    (0x2D, 0x0C),   // -
    (0x2E, 0x0D),   // =
    (0x2F, 0x1A),   // [
    (0x30, 0x1B),   // ]
    (0x31, 0x2B),   // \
    (0x32, 0x2B), // the key beside Enter on an ISO keyboard, which Windows gives the scan code of \
    (0x33, 0x27), // ;
    (0x34, 0x28), // '
    (0x35, 0x29), // `
    (0x36, 0x33), // ,
    (0x37, 0x34), // .
    (0x38, 0x35), // /
    (0x39, 0x3A), // Caps Lock
    (0x3A, 0x3B), // F1
    (0x3B, 0x3C), // F2
    (0x3C, 0x3D), // F3
    (0x3D, 0x3E), // F4
    (0x3E, 0x3F), // F5
    (0x3F, 0x40), // F6
    (0x40, 0x41), // F7
    (0x41, 0x42), // F8
    (0x42, 0x43), // F9
    (0x43, 0x44), // F10
    (0x44, 0x57), // F11
    (0x45, 0x58), // F12
    (0x46, 0xE037), // Print Screen
    (0x47, 0x46), // Scroll Lock
    (0x48, 0x45), // Pause, as Windows' messages carry it; it is put in by its virtual key
    (0x49, 0xE052), // Insert
    (0x4A, 0xE047), // Home
    (0x4B, 0xE049), // Page Up
    (0x4C, 0xE053), // Delete
    (0x4D, 0xE04F), // End
    (0x4E, 0xE051), // Page Down
    (0x4F, 0xE04D), // Right
    (0x50, 0xE04B), // Left
    (0x51, 0xE050), // Down
    (0x52, 0xE048), // Up
    (0x53, 0xE045), // Num Lock, as Windows' messages carry it; it is put in by its virtual key
    (0x54, 0xE035), // keypad /
    (0x55, 0x37), // keypad *
    (0x56, 0x4A), // keypad -
    (0x57, 0x4E), // keypad +
    (0x58, 0xE01C), // keypad Enter
    (0x59, 0x4F), // keypad 1
    (0x5A, 0x50), // keypad 2
    (0x5B, 0x51), // keypad 3
    (0x5C, 0x4B), // keypad 4
    (0x5D, 0x4C), // keypad 5
    (0x5E, 0x4D), // keypad 6
    (0x5F, 0x47), // keypad 7
    (0x60, 0x48), // keypad 8
    (0x61, 0x49), // keypad 9
    (0x62, 0x52), // keypad 0
    (0x63, 0x53), // keypad .
    (0x64, 0x56), // the key beside left Shift on an ISO keyboard
    (0x65, 0xE05D), // Application (context menu)
    (0x67, 0x59), // keypad =
    (0x68, 0x64), // F13
    (0x69, 0x65), // F14
    (0x6A, 0x66), // F15
    (0x6B, 0x67), // F16
    (0x6C, 0x68), // F17
    (0x6D, 0x69), // F18
    (0x6E, 0x6A), // F19
    (0x6F, 0x6B), // F20
    (0x70, 0x6C), // F21
    (0x71, 0x6D), // F22
    (0x72, 0x6E), // F23
    (0x73, 0x76), // F24
    (0x7F, 0xE020), // Mute
    (0x80, 0xE030), // Volume Up
    (0x81, 0xE02E), // Volume Down
    (0x85, 0x7E), // keypad , (Brazilian)
    (0x87, 0x73), // International 1: Ro
    (0x88, 0x70), // International 2: Katakana/Hiragana
    (0x89, 0x7D), // International 3: Yen
    (0x8A, 0x79), // International 4: Henkan
    (0x8B, 0x7B), // International 5: Muhenkan
    (0x8C, 0x5C), // International 6
    (0x90, 0x72), // LANG1: Hangul, Kana
    (0x91, 0x71), // LANG2: Hanja, Eisu
    (0x92, 0x78), // LANG3: Katakana
    (0x93, 0x77), // LANG4: Hiragana
    (0xE0, 0x1D), // left Control
    (0xE1, 0x2A), // left Shift
    (0xE2, 0x38), // left Alt
    (0xE3, 0xE05B), // left GUI (Windows)
    (0xE4, 0xE01D), // right Control
    (0xE5, 0x36), // right Shift
    (0xE6, 0xE038), // right Alt (AltGr)
    (0xE7, 0xE05C), // right GUI (Windows)
];

/// Scan codes Windows' messages also carry for a key in [`WINDOWS`]: Print Screen with Alt held, and the Korean
/// keyboard's Hangul and Hanja keys. Read only, never put in.
#[cfg(any(windows, test))]
const WINDOWS_ALSO: &[(u8, u16)] = &[(0x46, 0x54), (0x90, 0xF2), (0x91, 0xF1)];

/// The scan code Windows puts `key` in with, 0xE0 in the high byte for an extended key, or `None` when this
/// module has none for it.
#[cfg(any(windows, test))]
pub(crate) fn to_windows(key: Key) -> Option<u16> {
    WINDOWS
        .iter()
        .find(|(usage, _)| *usage == key.0)
        .map(|(_, code)| *code)
}

/// The key with the scan code `code` as a Windows keyboard message carries it, 0xE0 in the high byte for an
/// extended key, or `None` for a code no key here has (the Shift Windows fakes around some keys, for one).
#[cfg(any(windows, test))]
pub(crate) fn from_windows(code: u16) -> Option<Key> {
    WINDOWS
        .iter()
        .chain(WINDOWS_ALSO)
        .find(|(_, windows)| *windows == code)
        .map(|(usage, _)| Key(*usage))
}

#[cfg(test)]
mod tests {
    use super::{Key, MAC, WINDOWS, WINDOWS_ALSO, from_mac, from_windows, to_mac, to_windows};

    #[test]
    fn a_usage_names_a_key_only_where_the_keyboard_page_has_one() {
        assert_eq!(Key::from_usage(0x04).map(Key::usage), Some(0x04));
        assert_eq!(Key::from_usage(0xE7).map(Key::usage), Some(0xE7));
        for reserved in [
            0x00, 0x01, 0x03, 0xA5, 0xAF, 0xDE, 0xDF, 0xE8, 0xFF, 0x104, 0xFFFF,
        ] {
            assert_eq!(Key::from_usage(reserved), None, "{reserved:#x}");
        }
    }

    /// Each table names keys that exist, once each, in usage order.
    fn check(table: &[(u8, u16)]) {
        for pair in table.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "{:#x} before {:#x}",
                pair[0].0,
                pair[1].0
            );
        }
        for (usage, _) in table {
            assert!(Key::from_usage(u16::from(*usage)).is_some(), "{usage:#x}");
        }
    }

    #[test]
    fn the_tables_name_each_key_once_in_order() {
        check(MAC);
        check(WINDOWS);
        assert!(MAC.iter().all(|(_, code)| *code < 0x80));
        assert!(
            WINDOWS
                .iter()
                .all(|(_, code)| matches!(code >> 8, 0x00 | 0xE0) && (code & 0xFF) < 0x80)
        );
    }

    /// Each key comes back from its code, but for the keys that share a code with a key before them.
    fn round_trip(
        table: &[(u8, u16)],
        to: fn(Key) -> Option<u16>,
        from: fn(u16) -> Option<Key>,
        shared: &[u8],
    ) {
        for (usage, code) in table {
            let key = Key(*usage);
            assert_eq!(to(key), Some(*code), "{usage:#x}");
            let back = from(*code).map(Key::usage);
            if shared.contains(usage) {
                assert_ne!(back, Some(u16::from(*usage)), "{usage:#x} shares its code");
            } else {
                assert_eq!(back, Some(u16::from(*usage)), "{usage:#x}");
            }
        }
    }

    #[test]
    fn a_key_comes_back_from_its_mac_code() {
        round_trip(MAC, to_mac, from_mac, &[0x32]);
        assert_eq!(to_mac(Key(0x46)), None, "the Mac has no Print Screen");
        assert_eq!(from_mac(0x3F), None, "nor a usage for Fn");
    }

    #[test]
    fn a_key_comes_back_from_its_windows_scan_code() {
        // ISO's key beside Enter shares \'s code, LANG5 would share F24's and is left out.
        round_trip(WINDOWS, to_windows, from_windows, &[0x32]);
        for (usage, code) in WINDOWS_ALSO {
            assert_eq!(from_windows(*code).map(Key::usage), Some(u16::from(*usage)));
            assert_ne!(
                to_windows(Key(*usage)),
                Some(*code),
                "{code:#x} is read, not put in"
            );
        }
        assert_eq!(
            from_windows(0xE02A),
            None,
            "the Shift Windows fakes is no key"
        );
        assert_eq!(from_windows(0x21D), None, "nor the Control AltGr fakes");
    }
}

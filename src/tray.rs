//! One status icon, its tooltip and an optional native menu.
//!
//! | | macOS | Windows | Linux, iOS and the rest |
//! | --- | --- | --- | --- |
//! | Binds | Cocoa: `objc2-app-kit`, `objc2-foundation`, `objc2` | Win32: `windows-sys` | `Error::Unsupported` |
//!
//! The mechanism above those OS bindings is a Rust implementation written here. The OS owns the bar.
//! Safe Rust bindings to the remaining calls, found or written here, could replace the unsafe parts of each
//! platform's `sys.rs`.
//!
//! Start, update and drop on the main thread on macOS. Keep the app's `AppKit` loop running and forward events
//! from a receiver thread into it. Windows runs a hidden top-level window on its own thread in the calling
//! session. If the taskbar is absent, the window waits for `TaskbarCreated` and uses the latest update.
//! It also restores the icon after Explorer restarts and listens for theme and scale changes.
//! Drop removes the icon. Forced termination can bypass cleanup and leave an icon until Explorer refreshes.
//!
//! ```no_run
//! use jeopseon::tray::{Icon, Item, Tray};
//!
//! let square = Icon::draw(|_, alpha| alpha.fill(255));
//! let menu = vec![Item::Action { label: "Close".into(), checked: false }];
//! let (mut tray, events) = Tray::start(&square, "Square", menu.clone())?;
//! tray.update(&square, "New tip", menu)?;
//! // Keep tray alive and pass events to the app. See examples/tray.rs for both event loops.
//! # Ok::<(), jeopseon::tray::Error>(())
//! ```

use std::sync::mpsc::{self, Receiver};

#[cfg(any(test, windows, target_os = "macos"))]
mod menu;
#[cfg(any(test, windows))]
#[path = "tray/windows/notify.rs"]
mod notify;

#[cfg(target_os = "macos")]
#[path = "tray/macos/sys.rs"]
mod platform;
#[cfg(windows)]
#[path = "tray/windows/sys.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::{Error, Event, Icon, Item, mpsc};

    pub(super) enum Handle {}

    impl Handle {
        pub(super) fn start(
            _: &Icon,
            _: &str,
            _: Vec<Item>,
            _: mpsc::Sender<Event>,
        ) -> Result<Self, Error> {
            Err(Error::Unsupported)
        }

        pub(super) fn update(&mut self, _: &Icon, _: &str, _: Vec<Item>) -> Result<(), Error> {
            match *self {}
        }
    }
}

/// Why the icon could not be placed or changed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A tip or menu label contains a control character or exceeds 127 UTF-16 units.
    #[error("invalid tray text")]
    InvalidText,
    /// More than 32 entries, an empty label, or a separator without an action on either side.
    #[error("invalid tray menu")]
    InvalidMenu,
    /// `AppKit` requires the main thread.
    #[error("start the tray on the main thread")]
    MainThread,
    /// The window, icon or menu could not be created or updated.
    #[error("tray operation failed: {0}")]
    System(&'static str),
    /// No tray backend for this OS.
    #[error("tray is unsupported on this platform")]
    Unsupported,
}

/// A single-colour silhouette with a mask at each common scale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    masks: [Vec<u8>; 5],
}

impl Icon {
    const SIZES: [u16; 5] = [16, 20, 24, 28, 32];

    /// Draw once for each side in pixels (16, 20, 24, 28, 32). Fill the square, initially transparent,
    /// from the top left in row order. Each byte is opacity from 0 to 255. The system theme sets the colour.
    pub fn draw(mut paint: impl FnMut(u16, &mut [u8])) -> Self {
        let masks = Self::SIZES.map(|side| {
            let mut mask = vec![0; usize::from(side).pow(2)];
            paint(side, &mut mask);
            mask
        });
        Self { masks }
    }

    #[cfg(any(test, windows, target_os = "macos"))]
    fn nearest(&self, pixels: u16) -> (u16, &[u8]) {
        let (side, mask) = Self::SIZES
            .into_iter()
            .zip(&self.masks)
            .min_by_key(|(side, _)| (side.abs_diff(pixels), std::cmp::Reverse(*side)))
            .expect("an icon has five sizes");
        (side, mask)
    }
}

// Black for a template or a light bar, premultiplied white on a dark bar. The grayscale
// channels have the same order in an AppKit RGBA image and a Windows BGRA bitmap.
#[cfg(any(test, windows, target_os = "macos"))]
fn pixels(mask: &[u8], white: bool) -> Vec<[u8; 4]> {
    mask.iter()
        .map(|&alpha| {
            let value = if white { alpha } else { 0 };
            [value, value, value, alpha]
        })
        .collect()
}

/// One row in the menu shown on secondary click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A selectable label. A check mark is a snapshot and does not toggle itself.
    Action {
        /// Literal text, with no accelerator syntax.
        label: String,
        /// Show a check mark beside the label.
        checked: bool,
    },
    /// A line between groups of actions.
    Separator,
}

/// The icon's screen rectangle. Windows uses physical pixels from the primary screen's top left, y down.
/// macOS uses `AppKit` points from the primary screen's bottom left, y up. Origins can be negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge on Windows, bottom edge on macOS.
    pub y: f64,
    /// Horizontal extent.
    pub width: f64,
    /// Vertical extent.
    pub height: f64,
}

/// An action on this icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Primary activation (including Space or Enter on Windows), with the icon's current position.
    Click(Rect),
    /// Zero-based index in the menu the user saw, counting separators, even after an update.
    Selected(usize),
}

fn text(value: &str) -> Result<(), Error> {
    if value.chars().any(char::is_control) || value.encode_utf16().count() > 127 {
        return Err(Error::InvalidText);
    }
    Ok(())
}

fn validate(menu: &[Item]) -> Result<(), Error> {
    if menu.len() > 32 {
        return Err(Error::InvalidMenu);
    }
    let mut separator = false;
    for (index, item) in menu.iter().enumerate() {
        match item {
            Item::Action { label, .. } => {
                text(label)?;
                if label.trim().is_empty() {
                    return Err(Error::InvalidMenu);
                }
                separator = false;
            }
            Item::Separator if index == 0 || separator => return Err(Error::InvalidMenu),
            Item::Separator => separator = true,
        }
    }
    if separator {
        return Err(Error::InvalidMenu);
    }
    Ok(())
}

// Native commands start at one. Zero means the menu was dismissed.
#[cfg(any(test, windows, target_os = "macos"))]
fn selection(menu: &[Item], command: usize) -> Option<Event> {
    let index = command.checked_sub(1)?;
    match menu.get(index)? {
        Item::Action { .. } => Some(Event::Selected(index)),
        Item::Separator => None,
    }
}

/// Keeps the icon in the bar until dropped. On macOS this handle stays on the main thread.
pub struct Tray(platform::Handle);

impl Tray {
    /// Place an icon and return its event receiver. An empty tip clears the tooltip. An empty menu
    /// disables secondary click. On macOS call on the main thread with an `AppKit` event loop.
    ///
    /// # Errors
    /// Returns [`Error::InvalidText`] or [`Error::InvalidMenu`] for bad values, [`Error::MainThread`]
    /// off the Mac main thread, [`Error::Unsupported`] on other systems or [`Error::System`] on OS failure.
    pub fn start(
        icon: &Icon,
        tip: &str,
        menu: Vec<Item>,
    ) -> Result<(Self, Receiver<Event>), Error> {
        text(tip)?;
        validate(&menu)?;
        tracing::debug!(rows = menu.len(), "starting tray icon");
        let (tx, rx) = mpsc::channel();
        platform::Handle::start(icon, tip, menu, tx).map(|handle| (Self(handle), rx))
    }

    /// Replace the picture, tooltip and menu without removing the icon or changing the receiver.
    /// An open menu keeps its rows and indices until dismissed. The next opening uses the latest
    /// update. Pass an empty menu to disable secondary click. Invalid input leaves all three unchanged.
    ///
    /// # Errors
    /// Returns [`Error::InvalidText`] or [`Error::InvalidMenu`] for bad values, or [`Error::System`] on OS failure.
    pub fn update(&mut self, icon: &Icon, tip: &str, menu: Vec<Item>) -> Result<(), Error> {
        text(tip)?;
        validate(&menu)?;
        self.0.update(icon, tip, menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_colours_preserve_opacity_and_premultiply_edges() {
        assert_eq!(pixels(&[0, 128, 255], true), [[0; 4], [128; 4], [255; 4]]);
        assert_eq!(pixels(&[128], false), [[0, 0, 0, 128]]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn appkit_rejects_a_worker_before_creating_an_icon() {
        std::thread::spawn(|| {
            let icon = Icon::draw(|_, alpha| alpha.fill(255));
            assert!(matches!(
                Tray::start(&icon, "", vec![]),
                Err(Error::MainThread)
            ));
        })
        .join()
        .expect("the worker should return normally");
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn no_backend() {
        let icon = Icon::draw(|_, alpha| alpha.fill(255));
        assert!(matches!(
            Tray::start(&icon, "", vec![]),
            Err(Error::Unsupported)
        ));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "places an icon in the current Windows desktop session"]
    fn place_update_and_remove() {
        let square = Icon::draw(|_, alpha| alpha.fill(255));
        let (mut tray, events) = Tray::start(&square, "Square", vec![]).expect("place the icon");
        let line = Icon::draw(|n, alpha| alpha[..usize::from(n)].fill(255));
        tray.update(
            &line,
            "Line",
            vec![Item::Action {
                label: "Line".into(),
                checked: true,
            }],
        )
        .expect("change the icon, tip and menu");
        drop(tray);
        assert_eq!(events.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn scale_chooses_the_nearest_mask_and_prefers_more_detail_on_a_tie() {
        let icon = Icon::draw(|n, bytes| {
            assert_eq!(bytes.len(), usize::from(n).pow(2));
            bytes.fill(u8::try_from(n).expect("at most 32 pixels"));
        });
        for (pixels, side) in [(1, 16), (18, 20), (24, 24), (27, 28), (32, 32), (48, 32)] {
            let (size, mask) = icon.nearest(pixels);
            assert_eq!(size, side);
            assert_eq!(u16::from(mask[0]), side);
        }
    }

    #[test]
    fn literal_labels_and_choices_keep_their_positions() {
        let action = Item::Action {
            label: "A & B".into(),
            checked: true,
        };
        let menu = [action.clone(), Item::Separator, action];
        assert_eq!(validate(&menu), Ok(()));
        assert_eq!(selection(&menu, 0), None);
        assert_eq!(selection(&menu, 1), Some(Event::Selected(0)));
        assert_eq!(selection(&menu, 2), None);
        assert_eq!(selection(&menu, 3), Some(Event::Selected(2)));
        assert_eq!(selection(&menu, 4), None);
        assert_eq!(validate(&menu[..2]), Err(Error::InvalidMenu));
        assert_eq!(validate(&menu[1..]), Err(Error::InvalidMenu));
        assert_eq!(validate(&[]), Ok(()));
    }

    #[test]
    fn text_leaves_room_for_the_terminator() {
        assert!(text(&"a".repeat(127)).is_ok());
        assert_eq!(text(&"🎵".repeat(64)), Err(Error::InvalidText));
        assert_eq!(text("a\0b"), Err(Error::InvalidText));
        assert_eq!(
            validate(&[Item::Action {
                label: " ".into(),
                checked: false
            }]),
            Err(Error::InvalidMenu)
        );
    }
}

#![expect(
    unsafe_code,
    reason = "AppKit target/action and bitmap storage have no safe binding"
)]

use std::ptr;
use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSBitmapImageRep, NSDeviceRGBColorSpace, NSEventMask, NSEventModifierFlags,
    NSEventType, NSImage, NSMenu, NSMenuItem, NSSquareStatusItemLength, NSStatusBar,
    NSStatusBarButton, NSStatusItem,
};
use objc2_foundation::{NSObject, NSPoint, NSSize, NSString};

use super::{Error, Event, Icon, Item, Rect, menu::Menus};

struct Actions {
    tx: Sender<Event>,
    menus: Menus<Retained<NSMenu>>,
}

define_class!(
    // SAFETY: NSObject permits subclassing. All actions and ivars stay on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "JeopseonTrayActions"]
    #[ivars = Actions]
    struct Target;

    impl Target {
        // SAFETY: Installed only as the action of the status bar button below.
        #[unsafe(method(press:))]
        fn press(&self, button: &NSStatusBarButton) {
            let secondary = NSApplication::sharedApplication(self.mtm()).currentEvent().is_some_and(|e|
                e.r#type() == NSEventType::RightMouseUp || e.modifierFlags().contains(NSEventModifierFlags::Control)
            );
            if secondary {
                // Menu tracking runs a nested loop which can drop the handle.
                let target = self.retain();
                target.ivars().menus.track(|menu| {
                    let y = if button.isFlipped() { button.bounds().size.height } else { 0.0 };
                    menu.popUpMenuPositioningItem_atLocation_inView(
                        None, NSPoint::new(0.0, y), Some(button),
                    );
                });
            } else if let Some(window) = button.window() {
                let frame = window.convertRectToScreen(button.convertRect_toView(button.bounds(), None));
                let _ = self.ivars().tx.send(Event::Click(Rect {
                    x: frame.origin.x, y: frame.origin.y, width: frame.size.width, height: frame.size.height,
                }));
            }
        }

        // SAFETY: Installed only on the menu items built below.
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            if let Ok(command) = usize::try_from(item.tag())
                && let Some(event) = self.ivars().menus.selected(command) {
                let _ = self.ivars().tx.send(event);
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, tx: Sender<Event>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Actions {
            tx,
            menus: Menus::new(),
        });
        // SAFETY: NSObject's designated initializer takes no arguments. The ivars are in place.
        unsafe { msg_send![super(this), init] }
    }

    fn replace_menu(&self, items: Vec<Item>) {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        for (index, item) in items.iter().enumerate() {
            let row = match item {
                Item::Separator => NSMenuItem::separatorItem(mtm),
                Item::Action { label, checked } => {
                    let row = NSMenuItem::new(mtm);
                    row.setTitle(&NSString::from_str(label));
                    row.setState(isize::from(*checked));
                    row.setTag(isize::try_from(index + 1).expect("at most 32 rows"));
                    // SAFETY: Target owns the menu, implements choose: and stays alive through tracking.
                    unsafe {
                        row.setTarget(Some(self));
                        row.setAction(Some(sel!(choose:)));
                    }
                    row
                }
            };
            menu.addItem(&row);
        }
        self.ivars().menus.replace(items, menu);
    }
}

pub(super) struct Handle {
    item: Retained<NSStatusItem>,
    target: Retained<Target>,
}

impl Handle {
    pub(super) fn start(
        icon: &Icon,
        tip: &str,
        menu: Vec<Item>,
        tx: Sender<Event>,
    ) -> Result<Self, Error> {
        let mtm = MainThreadMarker::new().ok_or(Error::MainThread)?;
        let target = Target::new(mtm, tx);
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
        let mut handle = Self { item, target };
        handle.update(icon, tip, menu)?;
        let button = handle.button()?;
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        // SAFETY: The handle keeps the target with its press: method alive until the button is disconnected.
        unsafe {
            button.setTarget(Some(&handle.target));
            button.setAction(Some(sel!(press:)));
        }
        Ok(handle)
    }

    fn button(&self) -> Result<Retained<NSStatusBarButton>, Error> {
        self.item
            .button(self.target.mtm())
            .ok_or(Error::System("status button"))
    }

    pub(super) fn update(&mut self, icon: &Icon, tip: &str, menu: Vec<Item>) -> Result<(), Error> {
        let button = self.button()?;
        let image = image(icon)?;
        self.target.replace_menu(menu);
        button.setImage(Some(&image));
        button.setToolTip(
            (!tip.is_empty())
                .then(|| NSString::from_str(tip))
                .as_deref(),
        );
        Ok(())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.target
            .ivars()
            .menus
            .cancel(|menu| menu.cancelTracking());
        if let Ok(button) = self.button() {
            // SAFETY: Disconnect both ends before the target can be released.
            unsafe {
                button.setAction(None);
                button.setTarget(None);
            }
        }
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

fn image(icon: &Icon) -> Result<Retained<NSImage>, Error> {
    let points = NSSize::new(16.0, 16.0);
    let image = NSImage::initWithSize(NSImage::alloc(), points);
    for pixels in [16, 32] {
        let (side, mask) = icon.nearest(pixels);
        let side = isize::try_from(side).expect("at most 32 pixels");
        // SAFETY: Null planes ask AppKit to allocate its own contiguous RGBA buffer with the given stride.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), ptr::null_mut(), side, side, 8, 4, true, false, NSDeviceRGBColorSpace, 4 * side, 32,
            )
        }.ok_or(Error::System("bitmap allocation"))?;
        let data = rep.bitmapData();
        if data.is_null() {
            return Err(Error::System("bitmap storage"));
        }
        let rgba = super::pixels(mask, false);
        // SAFETY: The unshared rep has four bytes per mask pixel and no padding. The source is a separate Vec.
        unsafe {
            ptr::copy_nonoverlapping(rgba.as_ptr(), data.cast(), rgba.len());
        }
        rep.setSize(points);
        image.addRepresentation(&rep);
    }
    image.setTemplate(true);
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "creates a native AppKit template image on macOS"]
    fn one_template_has_both_scales() {
        let icon = Icon::draw(|_, alpha| alpha.fill(255));
        let image = image(&icon).expect("AppKit should allocate a small bitmap");
        assert!(image.isTemplate());
        assert_eq!(image.size(), NSSize::new(16.0, 16.0));
        let reps = image.representations();
        assert_eq!(reps.count(), 2);
        assert_eq!(reps.objectAtIndex(0).pixelsWide(), 16);
        assert_eq!(reps.objectAtIndex(1).pixelsWide(), 32);
    }
}

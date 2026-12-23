//! A native popup runs its own loop. Keep the menu it opened alive across reentrant updates.

use std::cell::RefCell;
use std::rc::Rc;

use super::{Event, Item, selection};

struct Menu<T> {
    native: T,
    rows: Vec<Item>,
}

pub(super) struct Menus<T> {
    next: RefCell<Option<Rc<Menu<T>>>>,
    open: RefCell<Option<Rc<Menu<T>>>>,
}

impl<T> Menus<T> {
    pub(super) fn new() -> Self {
        Self {
            next: RefCell::new(None),
            open: RefCell::new(None),
        }
    }

    pub(super) fn replace(&self, rows: Vec<Item>, native: T) {
        self.next
            .replace((!rows.is_empty()).then(|| Rc::new(Menu { native, rows })));
    }

    pub(super) fn track(&self, show: impl FnOnce(&T)) {
        if self.open.borrow().is_some() {
            return;
        }
        let Some(menu) = self.next.borrow().clone() else {
            return;
        };
        self.open.replace(Some(Rc::clone(&menu)));
        // No borrow crosses the native menu loop, which can call replace, selected or drop the handle.
        show(&menu.native);
        self.open.take();
    }

    pub(super) fn selected(&self, command: usize) -> Option<Event> {
        selection(&self.open.borrow().as_ref()?.rows, command)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn cancel(&self, cancel: impl FnOnce(&T)) {
        let open = self.open.borrow().clone();
        if let Some(menu) = open {
            cancel(&menu.native);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_during_tracking_keep_the_visible_indices_and_only_the_last_update_survives() {
        let menus = Menus::new();
        let row = |label: &str| Item::Action {
            label: label.into(),
            checked: false,
        };
        menus.replace(vec![row("One"), Item::Separator, row("Two")], "first");
        menus.track(|shown| {
            menus.replace(vec![], "empty");
            menus.replace(vec![row("Three")], "latest");
            assert_eq!(*shown, "first");
            assert_eq!(menus.selected(3), Some(Event::Selected(2)));
            assert_eq!(menus.selected(2), None);
            menus.track(|_| panic!("no nested popup"));
        });
        assert_eq!(menus.selected(1), None);
        menus.track(|shown| {
            assert_eq!(*shown, "latest");
            assert_eq!(menus.selected(3), None);
            assert_eq!(menus.selected(1), Some(Event::Selected(0)));
            menus.replace(vec![], "disabled");
            assert_eq!(menus.selected(1), Some(Event::Selected(0)));
        });
        menus.track(|_| panic!("empty menus stay closed"));
    }
}

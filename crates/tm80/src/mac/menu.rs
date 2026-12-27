//! The menu shown by right-clicking the display and from the menu bar icon.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem};
use objc2_foundation::{NSString, ns_string};
use tm80_core::render::{CaseStyle, ScreenColor};

use crate::settings::Size;

/// What the menu needs to know.
pub struct State {
    pub paused: bool,
    pub needs_permission: bool,
    pub color: ScreenColor,
    pub case: CaseStyle,
    pub size: Size,
    pub compact: bool,
    /// Name of the app in front, and whether it is ignored.
    pub front_app: Option<(String, bool)>,
}

pub fn fill(menu: &NSMenu, state: &State, target: &AnyObject, mtm: MainThreadMarker) {
    menu.removeAllItems();
    let builder = Builder { target, mtm };
    if state.needs_permission {
        menu.addItem(&builder.item("Allow TM-80 to see typing…", sel!(allowAccess:), false, 0));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    let pause = if state.paused { "Resume" } else { "Pause" };
    menu.addItem(&builder.item(pause, sel!(togglePause:), false, 0));
    menu.addItem(&builder.item("Reset scores", sel!(resetScores:), false, 0));
    if let Some((name, ignored)) = &state.front_app {
        menu.addItem(&builder.item(&format!("Ignore {name}"), sel!(toggleIgnore:), *ignored, 0));
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&builder.item("Compact", sel!(toggleCompact:), state.compact, 0));
    if !state.compact {
        let sizes = [("Small", Size::Small), ("Medium", Size::Medium), ("Large", Size::Large)];
        menu.addItem(&builder.choices("Size", sel!(pickSize:), &sizes.map(|(n, s)| (n, s == state.size))));
    }
    let colors = [("Amber", ScreenColor::Amber), ("Green", ScreenColor::Green), ("Ice", ScreenColor::Ice)];
    menu.addItem(&builder.choices("Screen color", sel!(pickColor:), &colors.map(|(n, c)| (n, c == state.color))));
    let cases = [("Cream", CaseStyle::Cream), ("Dark", CaseStyle::Dark), ("Screen only", CaseStyle::ScreenOnly)];
    menu.addItem(&builder.choices("Case", sel!(pickCase:), &cases.map(|(n, c)| (n, c == state.case))));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&builder.item("Quit TM-80", sel!(quit:), false, 0));
}

struct Builder<'a> {
    target: &'a AnyObject,
    mtm: MainThreadMarker,
}

impl Builder<'_> {
    fn item(&self, title: &str, action: Sel, checked: bool, tag: isize) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(self.mtm);
        item.setTitle(&NSString::from_str(title));
        item.setTag(tag);
        item.setState(if checked { NSControlStateValueOn } else { NSControlStateValueOff });
        unsafe {
            item.setTarget(Some(self.target));
            item.setAction(Some(action));
        }
        item
    }

    /// A submenu whose items are tagged with their position in the list.
    fn choices(&self, title: &str, action: Sel, options: &[(&str, bool)]) -> Retained<NSMenuItem> {
        let submenu = NSMenu::initWithTitle(self.mtm.alloc(), ns_string!(""));
        for (tag, (name, checked)) in options.iter().enumerate() {
            submenu.addItem(&self.item(name, action, *checked, tag as isize));
        }
        let item = NSMenuItem::new(self.mtm);
        item.setTitle(&NSString::from_str(title));
        item.setSubmenu(Some(&submenu));
        item
    }
}

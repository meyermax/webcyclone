//! What the test asks AppKit: the events of the keyboard as the system makes them, the items of the menu that
//! were chosen, the state of the windows. The product has no `unsafe`; this test talks to AppKit itself.

use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_void},
    ptr::{NonNull, null_mut},
    rc::Rc,
};

use objc2::{
    Encode, Encoding, class, msg_send,
    runtime::{AnyObject, Bool},
};

use crate::keys::Stroke;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

// SAFETY: the layout of `CGPoint` (`NSPoint`) on 64-bit macOS.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]);
}

#[repr(transparent)]
#[derive(Clone, Copy)]
struct CgEvent(*mut c_void);

// SAFETY: a pointer to the opaque `__CGEvent`.
unsafe impl Encode for CgEvent {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

const FLAGS_CHANGED: u32 = 12;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> CgEvent;
    fn CGEventSetFlags(event: CgEvent, flags: u64);
    fn CGEventSetType(event: CgEvent, kind: u32);
    fn CFRelease(object: *mut c_void);
}

fn application() -> *mut AnyObject {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

fn ns_string(text: &str) -> *mut AnyObject {
    let text = CString::new(text).expect("no NUL in the text");
    unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
}

fn rust_string(string: *mut AnyObject) -> String {
    if string.is_null() {
        return String::new();
    }
    let utf8: *const c_char = unsafe { msg_send![string, UTF8String] };
    if utf8.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(utf8) }
        .to_string_lossy()
        .into_owned()
}

/// An event of the keyboard as the system makes it from the code of the key and the modifiers: AppKit gives
/// it the characters of the current input source (`+[NSEvent eventWithCGEvent:]`). The characters are
/// returned with it.
fn event(code: u16, flags: usize, down: bool, modifiers_only: bool) -> (*mut AnyObject, String) {
    unsafe {
        let made = CGEventCreateKeyboardEvent(null_mut(), code, down);
        assert!(!made.0.is_null(), "the system made the event");
        CGEventSetFlags(made, flags as u64);
        if modifiers_only {
            CGEventSetType(made, FLAGS_CHANGED);
        }
        let event: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: made];
        CFRelease(made.0);
        assert!(!event.is_null(), "AppKit made the event");
        let characters = match modifiers_only {
            true => String::new(),
            false => rust_string(msg_send![event, characters]),
        };
        (event, characters)
    }
}

fn post(event: *mut AnyObject) {
    unsafe {
        let _: () = msg_send![application(), postEvent: event, atStart: Bool::NO];
    }
}

/// The modifiers go down, the key goes down and up, the modifiers go up: the events a keyboard gives, in the
/// queue of the application. They go the way of the events of the system: the key equivalents of the key
/// window and of the main menu, then the first responder. Returns the characters of the key.
pub fn press(stroke: &Stroke) -> String {
    if stroke.modifier_flags != 0 {
        let (down, _) = event(stroke.modifier_code, stroke.modifier_flags, true, true);
        post(down);
    }
    let flags = stroke.modifier_flags | stroke.key_flags;
    let (down, characters) = event(stroke.code, flags, true, false);
    post(down);
    post(event(stroke.code, flags, false, false).0);
    if stroke.modifier_flags != 0 {
        post(event(stroke.modifier_code, 0, false, true).0);
    }
    characters
}

/// The titles of the items of the menu that send their action from now on, by the notification of AppKit
/// that comes before an item sends its action: by a click and by its key equivalent alike.
pub fn chosen_items() -> Rc<RefCell<Vec<String>>> {
    let chosen: Rc<RefCell<Vec<String>>> = Rc::default();
    let log = chosen.clone();
    let block = block2::RcBlock::new(move |notification: NonNull<AnyObject>| {
        let title = unsafe {
            let info: *mut AnyObject = msg_send![notification.as_ptr(), userInfo];
            let item: *mut AnyObject = match info.is_null() {
                true => null_mut(),
                false => msg_send![info, objectForKey: ns_string("MenuItem")],
            };
            match item.is_null() {
                true => "?".to_owned(),
                false => rust_string(msg_send![item, title]),
            }
        };
        log.borrow_mut().push(title);
    });
    unsafe {
        let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let name = ns_string("NSMenuWillSendActionNotification");
        let _: *mut AnyObject = msg_send![
            center,
            addObserverForName: name,
            object: null_mut::<AnyObject>(),
            queue: null_mut::<AnyObject>(),
            usingBlock: &*block
        ];
    }
    // The center keeps the block as long as the process runs.
    std::mem::forget(block);
    chosen
}

/// The items of the main menu with their key equivalents, as AppKit has them now: `File/Close Project ⌘…`.
pub fn menu_items() -> Vec<String> {
    let mut found = Vec::new();
    unsafe {
        let main: *mut AnyObject = msg_send![application(), mainMenu];
        if main.is_null() {
            return found;
        }
        let _: () = msg_send![main, update];
        let tops: *mut AnyObject = msg_send![main, itemArray];
        let count: usize = msg_send![tops, count];
        for index in 0..count {
            let top: *mut AnyObject = msg_send![tops, objectAtIndex: index];
            let menu: *mut AnyObject = msg_send![top, submenu];
            if menu.is_null() {
                continue;
            }
            let _: () = msg_send![menu, update];
            let name = rust_string(msg_send![menu, title]);
            let items: *mut AnyObject = msg_send![menu, itemArray];
            let items_count: usize = msg_send![items, count];
            for item_index in 0..items_count {
                let item: *mut AnyObject = msg_send![items, objectAtIndex: item_index];
                let separator: Bool = msg_send![item, isSeparatorItem];
                if separator.as_bool() {
                    continue;
                }
                let title = rust_string(msg_send![item, title]);
                let key = rust_string(msg_send![item, keyEquivalent]);
                let mask: usize = msg_send![item, keyEquivalentModifierMask];
                let enabled: Bool = msg_send![item, isEnabled];
                let mut keys = String::new();
                for (bit, sign) in [(23, "fn-"), (18, "⌃"), (19, "⌥"), (17, "⇧"), (20, "⌘")]
                {
                    if !key.is_empty() && mask & (1 << bit) != 0 {
                        keys.push_str(sign);
                    }
                }
                let key = match key.as_str() {
                    "\t" => "⇥".to_owned(),
                    "\u{19}" => "⇤".to_owned(),
                    other => other.to_owned(),
                };
                keys.push_str(&key);
                let off = if enabled.as_bool() { "" } else { " (off)" };
                found.push(format!("{name}/{title} {keys}{off}"));
            }
        }
    }
    found
}

/// What the system shows of the application: hidden, the windows that are minimized, an open panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub hidden: bool,
    pub minimized: usize,
    pub panel: bool,
}

pub fn shown() -> Shown {
    unsafe {
        let app = application();
        let hidden: Bool = msg_send![app, isHidden];
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        let (mut minimized, mut panel) = (0, false);
        for index in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: index];
            let is_minimized: Bool = msg_send![window, isMiniaturized];
            let visible: Bool = msg_send![window, isVisible];
            let is_panel: Bool = msg_send![window, isKindOfClass: class!(NSSavePanel)];
            minimized += usize::from(is_minimized.as_bool());
            panel |= is_panel.as_bool() && visible.as_bool();
        }
        Shown {
            hidden: hidden.as_bool(),
            minimized,
            panel,
        }
    }
}

/// What the test changed is put back: the application shown, the windows not minimized, the panel to choose
/// a folder closed.
pub fn put_back() {
    unsafe {
        let app = application();
        let _: () = msg_send![app, unhide: null_mut::<AnyObject>()];
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        for index in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: index];
            let is_minimized: Bool = msg_send![window, isMiniaturized];
            if is_minimized.as_bool() {
                let _: () = msg_send![window, deminiaturize: null_mut::<AnyObject>()];
            }
            let is_panel: Bool = msg_send![window, isKindOfClass: class!(NSSavePanel)];
            let visible: Bool = msg_send![window, isVisible];
            if is_panel.as_bool() && visible.as_bool() {
                let _: () = msg_send![window, cancel: null_mut::<AnyObject>()];
            }
        }
    }
}

/// The application becomes the active one, so that its window is the key window.
pub fn activate() {
    unsafe {
        let _: () = msg_send![application(), activateIgnoringOtherApps: Bool::YES];
    }
}

/// Opens the menu of the windows and closes it after a moment, as the user does when looking at it: only then
/// does AppKit put its items there — the ones of the tabs (Show Next Tab ⌃⇥, Show Previous Tab ⌃⇧⇥, Show
/// All Tabs ⇧⌘\), of full screen and of the tiles — with their key equivalents.
pub fn open_window_menu() {
    unsafe {
        let menu: *mut AnyObject = msg_send![application(), windowsMenu];
        assert!(!menu.is_null(), "the application has a menu of the windows");
        let block = block2::RcBlock::new(move |_timer: NonNull<AnyObject>| {
            let _: () = msg_send![menu, cancelTrackingWithoutAnimation];
        });
        let timer: *mut AnyObject = msg_send![
            class!(NSTimer),
            timerWithTimeInterval: 0.5f64,
            repeats: Bool::NO,
            block: &*block
        ];
        // The menu runs the loop in its own mode: the timer is in all the common ones.
        let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), mainRunLoop];
        let modes = ns_string("kCFRunLoopCommonModes");
        let _: () = msg_send![run_loop, addTimer: timer, forMode: modes];
        let place = Point { x: 300., y: 300. };
        let _: Bool = msg_send![
            menu,
            popUpMenuPositioningItem: null_mut::<AnyObject>(),
            atLocation: place,
            inView: null_mut::<AnyObject>()
        ];
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}

// SAFETY: the layout of `CGSize` on 64-bit macOS.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    origin: Point,
    size: Size,
}

// SAFETY: the layout of `CGRect` on 64-bit macOS.
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
}

/// The window of the application with this title.
fn window_titled(title: &str) -> Option<*mut AnyObject> {
    unsafe {
        let windows: *mut AnyObject = msg_send![application(), windows];
        let count: usize = msg_send![windows, count];
        (0..count)
            .map(|index| -> *mut AnyObject { msg_send![windows, objectAtIndex: index] })
            .find(|window| rust_string(msg_send![*window, title]) == title)
    }
}

/// The frame of the window with this title, as AppKit has it: `(x, y, width, height)`, from the bottom left of
/// the main display.
pub fn frame(title: &str) -> Option<(f64, f64, f64, f64)> {
    let window = window_titled(title)?;
    let frame: Rect = unsafe { msg_send![window, frame] };
    Some((
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    ))
}

/// Moves the window with this title and gives it another size, as the user does by dragging it.
pub fn set_frame(title: &str, (x, y, width, height): (f64, f64, f64, f64)) {
    let window = window_titled(title).expect("the window is open");
    let frame = Rect {
        origin: Point { x, y },
        size: Size { width, height },
    };
    unsafe {
        let _: () = msg_send![window, setFrame: frame, display: Bool::YES];
    }
}

/// The titles of the tabs of the window with this title, in the order of its tab bar.
pub fn tab_titles(title: &str) -> Vec<String> {
    let Some(window) = window_titled(title) else {
        return Vec::new();
    };
    unsafe {
        let tabs: *mut AnyObject = msg_send![window, tabbedWindows];
        if tabs.is_null() {
            return vec![title.to_owned()];
        }
        let count: usize = msg_send![tabs, count];
        (0..count)
            .map(|index| {
                let tab: *mut AnyObject = msg_send![tabs, objectAtIndex: index];
                rust_string(msg_send![tab, title])
            })
            .collect()
    }
}

/// The tab with this title goes to this place of its tab bar, as when the user drags it there
/// (`-[NSWindowTabGroup insertWindow:atIndex:]`).
pub fn move_tab(title: &str, index: usize) {
    let window = window_titled(title).expect("the window is open");
    unsafe {
        let group: *mut AnyObject = msg_send![window, tabGroup];
        assert!(!group.is_null(), "the window is a tab");
        let _: () = msg_send![group, insertWindow: window, atIndex: index as isize];
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *mut AnyObject;
}

/// How many windows of this process the window server has on the screen, as the user sees them: a tab that is
/// not selected is not there. AppKit says a tab is visible either way.
pub fn on_screen_windows() -> usize {
    const ON_SCREEN_ONLY: u32 = 1 << 0;
    const EXCLUDE_DESKTOP: u32 = 1 << 4;
    let pid = i64::from(std::process::id());
    unsafe {
        let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY | EXCLUDE_DESKTOP, 0);
        if list.is_null() {
            return 0;
        }
        let count: usize = msg_send![list, count];
        let number = |info: *mut AnyObject, key: &str| -> i64 {
            let value: *mut AnyObject = msg_send![info, objectForKey: ns_string(key)];
            if value.is_null() {
                -1
            } else {
                msg_send![value, longLongValue]
            }
        };
        let found = (0..count)
            .filter(|index| {
                let info: *mut AnyObject = msg_send![list, objectAtIndex: *index];
                number(info, "kCGWindowOwnerPID") == pid && number(info, "kCGWindowLayer") == 0
            })
            .count();
        let _: () = msg_send![list, release];
        found
    }
}

/// What the close button of the window or of its tab does: `-[NSWindow performClose:]`.
pub fn perform_close(title: &str) {
    let window = window_titled(title).expect("the window is open");
    unsafe {
        let _: () = msg_send![window, performClose: null_mut::<AnyObject>()];
    }
}

const LEFT_MOUSE_DOWN: usize = 1;
const LEFT_MOUSE_UP: usize = 2;
const LEFT_MOUSE_DRAGGED: usize = 6;

/// An event of the left button of the mouse in the window, at a place in its coordinates (from the bottom left).
fn mouse(kind: usize, window: *mut AnyObject, at: Point, clicks: isize) -> *mut AnyObject {
    unsafe {
        let number: isize = msg_send![window, windowNumber];
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let now: f64 = msg_send![info, systemUptime];
        let event: *mut AnyObject = msg_send![
            class!(NSEvent),
            mouseEventWithType: kind,
            location: at,
            modifierFlags: 0usize,
            timestamp: now,
            windowNumber: number,
            context: null_mut::<AnyObject>(),
            eventNumber: 0isize,
            clickCount: clicks,
            pressure: 1.0f32
        ];
        assert!(!event.is_null(), "AppKit made the event");
        event
    }
}

/// The place `(x, y)` of the window with this title, `y` from its top, in the coordinates of the window.
fn in_window(title: &str, (x, y): (f64, f64)) -> (*mut AnyObject, Point) {
    let window = window_titled(title).expect("the window is open");
    let frame: Rect = unsafe { msg_send![window, frame] };
    (
        window,
        Point {
            x,
            y: frame.size.height - y,
        },
    )
}

/// Clicks with the left button `clicks` times at a place of the window with this title, `y` from its top: the
/// events a mouse gives, in the queue of the application. They go the way of the events of the system: the
/// title bar and the tab bar of AppKit, then the view of GPUI.
pub fn click(title: &str, at: (f64, f64), clicks: isize) {
    let (window, at) = in_window(title, at);
    for count in 1..=clicks {
        post(mouse(LEFT_MOUSE_DOWN, window, at, count));
        post(mouse(LEFT_MOUSE_UP, window, at, count));
    }
}

/// Presses the left button at a place of the window, drags it by `by` and lets it go.
pub fn drag(title: &str, from: (f64, f64), by: (f64, f64)) {
    let (window, start) = in_window(title, from);
    post(mouse(LEFT_MOUSE_DOWN, window, start, 1));
    for step in 1..=5 {
        let part = f64::from(step) / 5.;
        let at = Point {
            x: start.x + by.0 * part,
            y: start.y - by.1 * part,
        };
        post(mouse(LEFT_MOUSE_DRAGGED, window, at, 1));
    }
    let end = Point {
        x: start.x + by.0,
        y: start.y - by.1,
    };
    post(mouse(LEFT_MOUSE_UP, window, end, 1));
}

/// The title of the key window of the application.
pub fn key_window_title() -> String {
    unsafe {
        let window: *mut AnyObject = msg_send![application(), keyWindow];
        if window.is_null() {
            return String::new();
        }
        rust_string(msg_send![window, title])
    }
}

/// The title of the tab shown in the tab bar of the window with this title: the selected window of its group.
pub fn selected_tab(title: &str) -> String {
    let Some(window) = window_titled(title) else {
        return String::new();
    };
    unsafe {
        let group: *mut AnyObject = msg_send![window, tabGroup];
        if group.is_null() {
            return String::new();
        }
        let selected: *mut AnyObject = msg_send![group, selectedWindow];
        if selected.is_null() {
            return String::new();
        }
        rust_string(msg_send![selected, title])
    }
}

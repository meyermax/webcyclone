//! UI-1, UI-8, ED-1 (docs/decisions/0043): the keys of the default keymap of macOS reach WebCyclone through
//! AppKit, with the projects as tabs of the system and the menu of the application. The menu and the tabs of
//! the system have key equivalents of their own (Show Next Tab is ⌃⇥, Show Previous Tab ⌃⇧⇥), and AppKit asks
//! the window and the main menu about a key equivalent before the first responder gets the key.
//!
//! Each keystroke is an event of AppKit (`+[NSEvent keyEventWithType:…]`) put into the queue of the
//! application (`-[NSApplication postEvent:atStart:]`): from there it goes the way of the events of the
//! keyboard, the key equivalents of the window and of the menu, then the first responder. For every shortcut of
//! the default keymap with Command or Control, the command runs once (`webcyclone_ui::commands::on_run`), no
//! item of the menu sends its action (`NSMenuWillSendActionNotification`), and the system does nothing with the
//! windows or the tabs. Typing, also with Option, goes to the editor and to the field of a palette. What the
//! window server takes before the application (Mission Control, the switcher of applications) is not here.
//!
//! The platform of macOS runs only in the main thread, so this is a test binary of its own (`harness = false`)
//! that answers nextest as libtest does. It opens real windows and makes the application the active one for
//! about two minutes, so it is ignored by default; `sh scripts/ci.sh --benchmark` runs it:
//!
//!   cargo nextest run -p webcyclone-app --test system_keys --run-ignored only

const TEST: &str = "ui1_ui8_the_keys_of_the_keymap_reach_webcyclone_through_appkit";

fn main() {
    // A run of the application for the test of the restart.
    #[cfg(target_os = "macos")]
    if let Ok(phase) = std::env::var(restart::PHASE) {
        match phase == title_bar::PHASE {
            true => title_bar::phase(),
            false => restart::phase(phase),
        }
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let is_here = cfg!(target_os = "macos");
    #[cfg(target_os = "macos")]
    let tests = [TEST, restart::TEST, restart::FRAME_TEST, title_bar::TEST];
    #[cfg(not(target_os = "macos"))]
    let tests: [&str; 0] = [];
    if has("--list") {
        // Ignored: listed only when nextest asks for the ignored tests.
        if is_here && has("--ignored") {
            for test in tests {
                println!("{test}: test");
            }
        }
        return;
    }
    let named: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    for test in tests {
        let asked = named.is_empty() || named.iter().any(|name| *name == test);
        if !asked {
            continue;
        }
        // One test a run: the application runs until the process ends.
        #[cfg(target_os = "macos")]
        match test {
            TEST => ui1_ui8_the_keys_of_the_keymap_reach_webcyclone_through_appkit(),
            restart::TEST => ui8_rel3_the_tabs_keep_their_order_after_a_restart(),
            restart::FRAME_TEST => {
                ui8_rel3_the_window_of_the_tabs_keeps_its_frame_after_a_restart()
            }
            _ => ui9_the_title_bar_through_appkit(),
        }
    }
}

#[cfg(target_os = "macos")]
fn ui1_ui8_the_keys_of_the_keymap_reach_webcyclone_through_appkit() {
    scenario::run();
}

#[cfg(target_os = "macos")]
fn ui8_rel3_the_tabs_keep_their_order_after_a_restart() {
    restart::run(false);
}

/// The set remembers one place for the tabs of a window, the one of the tab in front, and the frame without
/// the bar of tabs (the second review of stage 2a, findings 2 and 3; docs/decisions/0044).
#[cfg(target_os = "macos")]
fn ui8_rel3_the_window_of_the_tabs_keeps_its_frame_after_a_restart() {
    restart::run(true);
}

/// The title bar the window draws itself (UI-9, docs/decisions/0048): the button of the project, the double
/// click, the tab bar of the system over it, through the events of the mouse of AppKit.
#[cfg(target_os = "macos")]
fn ui9_the_title_bar_through_appkit() {
    title_bar::run();
}

// The events of AppKit: the product has no `unsafe`, this test talks to AppKit itself.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod appkit;
#[cfg(target_os = "macos")]
mod keys;
#[cfg(target_os = "macos")]
mod restart;
#[cfg(target_os = "macos")]
mod scenario;
#[cfg(target_os = "macos")]
mod title_bar;

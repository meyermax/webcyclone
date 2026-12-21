//! The tests of the station of this module run here: on `rune::Runtime` without a window, with the core on a temporary
//! project (`crate::testing`). The sample below is R0's: it shows how such a test starts.

use crate::testing::{SAMPLE_TITLE, SAMPLE_WINDOW, register_sample, sample_views, settle};
use crate::{
    testing::{TestProject, headless, wait_until},
    window::State,
};

/// RU-4: a tool window a plugin opens at the start is in its place with its title, and the native views of the plugin
/// reach the tool windows of the window.
#[test]
fn ru4_a_tool_window_of_a_plugin_is_in_its_place_with_its_title() {
    let project = TestProject::new().with_plugins(register_sample, sample_views);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    assert_eq!(rt.state.shell.shown, [SAMPLE_WINDOW]);
    assert!(rt.find("place-left").is_some(), "the place at the left");
    let title = crate::testing::element_text(&rt, &format!("tool-window-title-{SAMPLE_WINDOW}"));
    let title = title.expect("the title of the window");
    assert!(
        title.contains(SAMPLE_TITLE),
        "a screen reader reads the title: {title}"
    );
    assert_eq!(rt.state.tool_windows.native_views.len(), 1);
}

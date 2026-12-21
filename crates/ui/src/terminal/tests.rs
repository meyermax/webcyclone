//! The tests of the station of this module run here: on `rune::Runtime` without a window, with the core on a temporary
//! project (`crate::testing`). The sample below is R0's: it shows how such a test starts.

use crate::testing::{SAMPLE_WINDOW, register_sample, sample_views, settle};
use crate::{
    testing::{TestProject, headless, wait_until},
    window::State,
};

/// RU-7: the factories of the views a built-in plugin draws itself reach the window, and a factory makes the view of
/// its window: the terminal of R5 comes this way (through the host of R2).
#[test]
fn ru7_the_views_of_a_plugin_reach_the_window() {
    let project = TestProject::new().with_plugins(register_sample, sample_views);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    let views = &rt.state.tool_windows.native_views;
    let factory = views
        .iter()
        .find_map(|views| views.factory(SAMPLE_WINDOW))
        .expect("the factory of the window");
    assert_eq!(factory("").title(), crate::testing::SAMPLE_TITLE);
}

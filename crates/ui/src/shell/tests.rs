//! The tests of the station of this module run here: on `rune::Runtime` without a window, with the core on a temporary
//! project (`crate::testing`). The sample below is R0's: it shows how such a test starts.

use crate::testing::{click, settle};
use crate::{
    testing::{TestProject, headless, wait_until},
    window::State,
};

/// RU-3: the underlay is one system material, with the tint of the theme as a layer of its own above it; without the
/// material (the scene `flat`) the underlay is the flat color of the theme and no native view is asked for.
#[test]
fn ru3_the_underlay_is_one_system_material_with_the_tint_above_it() {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    assert_eq!(
        rt.system_materials().len(),
        1,
        "one material under every island"
    );
    assert!(
        rt.presented("underlay-tint").is_some(),
        "the tint lies over the material"
    );
    rt.update(|s, _| s.material = false);
    settle(&mut rt, 2);
    assert_eq!(rt.system_materials().len(), 0);
    assert!(rt.presented("underlay-tint").is_none());
}

/// RU-3: the appearance of the window follows the theme, so that the material is not dark under a light theme.
#[test]
fn ru3_the_window_asks_the_appearance_of_its_theme() {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), true);
    settle(&mut rt, 1);
    assert_eq!(
        rt.state.scheme_dark,
        Some(false),
        "the standard look is light, whatever the system is"
    );
    rt.update(|s, _| s.look = crate::theme::Look::standard(true));
    settle(&mut rt, 1);
    assert_eq!(rt.state.scheme_dark, Some(true));
}

/// RU-2, UI-8: a window without a project has the button that opens one.
#[test]
fn ru2_a_window_without_a_project_offers_to_open_one() {
    let mut rt = headless(State::without_project(None), false);
    settle(&mut rt, 1);
    assert!(rt.find("open-project").is_some());
    assert!(rt.find("islands").is_none());
    // Without a way to open a project the button does nothing.
    click(&mut rt, "open-project");
    assert!(rt.state.project.is_none());
}

//! RU-3, RU-8 (stage R, station R1, docs/decisions/0156): the shell of the window with the built-in plugins of this
//! build — their tool windows on their stripes with their icons, the colors of the built-in themes the stripes and the
//! cards are drawn with. The rules of the shell itself are tested in `crates/ui/src/shell` on a plugin of the tests.

use crate::support;

#[cfg(feature = "builtin-lsp")]
mod code_style;
#[cfg(feature = "builtin-themes")]
mod themes;

use webcyclone_core::api::{
    themes::{ColorRole, Theme},
    tool_windows::{Dock, ToolWindow},
};
use webcyclone_ui::{
    State,
    shell::{
        places::{SIDES, Slot},
        stripes,
    },
    testing::{headless, settle, wait_until},
    theme::Look,
};

/// The contrast of two colors by WCAG 2: from 1 to 21.
fn contrast(a: rune::Color, b: rune::Color) -> f32 {
    let luminance = |color: rune::Color| 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    let (a, b) = (luminance(a), luminance(b));
    let (light, dark) = if a > b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// The contrast is the one of WCAG: black on white is 21, a color on itself 1, #767676 on white 4.54.
#[test]
fn ru3_ui5_the_contrast_is_the_one_of_wcag() {
    let (black, white) = (rune::Color::srgb(0x000000), rune::Color::srgb(0xffffff));
    assert!((contrast(black, white) - 21.).abs() < 0.01);
    assert!((contrast(white, white) - 1.).abs() < 0.01);
    assert!((contrast(rune::Color::srgb(0x767676), white) - 4.54).abs() < 0.01);
}

/// RU-3, UI-11, UI-14: on the stripes of both built-in themes the button with the focus stands out by the accent and
/// its icon on it; the shown button by the color of a selected row; the text of a card on its background.
#[test]
fn ru3_ui11_ui14_the_buttons_of_the_stripes_stand_out_in_both_themes() {
    let project = support::project();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    for id in [
        "themes.light",
        "themes.dark",
        "themes.high-contrast",
        "themes.gray",
        "themes.paper",
    ] {
        let theme = registry.find::<Theme>(id).expect("a built-in theme");
        let look = Look::of(&theme.value);
        let underlay = look.underlay();
        let accent = look.accent();
        let on_accent = look.color(ColorRole::AccentForeground);
        assert!(
            contrast(accent, underlay) >= 3.,
            "{id}: the accent on the stripe"
        );
        assert!(
            contrast(on_accent, accent) >= 3.,
            "{id}: the icon on the accent"
        );
        // The rule of `main`: against the bar of the tabs, a shade from the underlay (1.18 against it in the light
        // theme: the report of R1).
        let bar = look.color(ColorRole::TabBarBackground);
        assert!(
            contrast(look.selected_row(), bar) >= 1.2,
            "{id}: the shown button on the stripe"
        );
        // A switch that is on, on what a bar with switches may lie on: it was all but the ground itself in the dark theme.
        for ground in [
            ColorRole::Background,
            ColorRole::PanelBackground,
            ColorRole::PopupBackground,
        ] {
            assert!(
                contrast(look.button_on(), look.color(ground)) >= 1.3,
                "{id}: a switch that is on, on {ground:?}"
            );
        }
        assert!(
            contrast(look.text(), look.popup()) >= 4.5,
            "{id}: the text of a card"
        );
    }
}

/// RU-3, UI-2, UI-18: every tool window of the built-in plugins has its button on the stripe of its side, with the
/// picture of its icon; a place is shown at the start when its first window says so. SonarQube has none where nothing is on
/// a server (L30, docs/decisions/0209).
#[test]
fn ru3_ui2_ui18_every_built_in_window_has_its_button_with_its_icon() {
    let project = support::project();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 4);
    let project = rt.state.project.as_ref().unwrap();
    let windows = project.registry.all::<ToolWindow>();
    assert!(windows.len() >= 4, "{}", windows.len());
    for entry in &windows {
        let window = &entry.value;
        let button = stripes::button_key(&window.id);
        if window.id == "git.sonarqube" {
            assert!(rt.find(&button).is_none(), "nobody uses SonarQube here");
            continue;
        }
        let (x, _) = rt
            .find(&button)
            .unwrap_or_else(|| panic!("no button of {}", window.id));
        match window.location {
            Dock::Left | Dock::Bottom => assert!(x < 40., "{}: the left stripe", window.id),
            Dock::Right => assert!(x > webcyclone_ui::window::SIZE.0 - 40., "{}", window.id),
        }
        if window.icon.is_some() {
            let icon = format!("stripe-icon-{}", window.id);
            assert!(rt.find(&icon).is_some(), "{} has its icon", window.id);
        }
    }
    // A place opens at the start as its first window says (docs/decisions/0090).
    let first_open = |dock: Dock| {
        windows
            .iter()
            .find(|entry| entry.value.location == dock)
            .filter(|entry| entry.value.open_at_start)
            .map(|entry| entry.value.id.clone())
    };
    for dock in SIDES {
        let shown = rt
            .state
            .shell
            .places
            .shown(Slot::first(dock))
            .map(str::to_owned);
        assert_eq!(shown, first_open(dock), "{dock:?}");
    }
}

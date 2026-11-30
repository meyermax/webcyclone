//! The title bar of the window of a project (UI-9, docs/decisions/0048): a row of the application at the top
//! of the window, for what the application puts there — the button of the project.
//!
//! On macOS the row is in the title bar of the system. The title bar is transparent and the window shows
//! what it draws under it (`appears_transparent`); the row begins after the buttons of the window. The row
//! moves the window when it is dragged and does what the system is set to do on a double click (the title
//! bar of gpui-kit; `app_owns_titlebar_drag`: AppKit leaves the clicks of the title bar to the window, so
//! the button gets them at once). The tab bar of the system (patch 0008 of `third_party/gpui-pre-macos`)
//! lies over what the window draws, under the title bar: while it is shown, the window draws its background
//! there and the rest below it. In full screen the title bar is hidden and the tab bar is at the top, so the
//! row comes below the tab bar. GPUI does not tell when the tab bar comes or goes: the window asks the system
//! every frame and is drawn again when the tabs of the system change (`SystemWindowTabController`, which GPUI
//! changes when windows merge, a tab moves to a window of its own or the tab bar is turned on or off), when
//! it becomes active or not and when its size changes. Measured on macOS 26 (docs/decisions/0048): the title
//! bar is 32 px high, the tab bar 36 px.
//!
//! Windows and Linux keep the title bar of the system; the row is the first row of the window.

use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _,
    TestSupportExt as _, TitlebarOptions, Window, WindowOptions,
    component::{ActiveTheme as _, TitleBar},
    div, px,
};

/// Element id of the row of the application in the title bar.
pub const TITLE_BAR_ID: &str = "title-bar-row";
/// Element id of the space that the tab bar of the system covers, while it is shown.
pub const TAB_BAR_SPACE_ID: &str = "title-bar-tab-space";

/// The height of the title bar of macOS, and of the row elsewhere.
pub const TITLE_HEIGHT: Pixels = px(32.);
/// The height of the tab bar of macOS under the title bar, or at the top in full screen.
pub const TAB_BAR_HEIGHT: Pixels = px(36.);
/// Where the row begins on macOS: after the three buttons of the window.
const AFTER_THE_BUTTONS: Pixels = px(78.);
/// Where it begins without them: in full screen, and on Windows and Linux.
const EDGE: Pixels = px(10.);

/// Whether the windows of the projects draw the title bar themselves: on macOS.
pub fn draws_the_title_bar(cx: &App) -> bool {
    cx.platform_info().is_mac()
}

/// The height the window draws under the title bar of the system, which the system leaves out of its size
/// in a window of its own title bar: on macOS the title bar, elsewhere nothing. A place of a window kept
/// from one run to the next is the size without it (`session`), as before the title bar was drawn.
pub fn drawn_under_the_title_bar(cx: &App) -> Pixels {
    if draws_the_title_bar(cx) {
        TITLE_HEIGHT
    } else {
        px(0.)
    }
}

/// The options of a window that draws this title bar, with `title` as the title of the window and of its tab.
pub fn window_options(mut options: WindowOptions, title: &str, cx: &App) -> WindowOptions {
    let draws = draws_the_title_bar(cx);
    options.titlebar = Some(TitlebarOptions {
        title: Some(title.to_owned().into()),
        appears_transparent: draws,
        traffic_light_position: None,
    });
    options.app_owns_titlebar_drag = draws;
    options
}

/// The title bar with `content` in its row, and the space of the tab bar of the system while it is shown.
pub fn title_bar(content: Option<AnyElement>, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (background, border) = (theme.title_bar, theme.title_bar_border);
    if !draws_the_title_bar(cx) {
        let Some(content) = content else {
            return div().into_any_element();
        };
        return div()
            .id(TITLE_BAR_ID)
            .test_support()
            .flex_none()
            .flex()
            .items_center()
            .h(TITLE_HEIGHT)
            .pl(EDGE)
            .bg(background)
            .border_b_1()
            .border_color(border)
            .child(content)
            .into_any_element();
    }
    let full_screen = window.is_fullscreen();
    let tab_bar = window.tab_bar_visible();
    let space = |shown: bool| {
        shown.then(|| {
            div()
                .id(TAB_BAR_SPACE_ID)
                .test_support()
                .flex_none()
                .h(TAB_BAR_HEIGHT)
                .w_full()
                .bg(background)
        })
    };
    let row = TitleBar::new()
        .h(TITLE_HEIGHT)
        .pl(if full_screen { EDGE } else { AFTER_THE_BUTTONS })
        .bg(background)
        .border_color(border)
        .child(
            div()
                .id(TITLE_BAR_ID)
                .test_support()
                .h_full()
                .flex()
                .items_center()
                .children(content),
        );
    div()
        .flex_none()
        .flex()
        .flex_col()
        .children(space(tab_bar && full_screen))
        .child(row)
        .children(space(tab_bar && !full_screen))
        .into_any_element()
}

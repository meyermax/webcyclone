//! The title bar the window draws itself (UI-9, RU-3, docs/decisions/0048): the row after the controls of the system
//! ("traffic lights", `Cx::chrome_insets`), which moves the window when it is dragged, with the button of the project
//! (`crate::switcher`).

use std::path::{Path, PathBuf};

use rune::{Color, El, PointerPress, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::icons::{ActionIcon, Icon};

use super::{stripes::tooltip_text, title_menu};
use crate::{icons, look, palettes, plugin, surface::CONTROL_RADIUS, switcher, window::State};

/// Where the row begins after the buttons of the system, and in a full screen window, which has none.
const AFTER_THE_BUTTONS: f32 = 78.;
const EDGE: f32 = 10.;

/// The buttons at the right and their icons.
const BUTTON: f32 = 26.;
const ICON: f32 = 16.;

/// How much of the color of the project is at the left end of the bar, and where in the bar nothing is left of it.
const GRADIENT: (f32, f32) = (0.35, 0.3);

/// The row of the window's title bar.
pub fn view(s: &State, leading: f32) -> El {
    let bar = row()
        .key("title-bar")
        .h(look::TITLE_BAR_HEIGHT)
        .w_full()
        .pl(match leading > 0. {
            true => leading.max(AFTER_THE_BUTTONS),
            false => EDGE,
        })
        .pr(EDGE)
        .gap(6.)
        .center_y()
        .window_drag();
    if s.project.is_some() {
        let bar = match switcher::color(s).filter(|_| title_menu::has_gradient(s)) {
            Some(color) => with_the_color(bar, color),
            None => bar,
        };
        return bar
            .on_secondary_press(|s: &mut State, at: PointerPress, tx: &mut Tx| {
                title_menu::about_the_project(s, (at.x, at.y), tx);
            })
            .child(switcher::button(s))
            .children(super::title_branch::view(s))
            .child(el().grow(1.))
            .children(crate::editor::runs::widget::view(s))
            .child(search(s))
            .child(gear(s));
    }
    if s.projects.waiting_root().is_some() {
        return bar.child(switcher::button(s));
    }
    // The window without a project: the name of the application.
    let title = s.title();
    bar.child(
        text(title.clone())
            .key(TITLE_ID)
            .role("heading")
            .label(title)
            .px(6.)
            .font(TextStyle::new(13., 600.))
            .color(s.look.text()),
    )
}

/// The color of the project goes from the left end of the bar and fades out.
fn with_the_color(bar: El, color: Color) -> El {
    let (share, end) = GRADIENT;
    bar.linear_gradient(
        std::f32::consts::FRAC_PI_2,
        [(0., color.alpha(share)), (end, color.alpha(0.))],
    )
}

fn search(s: &State) -> El {
    let title = t!("commands.search_everywhere").into_owned();
    let project = s.project.as_ref();
    let keys = project.and_then(|project| {
        let keymap = project.keymap.keymap();
        keymap.shortcuts(plugin::SEARCH_EVERYWHERE).first().cloned()
    });
    let help = tooltip_text(&title, keys.as_ref());
    let button = button(s, title_menu::SEARCH_ID, ActionIcon::Search, title);
    button.help(help).on_press(|s: &mut State, tx: &mut Tx| {
        let context = palettes::place_keys(s, tx);
        palettes::run_bound(s, plugin::SEARCH_EVERYWHERE, &context, tx);
    })
}

fn gear(s: &State) -> El {
    let title = t!("title_menu.gear").into_owned();
    let button = button(s, title_menu::GEAR_ID, ActionIcon::Settings, title.clone());
    button.help(title).on_press(title_menu::gear)
}

fn button(s: &State, key: &'static str, icon: ActionIcon, title: String) -> El {
    let icon = icons::picture(&Icon::Action(icon));
    el().key(key)
        .size(BUTTON, BUTTON)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(s.look.button_hover())
        .role("button")
        .label(title)
        .keyboard_focus_only()
        // The focus of before is what the list and the menu give back.
        .preserve_focus_on_press(true)
        .child(icon.element(s.look.dark, ICON, None).a11y_hidden())
}

/// The title of a window without a project put together.
pub const TITLE_ID: &str = "window-title";

/// A path as the person reads it: `~` for their home.
pub fn home_relative(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        Some(_) => "~".into(),
        None => path.display().to_string(),
    }
}

//! The title bar the window draws itself (UI-9, RU-3, docs/decisions/0048): the row after the controls of the system
//! ("traffic lights", `Cx::chrome_insets`), which moves the window when it is dragged, with the button of the project
//! (`crate::switcher`) and what the person wants after it (U57, `crate::own_menus`): the branch, the runs, the search, the
//! gear and buttons of commands. Without its buttons (UI-19) it says the file in front.

use std::path::{Path, PathBuf};

use rune::{Color, El, PointerPress, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::Command,
        icons::{ActionIcon, Icon},
    },
    is_available,
};

use super::{stripes::tooltip_text, title_branch, title_menu};
use crate::{
    editor::runs::widget, icons, look, own_menus, palettes, plugin, surface::CONTROL_RADIUS,
    switcher, window::State,
};

/// Where the row begins after the buttons of the system, and in a full screen window, which has none.
const AFTER_THE_BUTTONS: f32 = 78.;
const EDGE: f32 = 10.;

/// The buttons at the right and their icons.
const BUTTON: f32 = 26.;
const ICON: f32 = 16.;

/// The widest the title of a button of a command is.
const TITLE: f32 = 180.;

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
        let bar = bar
            .on_secondary_press(|s: &mut State, at: PointerPress, tx: &mut Tx| {
                title_menu::about_the_project(s, (at.x, at.y), tx);
            })
            .child(switcher::button(s));
        return match title_menu::toolbar(s) {
            Some(items) => bar.children(items.iter().filter_map(|item| part(s, item))),
            None => bar.children(file_in_front(s)),
        };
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

/// An item of the bar with the menu of its right button; `None`: there is nothing to show for it now.
fn part(s: &State, item: &str) -> Option<El> {
    let part = match item {
        own_menus::ROOM => return Some(el().grow(1.)),
        own_menus::BRANCH => title_branch::view(s)?,
        own_menus::RUNS => widget::view(s)?,
        own_menus::SEARCH => search(s),
        own_menus::GEAR => gear(s),
        command => of_a_command(s, command)?,
    };
    let item = item.to_owned();
    let menu = move |s: &mut State, at: PointerPress, tx: &mut Tx| {
        title_menu::about_a_button(s, &item, (at.x, at.y), tx);
    };
    Some(part.on_secondary_press(menu))
}

/// The button of a command: its title, as the contract has no icon for a command.
fn of_a_command(s: &State, command: &str) -> Option<El> {
    let project = s.project.as_ref()?;
    let entry = project.registry.find::<Command>(command)?;
    let title = own_menus::title_of(&project.registry, command)?;
    let keymap = project.keymap.keymap();
    let help = tooltip_text(&title, keymap.shortcuts(command).first());
    let color = match is_available(&entry, &super::context_keys(s)) {
        true => s.look.text(),
        false => s.look.muted(),
    };
    let words = text(title.clone())
        .max_w(TITLE)
        .truncate()
        .font(TextStyle::new(13., 400.))
        .color(color)
        .a11y_hidden();
    let command = command.to_owned();
    let button = row()
        .key(title_menu::button_key(&command))
        .h(BUTTON)
        .px(8.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .hover(s.look.button_hover())
        .role("button")
        .label(title)
        .help(help)
        .keyboard_focus_only()
        // The command is about the place with the focus.
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let context = palettes::place_keys(s, tx);
            palettes::run_bound(s, &command, &context, tx);
        })
        .child(words);
    Some(button)
}

/// The file in front, beside the project in a bar without buttons; the tooltip has its whole path.
fn file_in_front(s: &State) -> Option<El> {
    let project = s.project.as_ref()?;
    let name = s.editor.front()?.name.clone();
    let whole = home_relative(&project.root.join(&name));
    let words = text(name.clone())
        .key(title_menu::FILE_ID)
        .label(name)
        .help(whole)
        .font(TextStyle::new(13., 400.))
        .color(s.look.muted())
        .truncate()
        .min_w(0.)
        .shrink();
    Some(words)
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

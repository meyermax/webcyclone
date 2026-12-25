//! How the navigation bar looks: the steps with an arrow between two, the list under a step, the menu of a step.

use rune::{Align, El, PointerPress, ScrollSpec, Side, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::icons::Icon;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    BAR, LIST, List, MENU, NavigationBar, Row, STATUS_BAR, SUBMENU, Step, TOP, TYPED, WHOSE, Walk,
    What, close_menu, key_of_the_bar, key_of_the_list, label, leave, lost_the_focus, open_menu,
    place, press, row_key, step_key, steps,
};
use crate::{
    icons,
    menus::view::{self as menu_view, Names},
    scroll_bars,
    window::State,
};

/// How high the bar is under the title bar, and a step in it.
const HEIGHT: f32 = 28.;
const STEP: f32 = 20.;
const ICON: f32 = 14.;
const ARROW: f32 = 12.;
/// A row of the list, how wide the list is at least and how high at most.
const ROW: f32 = 24.;
const WIDTH: f32 = 220.;
const HIGHEST: f32 = 420.;
/// How much further a part of a part of a file begins.
const DEEPER: f32 = 14.;
/// How wide the menu of a step is.
const MENU_WIDTH: f32 = 280.;

/// The bar in the status bar; `None`: it is elsewhere.
pub(crate) fn view(s: &State) -> Option<El> {
    (place(s)? == STATUS_BAR).then(|| bar(s).h_full())
}

/// The bar under the title bar.
pub(crate) fn on_top(s: &State) -> Option<El> {
    (place(s)? == TOP).then(|| bar(s).h(HEIGHT).w_full().px(8.))
}

/// What the bar takes of the window under the title bar.
pub(crate) fn height(s: &State) -> f32 {
    match place(s) {
        Some(TOP) => HEIGHT,
        _ => 0.,
    }
}

fn bar(s: &State) -> El {
    let look = &s.look;
    let steps = steps(s);
    let at = s.navigation_bar.walk.as_ref().map(|walk| walk.at);
    let last = steps.len().saturating_sub(1);
    let mut bar = row()
        .key(BAR)
        .role("navigation")
        .label(label())
        .min_w(0.)
        .shrink()
        .gap(2.)
        .px(4.)
        .center_y()
        .no_focus_ring();
    if at.is_some() {
        bar = bar.focusable(true).on_key(key_of_the_bar).on_focus_change(
            |s: &mut State, has_it, _: &mut Tx| {
                if !has_it {
                    lost_the_focus(s);
                }
            },
        );
    }
    for (place, step) in steps.into_iter().enumerate() {
        if place > 0 {
            bar = bar.child(icons::chevron(false).element(look.dark, ARROW, None));
        }
        bar = bar.child(one(look, place, step, at == Some(place), place == last));
    }
    bar
}

fn one(look: &Look, at: usize, step: Step, is_here: bool, is_last: bool) -> El {
    let icon = match step.is_file {
        true => Some(icons::file_picture(&step.name).element(look.dark, ICON, None)),
        // The name says of the project and of its directories what they are.
        false => None,
    };
    let color = if is_last || is_here {
        look.text()
    } else {
        look.muted()
    };
    let shown = text(step.name.clone())
        .font(TextStyle::new(UI_TEXT_SIZE - 1., 400.))
        .color(color)
        .truncate();
    let made = row()
        .key(step_key(at))
        .role("button")
        .label(step.name.clone())
        .says_selected(is_here)
        .h(STEP)
        .px(4.)
        .gap(4.)
        .center_y()
        .min_w(0.)
        .shrink()
        .radius(4.)
        .hover(look.hover())
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, tx: &mut Tx| press(s, at, tx))
        .on_secondary_press(move |s: &mut State, at: PointerPress, tx: &mut Tx| {
            open_menu(s, &step, (at.x, at.y), tx);
        })
        .children(icon.map(El::a11y_hidden))
        .child(shown.a11y_hidden());
    match is_here {
        true => made.fill(look.selected_row()),
        false => made,
    }
}

/// The list and the menu, over the window.
pub(crate) fn overlay(s: &State) -> Vec<El> {
    let NavigationBar { walk, .. } = &s.navigation_bar;
    let list = walk.as_ref().and_then(|walk| list(s, walk));
    list.into_iter().chain(menu(s)).collect()
}

fn list(s: &State, walk: &Walk) -> Option<El> {
    let look = &s.look;
    let content = match &walk.list {
        List::Closed | List::Reading { is_open: false, .. } => return None,
        // What was in the list is not of this step.
        List::Reading { .. } => vec![el().h(ROW)],
        List::Empty => vec![nothing(look)],
        List::Open { rows, popup } => {
            let shown = popup.shown().map(|(at, _)| {
                let is_on = popup.highlighted() == Some(at);
                row_view(look, at, &rows[at], is_on)
            });
            let mut content: Vec<El> = shown.collect();
            if content.is_empty() {
                content.push(nothing(look));
            }
            content
        }
    };
    let typed = match &walk.list {
        List::Open { popup, .. } => popup.typed(),
        _ => "",
    };
    let viewport = col()
        .key("navigation-bar-rows")
        .max_h(HIGHEST)
        .scroll(ScrollSpec::default())
        .children(content);
    let side = match place(s) {
        Some(TOP) => Side::Bottom,
        _ => Side::Top,
    };
    let list = col()
        .key(LIST)
        .role("menu")
        .label(label())
        .min_w(WIDTH)
        .padding(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .modal_tx(true, leave)
        .on_key(key_of_the_list)
        .children((!typed.is_empty()).then(|| typed_row(typed, look)))
        .child(scroll_bars::down(viewport, look))
        .anchored(step_key(walk.at), side, Align::Start, 4.)
        .anchored_margin(8.);
    Some(list)
}

fn typed_row(typed: &str, look: &Look) -> El {
    let icon = icons::search().element(look.dark, ICON, Some(look.muted()));
    row()
        .key(TYPED)
        .role("status")
        .label(typed.to_owned())
        .h(ROW)
        .px(8.)
        .gap(6.)
        .center_y()
        .child(icon.a11y_hidden())
        .child(text(typed.to_owned()).color(look.text()).truncate())
}

fn nothing(look: &Look) -> El {
    let note = t!("navigation_bar.nothing").into_owned();
    row().h(ROW).px(8.).center_y().child(
        text(note)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.muted()),
    )
}

fn row_view(look: &Look, at: usize, of: &Row, is_on: bool) -> El {
    let icon = match &of.what {
        What::Directory(_) => Some(icons::picture(&Icon::Directory).element(look.dark, ICON, None)),
        What::File(path) => Some(icons::file_picture(path).element(look.dark, ICON, None)),
        What::Part(..) => None,
    };
    let shown = text(of.title.clone())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text())
        .truncate();
    let made = row()
        .key(row_key(at))
        .role("menuitem")
        .label(of.title.clone())
        .focusable(false)
        .w_full()
        .h(ROW)
        .pl(8. + DEEPER * of.depth as f32)
        .pr(8.)
        .gap(6.)
        .center_y()
        .radius(4.)
        .hover(look.hover())
        .on_press(move |s: &mut State, tx: &mut Tx| super::choose(s, at, tx))
        .children(icon.map(El::a11y_hidden))
        .child(shown.a11y_hidden());
    match is_on {
        true => made.fill(look.selected_row()),
        false => made,
    }
}

fn menu(s: &State) -> Option<El> {
    let open = s.navigation_bar.menu.as_ref()?;
    let names = Names {
        menu: MENU.into(),
        submenu: SUBMENU.into(),
        item: super::item_key(""),
        theme: format!("{MENU}-theme-"),
    };
    let (x, y) = open.at;
    let placed = |menu: El| {
        menu.label(label())
            .focusable(true)
            .autofocus()
            .no_focus_ring()
            .modal_tx(true, close_menu)
            .on_key(|s: &mut State, event, tx: &mut Tx| menu_view::key(s, event, WHOSE, tx))
            .anchored_rect([x, y, 0., 0.], Side::Bottom, Align::Start, 0.)
    };
    let menus = menu_view::overlay(&open.menu, &names, MENU_WIDTH, WHOSE, &s.look, placed);
    let mut menus = menus.into_iter();
    // A press in a submenu is one in the menu, which takes every other one: the submenus are inside it.
    Some(menus.next()?.children(menus))
}

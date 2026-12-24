//! How the lists over the bar of the tabs look, and their keys: as the menu of a tool window (UI-23), over everything in
//! the window, so that a test without a window sees them and a reader of the screen reads them as a menu.

use rune::{Align, El, KeyEvent, Side, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_view_api::Look;

use super::{
    menu::{self, About, Act},
    popup::{Item, Line, Pressed},
    room,
};
use crate::{
    icons,
    look::{PLATE_RADIUS, ROW_HEIGHT, TAB_ICON},
    theme::TEXT_SIZE,
    window::State,
};

/// The key of the open list: the menu of a tab, or the tabs out of sight.
pub const MENU: &str = "tab-menu";
/// The key of what was typed to find a tab in the list.
pub const TYPED: &str = "tab-menu-typed";

/// The key of an item of the menu of a tab, by its name.
pub fn item_key(name: &str) -> String {
    format!("tab-menu-{name}")
}

/// The narrowest a list is, as the menus of the tool windows.
const WIDTH: f32 = 280.;

/// The open list.
pub fn view(s: &State) -> Option<El> {
    let open = s.editor.parts.tabs.open.as_ref()?;
    let look = &s.look;
    let mut list = col()
        .key(MENU)
        .role("menu")
        .label(match open.about {
            About::Tab { .. } => t!("editor.tab.menu.label").into_owned(),
            About::Bar(_) => t!("editor.tab.commands.show_hidden").into_owned(),
        })
        .min_w(WIDTH)
        .padding(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .modal_tx(true, menu::close)
        .on_key(key);
    list = match open.about {
        About::Tab { at: (x, y), .. } => {
            list.anchored_rect([x, y, 0., 0.], Side::Bottom, Align::Start, 0.)
        }
        About::Bar(bar) => room::under_the_button(list, bar),
    }
    .anchored_margin(8.);
    let typed = open.popup.typed();
    if !typed.is_empty() {
        list = list.child(typed_row(typed, look));
    }
    for (line, shown) in open.popup.shown() {
        list = list.child(match shown {
            Line::Separator => el()
                .role("separator")
                .h(1.)
                .my(4.)
                .mx(4.)
                .fill(look.border()),
            Line::Item(item) => item_row(item, open.popup.highlighted() == Some(line), look),
        });
    }
    Some(list)
}

/// What was typed, over the tabs that match it.
fn typed_row(typed: &str, look: &Look) -> El {
    let icon = icons::search().element(look.dark, TAB_ICON, Some(look.muted()));
    row()
        .key(TYPED)
        .role("status")
        .label(typed.to_owned())
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(6.)
        .center_y()
        .child(icon.a11y_hidden())
        .child(text(typed.to_owned()).color(look.text()).truncate())
}

fn item_row(item: &Item<Act>, is_highlighted: bool, look: &Look) -> El {
    let color = match item.is_available {
        true => look.text(),
        false => look.muted().alpha(0.6),
    };
    let mut line = row()
        .key(item_key(&item.name))
        .role("menuitem")
        .label(item.title.clone())
        .disabled(!item.is_available)
        // The list has the focus and the keys.
        .focusable(false)
        .w_full()
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(24.)
        .center_y()
        .radius(PLATE_RADIUS);
    let title = text(item.title.clone()).color(color).grow(1.).truncate();
    line = match item.what {
        // As in the bar, the picture is the one of the name.
        Act::Show(_) => line.gap(6.).child(
            icons::file_picture(&item.title)
                .element(look.dark, TAB_ICON, None)
                .a11y_hidden(),
        ),
        _ => line,
    }
    .child(title);
    if let Some(keys) = &item.keys {
        line = line.description(keys.clone()).child(
            text(keys.clone())
                .font(TextStyle::new(TEXT_SIZE, 400.))
                .color(look.muted()),
        );
    }
    if is_highlighted {
        line = line.fill(look.selected_row());
    }
    if item.is_available {
        let what = item.what;
        line = line
            .hover(look.hover())
            .on_press(move |s: &mut State, tx: &mut Tx| menu::choose(s, what, tx));
    }
    line
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.editor.parts.tabs.open else {
        return false;
    };
    match open.popup.key(event) {
        Pressed::NotMine => return false,
        Pressed::Stays => {}
        Pressed::Closes => menu::close(s, tx),
        Pressed::Chose(act) => menu::choose(s, act, tx),
    }
    true
}

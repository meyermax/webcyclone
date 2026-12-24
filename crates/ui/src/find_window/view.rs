//! The tabs of the searches in the title of the tool window Find (N6): a press shows one, the middle button closes it, the
//! right one opens its menu. A button after them lists all of them, as they may not fit.

use rune::{El, PointerPress, TextStyle, Tx, TxHandler, el, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says, UI_TEXT_SIZE};

use super::{SHOW_TABS, What, menu, replace, searches::Search, service, shows::Shows};
use crate::{
    editor::{
        find::view::{keys_of, picture_button},
        language::windows::FIND_WINDOW,
    },
    find_in_files::replace::shortened,
    icons,
    surface::{self, Face, ROW_RADIUS},
    window::State,
};

/// The key of the list of the tabs.
pub const TABS: &str = "find-window-tabs";
/// The key of the button that lists all of them.
pub const ALL_TABS: &str = "find-window-all-tabs";

/// The bar under the places of a search of Replace in Files (N33), what it says and its buttons.
pub const REPLACES: &str = "find-window-replaces";
pub const REPLACE_ALL: &str = "find-window-replace-all";
pub const REPLACE_SELECTED: &str = "find-window-replace-selected";

/// The button in the title that opens the menu of the switches (N32).
pub const OPTIONS: &str = "find-window-options";

/// The key of the tab of a search.
pub fn tab_key(tab: u64) -> String {
    format!("find-window-tab-{tab}")
}

/// The key of the button that closes a tab.
pub fn close_key(tab: u64) -> String {
    format!("{}-close", tab_key(tab))
}

const HEIGHT: f32 = 22.;
const BAR: f32 = 32.;
const WIDEST: f32 = 200.;
const ICON: f32 = 12.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// The tabs for the title of the tool window `window`; `None`: it is another one, there is no search, or a refactoring
/// is in their place.
pub fn tabs(s: &State, window: &str) -> Option<El> {
    if window != FIND_WINDOW || super::has_a_refactoring(s) {
        return None;
    }
    let shared = service(s)?;
    let searches = shared.find.searches();
    let front = searches.front()?.id;
    let look = &s.look;
    let tabs = searches.tabs().iter();
    let list = row()
        .key(TABS)
        .role("tablist")
        .label(t!("find_window.tabs").into_owned())
        .ml(4.)
        .gap(2.)
        .shrink()
        .min_w(0.)
        .clip_x()
        .children(tabs.map(|search| tab(search, search.id == front, look)));
    let mut all = row().shrink().min_w(0.).center_y().child(list);
    if searches.tabs().len() > 1 {
        let title = super::title(SHOW_TABS);
        let keys = keys_of(s, SHOW_TABS);
        let picture = icons::chevron(true);
        let open = TxHandler::new(menu::open_tabs);
        all = all.child(picture_button(
            ALL_TABS,
            title,
            keys.as_ref(),
            picture,
            look,
            open,
        ));
    }
    Some(all)
}

fn tab(search: &Search, is_front: bool, look: &Look) -> El {
    let id = search.id;
    let title = search.what().title();
    let color = match is_front {
        true => look.panel_text(),
        false => look.muted(),
    };
    let says = match search.is_pinned {
        true => t!("find_window.pinned", title = title).into_owned(),
        false => title.clone(),
    };
    // A pin says that the tab is pinned, and a press on it takes it off, as in the editors.
    let (name, picture, pressed): (_, _, fn(&mut State, u64, &mut Tx)) = match search.is_pinned {
        true => (t!("find_window.unpin"), icons::pin(), |s, id, _| {
            super::pin(s, id);
        }),
        false => (t!("find_window.close"), icons::close(), close),
    };
    let button = row()
        .key(close_key(id))
        .role("button")
        .label(name.into_owned())
        .size(16., 16.)
        .center()
        .radius(ROW_RADIUS)
        .hover(look.button_hover())
        .on_press(move |s: &mut State, tx: &mut Tx| pressed(s, id, tx))
        .child(picture.element(look.dark, ICON, Some(color)).a11y_hidden());
    let tab = row()
        .key(tab_key(id))
        .role("tab")
        .label(says)
        .says_selected(is_front)
        .max_w(WIDEST)
        .min_w(0.)
        .h(HEIGHT)
        .pl(8.)
        .pr(3.)
        .gap(4.)
        .center_y()
        .radius(ROW_RADIUS)
        .on_press(move |s: &mut State, tx: &mut Tx| super::show_tab(s, id, tx))
        .on_middle_press(move |s: &mut State, tx: &mut Tx| close(s, id, tx))
        .on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
            menu::open_of_tab(s, id, (press.x, press.y), tx);
        })
        .child(text(title).font(TEXT).color(color).truncate().shrink())
        .child(el().child(button));
    match is_front {
        true => tab.fill(look.selected_row()),
        false => tab.hover(look.hover()),
    }
}

/// The button of the switches, in the title of the tool window `window`; `None`: it is another one.
pub fn options_button(s: &State, window: &str) -> Option<El> {
    if window != FIND_WINDOW || super::has_a_refactoring(s) {
        return None;
    }
    let look = &s.look;
    let button = picture_button(
        OPTIONS,
        t!("editor.find.window_view_options").into_owned(),
        keys_of(s, super::VIEW_OPTIONS).as_ref(),
        icons::funnel(),
        look,
        TxHandler::new(super::shows::open_menu),
    );
    let shows = service(s).map(|shared| shared.find.searches().shows());
    // Some places may be missing for it: the button says so.
    Some(match shows.is_some_and(Shows::leaves_some_out) {
        true => button.fill(look.button_on()),
        false => button,
    })
}

/// The bar under the rows of the tool window `window`: what takes the place of the matches, and the buttons that do it.
/// `None`: it is another window, or the search in front was not made to replace.
pub fn below(s: &State, window: &str) -> Option<El> {
    if window != FIND_WINDOW || super::has_a_refactoring(s) {
        return None;
    }
    let shared = service(s)?;
    let searches = shared.find.searches();
    let search = searches.front()?;
    let (What::Text(asked), Some(with)) = (search.what(), &search.replacement) else {
        return None;
    };
    let look = &s.look;
    let old = shortened(&asked.query);
    let says = match with.new.is_empty() {
        true => t!("find_in_files.is_removed", old = old).into_owned(),
        false => {
            let new = shortened(&with.new);
            t!("find_in_files.becomes", old = old, new = new).into_owned()
        }
    };
    let button = |key, title: String, selected| {
        let is_ready = !replace::places(s, search, selected).is_empty();
        let pressed = TxHandler::new(move |s: &mut State, tx: &mut Tx| {
            replace::replace(s, selected, tx);
        });
        let button = surface::button(key, title, Face::Plain, look, pressed);
        surface::small(button).disabled(!is_ready)
    };
    let all = t!("editor.find.window_replace_all").into_owned();
    let selected = t!("editor.find.window_replace_selected").into_owned();
    let bar = row()
        .key(REPLACES)
        .role("group")
        .label(says.clone())
        .w_full()
        .h(BAR)
        .px(8.)
        .gap(8.)
        .center_y()
        .border_sides([1., 0., 0., 0.], look.border())
        .child(button(REPLACE_ALL, all, false))
        .child(button(REPLACE_SELECTED, selected, true))
        .child(
            text(says)
                .font(TEXT)
                .color(look.muted())
                .truncate()
                .shrink()
                .a11y_hidden(),
        );
    Some(bar)
}

fn close(s: &mut State, id: u64, tx: &mut Tx) {
    super::change(s, |searches| searches.close(id), tx);
}

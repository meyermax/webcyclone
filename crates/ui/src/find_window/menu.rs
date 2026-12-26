//! The lists of the tool window Find (N6): the menu of the right button on a tab, the list of all the tabs, Recent Find
//! Usages. One of them is open at a time; the arrows go through it, Enter or a press chooses, Escape closes it.

use rune::{Align, El, KeyEvent, Side, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{searches::Searches, view};
use crate::{
    editor::{
        find::view::keys_of,
        tabs::popup::{Item, Line, Popup, Pressed},
    },
    palettes::keys::label,
    surface::{self, ROW_RADIUS},
    window::State,
};

pub const LIST: &str = "find-window-list";

/// The key of an item of a list.
pub fn item_key(name: &str) -> String {
    format!("{LIST}-{name}")
}

const WIDTH: f32 = 280.;
const ROW: f32 = 28.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// What an item does. The numbers are the ones of the tabs, of the last item the one of the search before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Close(u64),
    CloseOthers(u64),
    CloseAll,
    Pin(u64),
    Show(u64),
    SearchAgain(usize),
}

/// Where a list is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    At(f32, f32),
    /// Under the button that shows it.
    Tabs,
    Middle,
}

/// An open list.
pub struct Open {
    pub popup: Popup<Act>,
    label: String,
    place: Place,
    return_to: Option<String>,
}

fn item(what: Act, name: String, title: String, keys: Option<String>) -> Item<Act> {
    Item {
        what,
        name,
        title,
        keys,
        is_available: true,
    }
}

fn open(s: &mut State, popup: Option<Popup<Act>>, label: String, place: Place, tx: &mut Tx) {
    let return_to = tx.focused().map(str::to_owned);
    s.find_window.menu = popup.map(|popup| Open {
        popup,
        label,
        place,
        return_to,
    });
}

/// The menu of a tab, at the pointer.
pub fn open_of_tab(s: &mut State, tab: u64, (x, y): (f32, f32), tx: &mut Tx) {
    let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared()) else {
        return;
    };
    let searches = shared.find.searches();
    let Some(search) = searches.get(tab) else {
        return;
    };
    let keys = |command| keys_of(s, command).map(|keys| label(&keys));
    let pin = match search.is_pinned {
        true => t!("find_window.unpin"),
        false => t!("find_window.pin"),
    };
    let mut closes = vec![item(
        Act::Close(tab),
        "close".into(),
        super::title(super::CLOSE_TAB),
        keys(super::CLOSE_TAB),
    )];
    if searches.tabs().len() > 1 {
        closes.push(item(
            Act::CloseOthers(tab),
            "close-others".into(),
            super::title(super::CLOSE_OTHERS),
            None,
        ));
        closes.push(item(
            Act::CloseAll,
            "close-all".into(),
            t!("find_window.close_all").into_owned(),
            None,
        ));
    }
    let pin = item(Act::Pin(tab), "pin".into(), pin.into_owned(), None);
    drop(searches);
    let popup = Popup::menu(vec![closes, vec![pin]]);
    let label = t!("find_window.tabs").into_owned();
    open(s, popup, label, Place::At(x, y), tx);
}

/// All the tabs, under their button.
pub fn open_tabs(s: &mut State, tx: &mut Tx) {
    let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared()) else {
        return;
    };
    let searches = shared.find.searches();
    let tabs = searches.tabs().iter().map(|search| {
        let name = format!("tab-{}", search.id);
        item(Act::Show(search.id), name, search.what().title(), None)
    });
    let popup = Popup::list(tabs.collect());
    drop(searches);
    let place = match s
        .shell
        .places
        .is_shown(crate::editor::language::windows::FIND_WINDOW)
    {
        true => Place::Tabs,
        false => Place::Middle,
    };
    open(s, popup, super::title(super::SHOW_TABS), place, tx);
}

/// Recent Find Usages: the names whose usages were looked for, the last one first, with their files.
pub fn open_recent(s: &mut State, tx: &mut Tx) {
    let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared()) else {
        return;
    };
    let searches = shared.find.searches();
    let recent = searches.recent().iter().enumerate();
    let items = recent.map(|(number, (name, at))| {
        let place = format!("{}:{}", at.path, at.range.start.line + 1);
        let id = format!("recent-{number}");
        item(Act::SearchAgain(number), id, name.clone(), Some(place))
    });
    let items: Vec<_> = items.collect();
    drop(searches);
    let mut popup = Popup::list(items);
    if popup.is_none() {
        let mut nothing = item(
            Act::CloseAll,
            "nothing".into(),
            t!("find_window.nothing_recent").into_owned(),
            None,
        );
        nothing.is_available = false;
        popup = Popup::list(vec![nothing]);
    }
    open(s, popup, super::title(super::RECENT), Place::Middle, tx);
}

pub fn close(s: &mut State, tx: &mut Tx) {
    if let Some(open) = s.find_window.menu.take()
        && let Some(key) = open.return_to
    {
        tx.return_focus(key, false);
    }
}

fn choose(s: &mut State, act: Act, tx: &mut Tx) {
    close(s, tx);
    match act {
        Act::Close(tab) => super::change(s, |searches| searches.close(tab), tx),
        Act::CloseOthers(tab) => super::change(s, |searches| searches.close_others(tab), tx),
        Act::CloseAll => super::change(s, Searches::close_all, tx),
        Act::Pin(tab) => super::pin(s, tab),
        Act::Show(tab) => super::show_tab(s, tab, tx),
        Act::SearchAgain(number) => super::search_recent(s, number),
    }
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.find_window.menu else {
        return false;
    };
    match open.popup.key(event) {
        Pressed::NotMine => return false,
        Pressed::Stays => {}
        Pressed::Closes => close(s, tx),
        Pressed::Chose(act) => choose(s, act, tx),
    }
    true
}

/// The open list over the window.
pub fn overlay(s: &State) -> Option<El> {
    let open = s.find_window.menu.as_ref()?;
    let look = &s.look;
    let mut list = surface::card(look.popup(), look)
        .key(LIST)
        .role("menu")
        .label(open.label.clone())
        .min_w(WIDTH)
        .padding(4.)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .modal_tx(true, close)
        .on_key(key);
    let typed = open.popup.typed();
    if open.place == Place::Middle {
        list = list.child(surface::heading(&open.label, look));
    }
    if !typed.is_empty() {
        let says = text(typed.to_owned())
            .label(typed.to_owned())
            .role("status");
        list = list.child(row().h(ROW).px(8.).center_y().child(says.font(TEXT)));
    }
    for (line, shown) in open.popup.shown() {
        list = list.child(match shown {
            Line::Separator => el()
                .role("separator")
                .h(1.)
                .my(4.)
                .mx(4.)
                .fill(look.line_on(look.popup())),
            Line::Item(item) => item_row(item, open.popup.highlighted() == Some(line), look),
        });
    }
    Some(match open.place {
        Place::At(x, y) => list
            .anchored_rect([x, y, 0., 0.], Side::Bottom, Align::Start, 0.)
            .anchored_margin(8.),
        Place::Tabs => list
            .anchored(view::ALL_TABS, Side::Top, Align::Start, 4.)
            .anchored_margin(8.),
        Place::Middle => surface::over("find-window-list-layer", look, list),
    })
}

fn item_row(item: &Item<Act>, is_highlighted: bool, look: &Look) -> El {
    let title = text(item.title.clone()).font(TEXT).truncate().grow(1.);
    let mut line = row()
        .key(item_key(&item.name))
        .role("menuitem")
        .label(item.title.clone())
        .disabled(!item.is_available)
        // The list has the focus and the keys.
        .focusable(false)
        .w_full()
        .h(ROW)
        .px(8.)
        .gap(24.)
        .center_y()
        .radius(ROW_RADIUS)
        .child(title.color(match item.is_available {
            true => look.text(),
            false => look.muted(),
        }));
    if let Some(keys) = &item.keys {
        let after = text(keys.clone()).font(TEXT).color(look.muted());
        line = line.description(keys.clone()).child(after);
    }
    if is_highlighted {
        line = line.fill(look.selected_row());
    }
    if item.is_available {
        let what = item.what;
        line = line
            .hover(look.hover())
            .on_press(move |s: &mut State, tx: &mut Tx| choose(s, what, tx));
    }
    line
}

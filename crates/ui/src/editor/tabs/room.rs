//! The room of a bar of tabs (ED-01): the row scrolls, a button at its right end lists the tabs that are out of sight, and
//! the tab that comes to the front scrolls into sight. A setting makes the tabs narrower first, or lays them in several
//! rows; then there is nothing to scroll.
//!
//! Which tabs are out of sight the places of the elements say, as Rune laid them out: the width of a tab depends on the font.

use std::collections::{BTreeSet, HashMap};

use rune::{Align, El, HasPopup, ScrollPos, ScrollSpec, Side, Tx, col, row};
use rust_i18n::t;
use webcyclone_core::api::{settings::Settings as _, values::Value};

use super::{menu, pins, placement, popup::Popup};
use crate::{
    editor::{Editor, bar::tab_key, splits::layout::GroupId, view::has_tabs},
    icons, look,
    surface::CONTROL_RADIUS,
    window::State,
};

/// How the tabs share the room of the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// One row that scrolls.
    #[default]
    Scroll,
    /// One row whose tabs get narrower, and scroll when they cannot.
    Squeeze,
    /// As many rows as the tabs need.
    Rows,
}

/// The setting, its values and the keys of their texts, the default one first.
pub const SETTING: &str = "editor.tabs-layout";
pub const CHOICES: [(&str, &str, Layout); 3] = [
    ("scroll", "editor.tab.settings.scroll", Layout::Scroll),
    ("squeeze", "editor.tab.settings.squeeze", Layout::Squeeze),
    ("rows", "editor.tab.settings.rows", Layout::Rows),
];

/// The narrowest a tab gets when they share a row: its icon, some letters and the cross.
const NARROWEST: f32 = 84.;

/// The room of the button with the list, at the right end of the bar.
const BUTTON_ROOM: f32 = 28.;

/// The number of a bar in the window: of its split.
pub type Bar = GroupId;

/// `[x, y, width, height]` in the points of the window.
pub(super) type Rect = [f32; 4];

/// What is known of the bars of a window.
#[derive(Default)]
pub struct Room {
    /// The bars whose tabs do not fit.
    overfull: BTreeSet<Bar>,
    /// Where the rows and the tabs are, scrolled as they are now.
    rows: HashMap<Bar, Rect>,
    tabs: HashMap<u64, Rect>,
    /// The tabs that came to the front of their bars: they scroll into sight.
    pub(in crate::editor) reveal: BTreeSet<u64>,
    /// The bars of the last frame, in the order of the splits.
    bars: Vec<Bar>,
}

impl Room {
    pub(in crate::editor) fn forget(&mut self, tab: u64) {
        self.tabs.remove(&tab);
    }

    /// Where the tabs of a bar are, the ones that were laid out.
    pub(super) fn places(&self, order: &[u64]) -> Vec<Rect> {
        let places = order.iter().filter_map(|tab| self.tabs.get(tab));
        places.copied().collect()
    }

    /// The tabs of a bar that are not in sight as a whole, in the order of the bar.
    pub fn hidden(&self, bar: Bar, order: &[u64]) -> Vec<u64> {
        let Some(row) = self.rows.get(&bar) else {
            return Vec::new();
        };
        let is_hidden = |tab: &&u64| {
            self.tabs
                .get(tab)
                .is_some_and(|tab| !is_in_sight(*tab, *row))
        };
        order.iter().filter(is_hidden).copied().collect()
    }
}

/// Whether a tab is in its row from side to side; what is less than a point is rounding.
fn is_in_sight(tab: Rect, row: Rect) -> bool {
    tab[0] > row[0] - 1. && tab[0] + tab[2] < row[0] + row[2] + 1.
}

/// Whether the tabs, `content` wide, need more than the bar has: what is in sight and the room of the button, when it is
/// there. Without that room the button would come and go at one width of the window.
fn is_too_much(content: f32, in_sight: f32, has_button: bool) -> bool {
    let button = if has_button { BUTTON_ROOM } else { 0. };
    content > in_sight + button + 0.5
}

/// What the person chose.
pub fn layout(editor: &Editor) -> Layout {
    let link = editor.link.as_ref();
    let value = link.and_then(|link| link.settings.get(SETTING.into()).ok());
    let mut choices = CHOICES.into_iter();
    choices
        .find(|(name, ..)| value == Some(Value::Text((*name).into())))
        .map(|(.., layout)| layout)
        .unwrap_or_default()
}

pub fn row_key(bar: Bar) -> String {
    format!("editor-tabs-row-{bar}")
}

/// The key of the button that lists the tabs out of sight.
pub fn button_key(bar: Bar) -> String {
    format!("hidden-tabs-{bar}")
}

/// A tab that says where it was laid out.
fn placed(id: u64, tab: El) -> El {
    tab.on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
        s.editor.parts.tabs.room.tabs.insert(id, rect);
        // What is drawn does not depend on it: the list asks when it opens.
        tx.live_only();
    })
}

/// Tabs in as many rows as they need, each as high as the bar with one of them.
pub fn rows(tabs: Vec<(u64, El)>, inset: f32, height: f32) -> El {
    let tabs = tabs.into_iter();
    let tabs = tabs.map(|(id, tab)| placed(id, tab.h(height)));
    row().w_full().pl(inset).flex_wrap().children(tabs)
}

/// The tabs of a bar at a side of the text, one under another: what does not fit scrolls (ED-14).
pub fn column(s: &State, bar: Bar, tabs: Vec<(u64, El)>, inset: f32) -> El {
    let height = s.look.measures().title;
    let tabs = tabs.into_iter();
    let tabs = tabs.map(|(id, tab)| placed(id, tab.w_full().h(height).shrink_by(0.)));
    col()
        .key(row_key(bar))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
            let before = s.editor.parts.tabs.room.rows.insert(bar, rect);
            match before {
                Some(before) if before[3] != rect[3] => reveal_the_front(s, bar),
                _ => tx.live_only(),
            }
        })
        .child(col().w_full().pt(inset).children(tabs))
}

/// The tabs of a bar in their room, and the button when they need more. `inset`: before the first tab.
pub fn view(s: &State, bar: Bar, tabs: Vec<(u64, El)>, inset: f32) -> Vec<El> {
    let layout = layout(&s.editor);
    if layout == Layout::Rows {
        return vec![rows(tabs, inset, s.look.measures().title)];
    }
    let count = tabs.len();
    let tabs = tabs.into_iter().map(|(id, tab)| {
        let tab = match layout {
            Layout::Squeeze => tab.shrink().min_w(NARROWEST),
            _ => tab,
        };
        placed(id, tab)
    });
    let mut content = row().h_full().pl(inset).children(tabs);
    // What scrolls is as wide as its tabs are, unless it is given a width: the one the row had when it was laid out last.
    let known = s.editor.parts.tabs.room.rows.get(&bar);
    if let Some(row) = known.filter(|_| layout == Layout::Squeeze) {
        content = content.w(row[2].max(inset + NARROWEST * count as f32));
    }
    let has_button = s.editor.parts.tabs.room.overfull.contains(&bar);
    let scroll = row()
        .key(row_key(bar))
        .grow(1.)
        .min_w(0.)
        .h_full()
        .scroll_x()
        .scroll_x_wheel(true)
        .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
            let before = s.editor.parts.tabs.room.rows.insert(bar, rect);
            match before {
                Some(before) if before[2] != rect[2] => reveal_the_front(s, bar),
                None if layout == Layout::Squeeze => {}
                _ => tx.live_only(),
            }
        })
        .on_scroll_offset_state(move |s: &mut State, at: ScrollPos, tx: &mut Tx| {
            measured(s, bar, at, has_button, tx);
        })
        .child(content);
    let mut views = vec![scroll];
    if has_button {
        views.push(button(s, bar));
    }
    views
}

/// The row was laid out or scrolled: the button comes when the tabs need more than the bar has, and goes when they fit.
fn measured(s: &mut State, bar: Bar, at: ScrollPos, has_button: bool, tx: &mut Tx) {
    let in_sight = at.viewport[0];
    let is_overfull = is_too_much(in_sight + at.max[0], in_sight, has_button);
    if is_overfull == has_button {
        tx.live_only();
        return;
    }
    let room = &mut s.editor.parts.tabs.room;
    match is_overfull {
        true => room.overfull.insert(bar),
        false => room.overfull.remove(&bar),
    };
    reveal_the_front(s, bar);
}

/// The row has another width, or the button takes the room at its right end: the tab in front may be out of sight.
fn reveal_the_front(s: &mut State, bar: Bar) {
    let group = s.editor.parts.splits.layout().group(bar);
    let front = group.and_then(|group| group.front());
    s.editor.parts.tabs.room.reveal.extend(front);
}

fn button(s: &State, bar: Bar) -> El {
    let look = &s.look;
    let title = t!("editor.tab.commands.show_hidden").into_owned();
    row()
        .key(button_key(bar))
        .role("button")
        .label(title.clone())
        .help(title)
        .has_popup(HasPopup::Menu)
        .expanded(menu::is_open_for(s, bar))
        .size(look::TAB_CLOSE, look::TAB_CLOSE)
        .mx((BUTTON_ROOM - look::TAB_CLOSE) / 2.)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .keyboard_focus_only()
        // What had the focus gets it back from the list.
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, tx: &mut Tx| open(s, bar, tx))
        .child(
            icons::project_arrow()
                .element(look.dark, look::TAB_ICON, Some(look.text()))
                .a11y_hidden(),
        )
}

/// Opens the list of the tabs of a bar that are out of sight; nothing without any.
pub fn open(s: &mut State, bar: Bar, tx: &mut Tx) {
    // Only one row over or under the text has the button the list is placed under. After such a row the last places of its
    // tabs are still known.
    let is_aside = placement::of(&s.editor).is_aside();
    if !has_tabs(s) || is_aside || layout(&s.editor) == Layout::Rows {
        return;
    }
    let parts = &s.editor.parts;
    let Some(group) = parts.splits.layout().group(bar) else {
        return;
    };
    let mut hidden = parts.tabs.room.hidden(bar, group.tabs());
    if pins::have_a_row(&s.editor) {
        // Their row shows every one of them.
        hidden.retain(|tab| !group.strip().is_pinned(*tab));
    }
    let list = Popup::list(menu::items_of(s, hidden));
    menu::show(s, list.map(menu::Shown::List), menu::About::Bar(bar), tx);
}

/// Places the list under its button.
pub fn under_the_button(list: El, bar: Bar) -> El {
    list.anchored(button_key(bar), Side::Bottom, Align::End, 4.)
}

/// The start of a frame: the tabs that came to the front scroll into sight.
pub fn poll(editor: &mut Editor, tx: &mut Tx) -> bool {
    let groups = editor.parts.splits.layout().groups();
    let bars: Vec<Bar> = groups.iter().map(|group| group.id).collect();
    let fronts: Vec<u64> = groups.iter().filter_map(|group| group.front()).collect();
    let room = &mut editor.parts.tabs.room;
    if room.bars != bars {
        // With a split more or less a row is somewhere else in the tree, and Rune forgets how far it was scrolled.
        room.bars = bars;
        room.reveal.extend(fronts);
    }
    let tabs = std::mem::take(&mut editor.parts.tabs.room.reveal);
    for tab in &tabs {
        tx.scroll_into_view(tab_key(*tab));
    }
    !tabs.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ED-01: the button comes when the tabs do not fit into the whole bar, and stays until they fit without it.
    #[test]
    fn e1_the_button_does_not_come_and_go_at_one_width() {
        // A bar of 300: 300 in sight without the button, 272 with it.
        assert!(!is_too_much(300., 300., false));
        assert!(is_too_much(301., 300., false));
        assert!(is_too_much(301., 272., true));
        assert!(
            !is_too_much(290., 272., true),
            "they fit without the button"
        );
    }

    /// ED-01: a tab that is cut at a side of the row is hidden too; one the bar has not laid out yet is not.
    #[test]
    fn e1_a_tab_that_is_cut_is_hidden() {
        let mut room = Room::default();
        let order = [1, 2, 3, 4, 5];
        assert!(room.hidden(0, &order).is_empty(), "nothing is laid out");
        room.rows.insert(0, [100., 0., 200., 32.]);
        for (tab, x) in [(1, 20.), (2, 99.8), (3, 180.), (4, 240.)] {
            room.tabs.insert(tab, [x, 0., 80., 32.]);
        }
        assert_eq!(room.hidden(0, &order), [1, 4]);
        assert!(room.hidden(7, &order).is_empty(), "another bar");
        room.forget(4);
        assert_eq!(room.hidden(0, &order), [1]);
    }
}

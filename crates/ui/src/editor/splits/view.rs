//! How the splits look (E26, UI-3, UI-16, docs/decisions/0177): the tree of the groups as panes of rune-kit with an edge
//! between two halves that is dragged. A window without splits has the elements it had before there were any.

use rune::{El, Tx, col};
use rune_kit::{Kit, SplitAxis, SplitPane};
use rust_i18n::t;

use super::{
    layout::{Axis, Division, Group, GroupId, Layout, Node},
    tabs,
};
use crate::{
    editor::{Editor, bring_to_front, view::scroll_key},
    window::State,
};

/// The key of the elements of a group, when there are several.
pub fn group_key(id: GroupId) -> String {
    format!("editors-{id}")
}

/// The key of the edge between the halves of a division.
pub fn edge_key(division: GroupId) -> String {
    format!("{}-edge", division_key(division))
}

fn division_key(id: GroupId) -> String {
    format!("editor-split-{id}")
}

/// Every group, `group` draws one with the key it is given.
pub(in crate::editor) fn view(s: &State, group: &dyn Fn(&Group, String) -> El) -> El {
    match s.editor.parts.splits.layout().root() {
        Node::Group(only) => group(only, "editors".to_owned()),
        Node::Division(division) => col()
            .key("editors")
            .w_full()
            .h_full()
            .child(halves(s, division, group)),
    }
}

fn halves(s: &State, division: &Division, group: &dyn Fn(&Group, String) -> El) -> El {
    let half = |node: &Node| match node {
        Node::Division(division) => halves(s, division, group),
        Node::Group(one) => {
            let id = one.id;
            group(one, group_key(id)).on_focus_within_change(
                move |s: &mut State, is_inside: bool, _tx: &mut Tx| {
                    if is_inside {
                        enter(&mut s.editor, id);
                    }
                },
            )
        }
    };
    let axis = match division.axis {
        Axis::Row => SplitAxis::Horizontal,
        Axis::Column => SplitAxis::Vertical,
    };
    let id = division.id;
    let look = &s.look;
    SplitPane::new(
        axis,
        division.share,
        half(&division.first),
        half(&division.second),
    )
    .key(division_key(id))
    .handle_key(edge_key(id))
    .divider_color(look.border())
    .active_color(look.accent())
    .label(t!("editor.splits.edge").into_owned())
    .on_change(move |s: &mut State, share| {
        s.editor.parts.splits.layout.set_share(id, share);
    })
    .build(&Kit::neutral(look.dark))
}

/// The focus came into a group: the person works there now.
fn enter(editor: &mut Editor, group: GroupId) {
    let layout = editor.parts.splits.layout();
    if layout.current().id == group {
        return;
    }
    if let Some(front) = layout.group(group).and_then(Group::front) {
        bring_to_front(editor, front);
    }
}

/// The person pressed something of a tab that may be in another group: it is the one they work in from now on.
pub(in crate::editor) fn enter_tab(editor: &mut Editor, tab: u64) {
    if editor.front != Some(tab) {
        bring_to_front(editor, tab);
    }
}

/// The end of the start of a frame: the twins and the problems of the other groups are the ones of now, and a text whose
/// place in the tree is another one is scrolled as it was, since Rune forgets the scroll of an element that goes.
pub(in crate::editor) fn tick(editor: &mut Editor, tx: &mut Tx) -> bool {
    let mut changed = tabs::follow(editor);
    changed |= tabs::mark_the_others(editor);
    let drawn = places(editor.parts.splits.layout());
    let before = std::mem::replace(&mut editor.parts.splits.drawn, drawn);
    for place in &editor.parts.splits.drawn {
        // A caret that a command moved is scrolled to by the one who moved it.
        if before.contains(place) || editor.brought_in_sight == Some(place.1) {
            continue;
        }
        let scroll = editor.tab(place.1).map(|tab| tab.scroll.get());
        if let Some([x, y]) = scroll.filter(|scroll| *scroll != [0., 0.]) {
            tx.scroll_to_instant(scroll_key(place.1), x, y);
        }
    }
    changed | (before != editor.parts.splits.drawn)
}

/// Where in the tree each tab in front of a group is.
fn places(layout: &Layout) -> Vec<(String, u64)> {
    fn of(node: &Node, place: String, places: &mut Vec<(String, u64)>) {
        match node {
            Node::Group(group) => places.extend(group.front().map(|front| (place, front))),
            Node::Division(division) => {
                let id = division.id;
                of(&division.first, format!("{place}/{id}a"), places);
                of(&division.second, format!("{place}/{id}b"), places);
            }
        }
    }
    let mut places = Vec::new();
    of(layout.root(), String::new(), &mut places);
    places
}

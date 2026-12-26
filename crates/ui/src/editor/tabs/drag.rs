//! A tab that is dragged (ED-11, E25, docs/decisions/0176): along its bar it changes the order, into the bar of another
//! split it goes there, and dropped on the text of another split it comes beside the tab in front there. A line shows the
//! gap it will be in, a tint the split.
//!
//! The windows of the program share a drag (`rune::App`), and the numbers of the tabs are of a window, so a tab says which
//! one it is of and no other takes it.

use std::path::PathBuf;

use rune::{DragPayload, El, PayloadHover, PointerEvent, Tx, el};

use super::{
    placement,
    room::{Bar, Rect},
};
use crate::{
    editor::{Editor, files::outside, refactor::dragged as files, splits},
    window::State,
};

/// What is dragged.
struct Dragged {
    window: String,
    tab: u64,
}

/// Where the tab goes when the button is let go: into a gap of a bar, 0 before its first tab, or into the split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub bar: Bar,
    pub gap: Option<usize>,
}

/// The keys of the marks of the target, for the tests.
pub const GAP_KEY: &str = "tab-drop-gap";
pub const SPLIT_KEY: &str = "tab-drop-split";

const GAP_WIDTH: f32 = 2.;
const TINT: f32 = 0.12;

/// The tab can be dragged.
pub fn source(s: &State, id: u64, tab: El) -> El {
    tab.drag_payload(Dragged {
        window: s.projects.key.clone(),
        tab: id,
    })
}

/// The tab that is dragged, when it is one of this window and is still there.
fn dragged(s: &State, payload: &DragPayload) -> Option<u64> {
    let dragged = payload.downcast_ref::<Dragged>()?;
    let is_here = dragged.window == s.projects.key;
    let layout = s.editor.parts.splits.layout();
    (is_here && layout.group_of(dragged.tab).is_some()).then_some(dragged.tab)
}

/// The file of the tab that is dragged, for the places that take its path (U33).
pub(in crate::editor) fn file(s: &State, payload: &DragPayload) -> Option<PathBuf> {
    let tab = dragged(s, payload)?;
    s.editor.tab(tab).map(|tab| tab.file.clone())
}

/// The bar takes the tabs that are dropped between its own.
pub fn bar(bar: Bar, view: El) -> El {
    view.accepts_payload(|s: &State, payload| dragged(s, payload).is_some())
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, tx: &mut Tx| {
            let target = hover.point().and_then(|at| {
                let tab = dragged(s, hover.payload())?;
                let gap = gap_at(&s.editor, bar, at);
                let group = s.editor.parts.splits.layout().group(bar)?;
                // Where it lands: the pinned tabs and the others do not mix (ED-08).
                let gap = group.strip().nearest_gap(tab, gap);
                goes(&s.editor, tab, bar, gap).then_some(Target {
                    bar,
                    gap: Some(gap),
                })
            });
            aim(s, target, hover, tx);
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, at: PointerEvent, _tx: &mut Tx| {
                if let Some(tab) = dragged(s, payload) {
                    let gap = gap_at(&s.editor, bar, at);
                    splits::commands::drop_into(&mut s.editor, tab, bar, Some(gap));
                }
            },
        )
}

/// A split takes the tabs of the others that are dropped on what it shows, the files of the window Project (U11) and the
/// ones of the file manager (U33).
pub fn split(s: &State, bar: Bar, view: El) -> El {
    let from_another = move |s: &State, payload: &DragPayload| {
        let tab = dragged(s, payload)?;
        (s.editor.parts.splits.layout().group_of(tab) != Some(bar)).then_some(tab)
    };
    let view = view
        .accepts_payload(move |s: &State, payload| {
            from_another(s, payload).is_some() || files::files(s, payload).is_some()
        })
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, tx: &mut Tx| {
            let target = hover.over().then_some(Target { bar, gap: None });
            aim(s, target, hover, tx);
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, _at: PointerEvent, _tx: &mut Tx| {
                if let Some(tab) = from_another(s, payload) {
                    splits::commands::drop_into(&mut s.editor, tab, bar, None);
                } else if let Some(files) = files::files(s, payload) {
                    files::open_in(&mut s.editor, files, bar);
                }
            },
        )
        .on_drop_files(move |s: &mut State, files: &[PathBuf], _tx: &mut Tx| {
            s.editor.parts.tabs.target = None;
            outside::open_dropped(&mut s.editor, files, bar);
            crate::projects::dropped_on_an_editor(s, files);
        })
        .on_drop_hover(move |s: &mut State, is_over, _tx: &mut Tx| {
            let target = Some(Target { bar, gap: None });
            if is_over {
                s.editor.parts.tabs.target = target;
            } else if s.editor.parts.tabs.target == target {
                s.editor.parts.tabs.target = None;
            }
        });
    let target = Target { bar, gap: None };
    if s.editor.parts.tabs.target != Some(target) {
        return view;
    }
    view.child(
        el().key(SPLIT_KEY)
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(s.look.accent().alpha(TINT))
            .a11y_hidden(),
    )
}

/// The tab at `at` of the `count` ones of a bar, with a line at its side when the tab that is dragged goes there: at the
/// left of the one after the gap, at the right of the last one for the gap after it. In a bar at a side of the text it is
/// over the one, or under the other.
pub fn mark(s: &State, bar: Bar, at: usize, count: usize, tab: El) -> El {
    let target = s
        .editor
        .parts
        .tabs
        .target
        .filter(|target| target.bar == bar);
    let gap = target.and_then(|target| target.gap);
    let (left, right) = match gap {
        Some(gap) if gap == at => (Some(0.), None),
        Some(gap) if gap == count && at + 1 == count => (None, Some(0.)),
        _ => return tab,
    };
    let line = match placement::of(&s.editor).is_aside() {
        true => el().pin(Some(0.), left, Some(0.), right).h(GAP_WIDTH),
        false => el().pin(left, Some(0.), right, Some(0.)).w(GAP_WIDTH),
    };
    let line = line.key(GAP_KEY).fill(s.look.accent()).a11y_hidden();
    tab.child(line)
}

fn aim(s: &mut State, target: Option<Target>, hover: &PayloadHover, tx: &mut Tx) {
    let before = std::mem::replace(&mut s.editor.parts.tabs.target, target);
    // What the pointer left and what it came to hear it in one event, and what one of them says of the view holds for both.
    let is_only_moved = !hover.entered() && !hover.left();
    if is_only_moved && before == target {
        tx.live_only();
    }
}

/// Whether the order is another one with the tab in the gap: beside itself it stays where it is.
fn goes(editor: &Editor, tab: u64, bar: Bar, gap: usize) -> bool {
    let group = editor.parts.splits.layout().group(bar);
    let at = group.and_then(|group| group.tabs().iter().position(|other| *other == tab));
    at.is_none_or(|at| gap != at && gap != at + 1)
}

/// The gap of a bar at a place of the window.
fn gap_at(editor: &Editor, bar: Bar, at: PointerEvent) -> usize {
    let group = editor.parts.splits.layout().group(bar);
    let tabs = group.map(|group| group.tabs()).unwrap_or_default();
    let places = editor.parts.tabs.room.places(tabs);
    match placement::of(editor).is_aside() {
        true => gap_down(&places, at.window_y),
        false => gap_between(&places, at.window_x, at.window_y),
    }
}

/// How many of the tabs that stand one under another have their middle over a place.
fn gap_down(tabs: &[Rect], y: f32) -> usize {
    let is_over = |tab: &&Rect| tab[1] + tab[3] / 2. < y;
    tabs.iter().filter(is_over).count()
}

/// How many of the tabs are before a place: the ones of the rows over it, and in its row the ones whose middle is at its
/// left.
fn gap_between(tabs: &[Rect], x: f32, y: f32) -> usize {
    let is_before = |tab: &&Rect| {
        let [left, top, width, height] = **tab;
        top + height <= y || (top <= y && left + width / 2. < x)
    };
    tabs.iter().filter(is_before).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ED-11: a tab goes before the one whose left half it is dropped on, and after the one whose right half it is.
    #[test]
    fn e25_the_gap_is_at_the_nearer_side_of_a_tab() {
        let tabs = [
            [10., 0., 100., 32.],
            [110., 0., 50., 32.],
            [160., 0., 80., 32.],
        ];
        for (x, gap) in [(0., 0), (59., 0), (61., 1), (134., 1), (136., 2), (900., 3)] {
            assert_eq!(gap_between(&tabs, x, 16.), gap, "{x}");
        }
        assert_eq!(gap_between(&[], 50., 16.), 0);
    }

    /// ED-11, ED-14: one under another, a tab goes over the one whose upper half it is dropped on.
    #[test]
    fn e53_ed14_the_gap_of_a_column_is_over_or_under_a_tab() {
        let tabs = [[0., 10., 180., 32.], [0., 42., 180., 32.]];
        for (y, gap) in [(0., 0), (25., 0), (27., 1), (57., 1), (59., 2), (900., 2)] {
            assert_eq!(gap_down(&tabs, y), gap, "{y}");
        }
    }

    /// ED-01, ED-11: with several rows the row under the pointer counts.
    #[test]
    fn e25_the_gap_is_in_the_row_of_the_pointer() {
        let tabs = [
            [10., 0., 100., 32.],
            [110., 0., 100., 32.],
            [10., 32., 100., 32.],
            [110., 32., 100., 32.],
        ];
        for (x, y, gap) in [
            (20., 10., 0),
            (900., 31., 2),
            (20., 32., 2),
            (90., 40., 3),
            (900., 40., 4),
        ] {
            assert_eq!(gap_between(&tabs, x, y), gap, "{x} {y}");
        }
    }
}

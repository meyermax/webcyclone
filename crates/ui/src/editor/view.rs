//! What the central island shows (RU-5, UI-16, docs/decisions/0142, 0158, 0175): the bar of the tabs ([`super::bar`]), the
//! bar of a document whose file needs a word of the person, the bars of the parts of the editor, and the text of the tab
//! in front ([`super::body`]).

use rune::{Cx, El, TextStyle, Tx, TxHandler, col, row, text};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;

#[cfg(test)]
pub use super::bar::{close_key, tab_icon_key, tab_key};
#[cfg(test)]
pub(super) use super::body::{GAP_AFTER_NUMBERS, GUTTER_LEFT, STRIP_GAP};
pub use super::body::{PAD_X, PAD_Y, scroll_key, text_key};
use super::{
    Conflict, Editor, Tab, bar, beside, body, markdown, on_disk, parts,
    splits::{self, layout::Group},
    tabs::{
        self,
        placement::{self, Placement},
    },
};
use crate::{
    look,
    surface::{self, Face},
    window::State,
};

/// The content of the central island.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let height = cx.window_size().1;
    let cx = &*cx;
    splits::view::view(s, &|group, key| {
        tabs::drag::split(s, group.id, group_of(s, cx, group, key, height))
    })
}

/// A group of tabs: its bar and what is in front of it. The window of the system is `height` high.
fn group_of(s: &State, cx: &Cx<State>, group: &Group, key: String, height: f32) -> El {
    let look = &s.look;
    let editor = &s.editor;
    let mut views = editor.views.iter();
    if let Some(front) = views.find(|tab| Some(tab.id) == group.front()) {
        let content = super::views::content(s, front, height);
        let content = content.grow(1.).min_h(0.).clip_y();
        return beside_the_tabs(s, group, key, |place| place.child(content));
    }
    let Some(front) = group.front().and_then(|front| editor.tab(front)) else {
        // Nothing is open: the ground of the bar of the tabs, without a word, as in `main`.
        return col()
            .key(key)
            .role("group")
            .label(t!("editor.empty").into_owned())
            .w_full()
            .h_full()
            .fill(look.color(ColorRole::TabBarBackground))
            .children(super::background::view(s));
    };
    beside_the_tabs(s, group, key, |place| {
        place
            .children(question(s, editor, front))
            .children(super::go_to_line::view(s, front))
            .children(parts::bars(s, front))
            .child(markdown::view::around(
                s,
                cx,
                front,
                beside::view::around(s, front, body::view(s, front)),
            ))
            .children(parts::footers(s, front))
    })
}

/// What a group shows, and the bar of its tabs at the side where the person wants it (ED-14).
fn beside_the_tabs(s: &State, group: &Group, key: String, content: impl FnOnce(El) -> El) -> El {
    let whole = |place: El| place.key(key).w_full().h_full();
    let rest = || col().grow(1.).min_w(0.).h_full();
    let tabs = tabs_of(s, group);
    match placement::of(&s.editor) {
        Placement::Top | Placement::Hidden => content(whole(col()).children(tabs)),
        Placement::Bottom => content(whole(col())).children(tabs),
        Placement::Left => whole(row()).children(tabs).child(content(rest())),
        Placement::Right => whole(row()).child(content(rest())).children(tabs),
    }
}

/// Whether there are bars of tabs: not when only the text is wanted (U58) or the person wants no bar (ED-14).
pub(super) fn has_tabs(s: &State) -> bool {
    !s.view_modes.is_quiet() && placement::of(&s.editor) != Placement::Hidden
}

fn tabs_of(s: &State, group: &Group) -> Option<El> {
    has_tabs(s).then(|| bar::view(s, group.id, group.tabs(), group.front()))
}

/// The bar of the tab in front when its file needs a word: the question before it closes, a conflict with the disk, a
/// file that is gone or cannot be written.
fn question(s: &State, editor: &Editor, tab: &Tab) -> Option<El> {
    let look = &s.look;
    let (message, buttons): (String, Vec<El>) = if editor.closing == Some(tab.id) {
        let message = format!(
            "{} {}",
            t!("editor.question.title", name = tab.title()),
            t!("editor.question.text")
        );
        let buttons = vec![
            button(
                s,
                "editor-save-and-close",
                t!("editor.question.save").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, Some(true));
                },
            ),
            button(
                s,
                "editor-discard",
                t!("editor.question.discard").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, Some(false));
                },
            ),
            button(
                s,
                "editor-keep-open",
                t!("editor.question.cancel").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, None);
                },
            ),
        ];
        (message, buttons)
    } else {
        match &tab.conflict {
            Some(Conflict::Changed(_)) => (
                t!("editor.bar.conflict").into_owned(),
                vec![
                    keep_button(s, tab.id),
                    button(s, "editor-reload", t!("editor.bar.reload").into_owned(), {
                        let id = tab.id;
                        move |s, _| {
                            splits::view::enter_tab(&mut s.editor, id);
                            super::reload(&mut s.editor, id);
                        }
                    }),
                    difference_button(s, tab.id),
                ],
            ),
            Some(Conflict::NotText { reason }) => (
                t!("editor.bar.not_text", reason = reason).into_owned(),
                vec![keep_button(s, tab.id)],
            ),
            None if tab.is_deleted() => (t!("editor.bar.deleted").into_owned(), Vec::new()),
            None => {
                let reason = tab.unwritten.as_ref()?;
                (
                    t!("editor.bar.unwritten", reason = reason).into_owned(),
                    Vec::new(),
                )
            }
        }
    };
    let mut row = row()
        .key("editor-bar")
        .role("alert")
        .w_full()
        .px(look::PADDING + 4.)
        .py(6.)
        .gap(8.)
        .center_y()
        .fill(look.color(ColorRole::MutedBackground))
        .child(
            text(message)
                .font(TextStyle::new(look::ROW_HEIGHT / 2. + 1., 400.))
                .color(look.text())
                .grow(1.)
                .shrink(),
        );
    for button in buttons {
        row = row.child(button);
    }
    Some(row)
}

fn keep_button(s: &State, id: u64) -> El {
    button(
        s,
        "editor-keep",
        t!("editor.bar.keep").into_owned(),
        move |s, _| {
            splits::view::enter_tab(&mut s.editor, id);
            super::keep_changes(&mut s.editor, id);
        },
    )
}

/// Show Difference (U48).
fn difference_button(s: &State, id: u64) -> El {
    let label = t!("editor.autosave.show_difference").into_owned();
    button(s, "editor-difference", label, move |s, _| {
        splits::view::enter_tab(&mut s.editor, id);
        if let (Err(error), Some(project)) = (on_disk::show_difference(s, id), &s.project) {
            project.messages.command_failed(error);
        }
    })
}

fn button(
    s: &State,
    key: &'static str,
    label: String,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let pressed = TxHandler::new(press);
    surface::small(surface::button(key, label, Face::Plain, &s.look, pressed)).focusable(false)
}

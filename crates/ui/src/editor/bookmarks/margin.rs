//! The marks of the bookmarks before the text (N39, NV-92, NV-93): one stands in the place of the number of its line, so
//! the text does not move when it comes. A bookmark with a sign shows the sign. A press takes the bookmark off, as the
//! command does.

use std::{collections::BTreeMap, rc::Rc};

use rune::{Cursor, El, TextStyle, Tx, el, text};
use webcyclone_view_api::Look;

use super::{model::Bookmark, tooltip_of};
use crate::{
    editor::{Tab, code_view::rows::Rows, view::PAD_Y, words},
    icons::{self, Tone},
    window::State,
};

/// The size of a mark, of its picture and of the letter in it.
const SIZE: f32 = 16.;
const PICTURE: f32 = 14.;
const LETTER: TextStyle = TextStyle::new(11., 700.);

/// The bookmarks of a tab by their lines.
pub type ByLine = Rc<BTreeMap<usize, Bookmark>>;

pub fn mark_key(line: usize) -> String {
    format!("bookmark-mark-{}", line + 1)
}

pub(in crate::editor) fn of(s: &State, tab: &Tab) -> ByLine {
    let Some(project) = &s.project else {
        return ByLine::default();
    };
    let bookmarks = project.bookmarks.bookmarks.lock();
    let there = bookmarks.in_file(&tab.name).into_iter();
    let there = there.map(|bookmark| (bookmark.line as usize, bookmark.clone()));
    // The file may have become shorter while nobody looked.
    Rc::new(there.filter(|(line, _)| *line < tab.lines).collect())
}

/// Where the marks go: the right edge of the numbers, the height of a line and of the viewport.
pub(in crate::editor) struct Numbers {
    pub right: f32,
    pub line: f32,
    pub height: f32,
}

/// The marks of the lines in sight.
pub(in crate::editor) fn view(
    bookmarks: &ByLine,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    numbers: &Numbers,
) -> Vec<El> {
    if bookmarks.is_empty() {
        return Vec::new();
    }
    let line = numbers.line;
    let in_sight = words::rows_in_sight(tab, rows, line, numbers.height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let there = bookmarks.range(first..=last);
    let there = there.filter(|(line, _)| !rows.is_hidden(**line));
    let marks = there.map(|(at, bookmark)| {
        let top = PAD_Y + rows.of(*at) as f32 * line + (line - SIZE) / 2.;
        let name = tooltip_of(bookmark);
        let (path, own) = (bookmark.path.clone(), bookmark.line);
        let color = Tone::Yellow.color(look.dark);
        let shown = match bookmark.sign {
            Some(sign) => el()
                .size(SIZE, SIZE)
                .center()
                .radius(3.)
                .fill(color.alpha(0.3))
                .child(text(sign.to_string()).font(LETTER).color(look.text())),
            None => icons::bookmark().element(look.dark, PICTURE, Some(color)),
        };
        el().key(mark_key(*at))
            .pin(Some((numbers.right - SIZE).max(0.)), Some(top), None, None)
            .size(SIZE, SIZE)
            .center()
            .role("button")
            .label(name.clone())
            .help(name)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                if let Some(project) = &s.project {
                    let mut bookmarks = project.bookmarks.bookmarks.lock();
                    if let Some(id) = bookmarks.at(&path, own).map(|bookmark| bookmark.id) {
                        bookmarks.remove(id);
                    }
                }
            })
            .child(shown.a11y_hidden())
    });
    marks.collect()
}

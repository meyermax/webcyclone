//! Go to Line (NAV-7): a field above the text for `line` or `line:column`, counted from 1. The column is a grapheme
//! cluster, as a person counts letters. Enter puts the caret there, Escape closes the bar.

use rune::{El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, row, text, text_input};
use rust_i18n::t;
use webcyclone_view_api::UI_TEXT_SIZE;

use super::{Editor, Tab, flash, sight};
use crate::{look, window::State};

/// The keys of the bar and of its field.
pub const BAR: &str = "go-to-line";
pub const FIELD: &str = "go-to-line-field";

/// The bar over the text of a tab.
pub struct GoToLine {
    tab: u64,
    pub field: TextEdit,
}

/// Where `line[:column]` is in a text, if it is a place; past the end is the end.
pub fn place(text: &str, wanted: &str) -> Option<usize> {
    let mut parts = wanted.trim().splitn(2, [':', ',']);
    let line: usize = parts.next()?.trim().parse().ok()?;
    let column: usize = match parts.next() {
        Some(column) => column.trim().parse().ok()?,
        None => 1,
    };
    let start = match line.max(1) - 1 {
        0 => 0,
        breaks => {
            let mut starts = text.match_indices('\n').map(|(at, _)| at + 1);
            // The last line when there are fewer.
            let last = text.rfind('\n').map_or(0, |at| at + 1);
            starts.nth(breaks - 1).unwrap_or(last)
        }
    };
    let line = text[start..].split('\n').next().unwrap_or_default();
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut clusters = rune::text::segmenter::grapheme_indices(line);
    let inside = clusters.nth(column.max(1) - 1).map(|(at, _)| at);
    Some(start + inside.unwrap_or(line.len()))
}

/// The line and the column of an offset, as the field shows them.
fn shown(tab: &Tab) -> String {
    let caret = tab.edit.focus.min(tab.snapshot.len());
    let before = &tab.snapshot[..caret];
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let column = rune::text::segmenter::graphemes(&before[start..]).count();
    format!("{}:{}", tab.caret_line + 1, column + 1)
}

/// Opens the bar over the text in front with the place of the caret in the field, selected: what is typed replaces it.
/// Whether there is a document.
pub fn open(editor: &mut Editor) -> bool {
    super::follow_the_front(editor);
    let Some(tab) = editor.front_mut() else {
        return false;
    };
    tab.edit.focused = false;
    let mut field = TextEdit::new(shown(tab));
    field.set_selection(0, field.text.len());
    field.focused = true;
    let tab = tab.id;
    editor.go_to_line = Some(GoToLine { tab, field });
    true
}

/// Closes the bar; the focus goes back to the text. Whether it was open.
pub fn close(editor: &mut Editor) -> bool {
    let was_open = editor.go_to_line.take().is_some();
    if was_open {
        super::take_focus(editor);
    }
    was_open
}

/// Enter: the caret goes to the place, which is a jump however close (NAV-7). What is no place stays in the field.
fn go(editor: &mut Editor) {
    let Some(bar) = &editor.go_to_line else {
        return;
    };
    let (id, wanted) = (bar.tab, bar.field.text.clone());
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let Some(at) = place(&tab.edit.text, &wanted) else {
        return;
    };
    tab.edit.set_caret(at);
    editor.history.borrow_mut().mark_jump();
    flash::start(editor, id, at);
    sight::want(editor, id);
    editor.touched();
    close(editor);
}

fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    // With a modifier it is another key, such as Alt+Enter: it goes nowhere.
    if event.mods != Mods::NONE {
        return false;
    }
    match event.key {
        Key::Enter => go(editor),
        Key::Escape => {
            close(editor);
        }
        _ => return false,
    }
    true
}

/// The bar over the text of a tab, when it is open.
pub fn view(s: &State, tab: &Tab) -> Option<El> {
    let bar = s.editor.go_to_line.as_ref()?;
    if bar.tab != tab.id {
        return None;
    }
    let look = &s.look;
    let title = t!("editor.go_to_line.title").into_owned();
    let field = text_input(&bar.field, TextStyle::new(UI_TEXT_SIZE, 420.))
        .key(FIELD)
        .label(title.clone())
        .single_line()
        .placeholder(t!("editor.go_to_line.placeholder"), look.muted())
        .caret_color(look.accent())
        .color(look.text())
        .grow(1.)
        .autofocus()
        .on_edit_opt(|s: &mut State| s.editor.go_to_line.as_mut().map(|bar| &mut bar.field))
        .on_input_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| key(&mut s.editor, event));
    let bar = row()
        .key(BAR)
        .role("group")
        .label(title.clone())
        .w_full()
        .px(look::PADDING + 4.)
        .py(4.)
        .gap(8.)
        .center_y()
        .fill(look.popup())
        .child(
            text(title)
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.muted())
                .a11y_hidden(),
        )
        .child(
            row()
                .w(160.)
                .h(24.)
                .px(8.)
                .center_y()
                .radius(6.)
                .border(1., look.accent().alpha(0.7))
                .child(field),
        );
    Some(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NAV-7, ED-7 (`main`: `nav7_a_place_is_a_line_and_a_column`): a line and a column of grapheme clusters, both
    /// from 1; past the end is the end.
    #[test]
    fn rs1_nav7_a_place_is_a_line_and_a_column() {
        let text = "one\nдва 👩‍👩‍👧x\nthree";
        let at = |wanted| place(text, wanted);
        assert_eq!(at("2"), Some(4));
        let x = text.find('x').unwrap();
        assert_eq!(at("2:6"), Some(x));
        assert_eq!(at(" 2 , 6 "), Some(x));
        assert_eq!(at("9"), text.find("three"));
        assert_eq!(at("1:99"), Some(3));
        assert_eq!(at("0"), Some(0));
        assert_eq!(at("x"), None);
        assert_eq!(at(""), None);
        // The break of a line is not a column of it, with both kinds of breaks.
        assert_eq!(place("ab\r\ncd", "1:9"), Some(2));
        assert_eq!(place("", "3:4"), Some(0));
    }
}

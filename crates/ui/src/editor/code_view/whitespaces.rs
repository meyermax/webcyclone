//! The blanks of the lines (E39, ED-103, docs/decisions/0180): a dot for a space and an arrow for a tab, before the text of a
//! line, in it, after it and in what is selected, each as the settings say. They are drawn behind the text, a row at a
//! time and only the rows in sight, so a text of any length costs the same.

use std::{ops::Range, rc::Rc};

use rune::{El, GrowthSpec, TextStyle, col, el, text};
use webcyclone_core::SettingsStore;
use webcyclone_view_api::Look;

use super::{
    place::cells,
    rows::Rows,
    settings::{self, is_on},
};
use crate::{
    editor::{
        Tab,
        view::{PAD_X, PAD_Y},
    },
    window::State,
};

pub const WHITESPACES: &str = "editor.show-whitespaces";
pub const LEADING: &str = "editor.whitespaces-leading";
pub const INNER: &str = "editor.whitespaces-inner";
pub const TRAILING: &str = "editor.whitespaces-trailing";
pub const SELECTED: &str = "editor.whitespaces-selected";
pub const TOGGLE: &str = "editor.toggle-whitespaces";

const SPACE: char = '·';
const TAB: char = '→';
/// How many bytes of a line are looked at: more are not in any window at once.
const LONGEST: usize = 2_000;
/// How much of the muted color they have.
const SHARE: f32 = 0.6;

/// The key of the blanks of a row.
pub fn blanks_key(row: usize) -> String {
    format!("blanks-{row}")
}

/// Which of the blanks are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub leading: bool,
    pub inner: bool,
    pub trailing: bool,
    pub selected: bool,
}

impl Shown {
    /// `None` when the blanks are not drawn at all.
    pub fn of(settings: &SettingsStore) -> Option<Self> {
        is_on(settings, WHITESPACES).then(|| Self {
            leading: is_on(settings, LEADING),
            inner: is_on(settings, INNER),
            trailing: is_on(settings, TRAILING),
            selected: is_on(settings, SELECTED),
        })
    }
}

/// Signs that stand together, and the bytes of the line before them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    before: usize,
    signs: String,
}

/// The signs of a line: one piece while every letter is as wide as a cell, else one for the blanks that stand together.
/// `selected`: the parts of the line that are.
fn pieces(line: &str, tab_size: usize, shown: Shown, selected: &[Range<usize>]) -> Vec<Piece> {
    let is_blank = |c: char| c == ' ' || c == '\t';
    let leading = line.len() - line.trim_start_matches(is_blank).len();
    let trailing = line.trim_end_matches(is_blank).len();
    let is_wanted = |at: usize| {
        let by_place = match at {
            at if at < leading => shown.leading,
            at if at >= trailing => shown.trailing,
            _ => shown.inner,
        };
        by_place || shown.selected && selected.iter().any(|range| range.contains(&at))
    };
    let is_even = line.is_ascii();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut signs = String::new();
    let (mut column, mut before) = (0, 0);
    let mut has_signs = false;
    let mut close = |signs: &mut String, has_signs: &mut bool, before: usize| {
        let signs = std::mem::take(signs);
        if std::mem::take(has_signs) {
            pieces.push(Piece { before, signs });
        }
    };
    for (at, character) in line.char_indices() {
        let width = match character {
            '\t' => tab_size - column % tab_size,
            _ => 1,
        };
        column += width;
        if !is_blank(character) && !is_even {
            close(&mut signs, &mut has_signs, before);
            before = at + character.len_utf8();
            continue;
        }
        let is_sign = is_blank(character) && is_wanted(at);
        has_signs |= is_sign;
        signs.push(match (is_sign, character) {
            (true, '\t') => TAB,
            (true, _) => SPACE,
            (false, _) => ' ',
        });
        signs.extend(std::iter::repeat_n(' ', width - 1));
    }
    close(&mut signs, &mut has_signs, before);
    for piece in &mut pieces {
        piece.signs.truncate(piece.signs.trim_end().len());
    }
    pieces
}

/// The signs of a line that are in one of its rows, each with what stands before it there. `row`: the cells of the line
/// that the row has.
fn in_a_row(
    line: &str,
    tab_size: usize,
    pieces: impl Iterator<Item = Piece>,
    row: &Range<usize>,
) -> Vec<(String, String)> {
    let cells_of_the_line = cells(line, tab_size);
    let in_the_row = pieces.filter_map(|piece| {
        // A sign is as wide as a cell of a blank, so it is one byte of the cells.
        let start = cells(&line[..piece.before], tab_size).len();
        let skipped = row.start.saturating_sub(start);
        let first = start + skipped;
        let taken = row.end.saturating_sub(first);
        let signs: String = piece.signs.chars().skip(skipped).take(taken).collect();
        let before = cells_of_the_line.get(row.start..first)?;
        let is_there = !signs.trim_end().is_empty();
        is_there.then(|| (before.to_owned(), signs.trim_end().to_owned()))
    });
    in_the_row.collect()
}

/// The part of a row's line before a fold or an inlay hint: what is behind it is not where its bytes say.
fn drawn_part(tab: &Tab, line: usize) -> Range<usize> {
    let content = &*tab.snapshot;
    let start = tab.start_of(line);
    let rest = &content.as_bytes()[start..];
    let end = rest.iter().take(LONGEST).position(|&byte| byte == b'\n');
    let mut end = start + end.unwrap_or(rest.len().min(LONGEST));
    let folds = tab.parts.code_view.folding.folds().seen();
    let at = folds.partition_point(|fold| fold.region.first < line);
    if let Some(fold) = folds.get(at).filter(|fold| fold.region.first == line) {
        end = end.min(fold.region.hidden.start);
    }
    let rooms = tab.parts.code_view.folding.rooms();
    let at = rooms.partition_point(|(at, _)| *at < start);
    if let Some((room, _)) = rooms.get(at) {
        end = end.min(*room);
    }
    while !content.is_char_boundary(end) {
        end -= 1;
    }
    start..end.max(start)
}

/// Does the command of the blanks; `false`: it is another one.
pub fn run(s: &mut State, command: &str) -> bool {
    if command != TOGGLE {
        return false;
    }
    settings::toggle(s, WHITESPACES);
    true
}

/// The signs of the rows in sight, behind the text: `left` is where the field of the text begins.
pub(in crate::editor) fn view(
    shown: Shown,
    tab: &Tab,
    rows: &Rc<Rows>,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> El {
    let (id, count, line) = (tab.id, rows.count(), style.line_px());
    let rows = rows.clone();
    let color = look.muted().alpha(SHARE);
    let digit = rune::text::advance("0", style);
    col()
        .key(format!("editor-blanks-{id}"))
        .pin(Some(left + PAD_X), Some(0.), None, None)
        .w(1.)
        .py(PAD_Y)
        .a11y_hidden()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            |_: &State, at| blanks_key(at).into(),
            move |s: &State, at| {
                let row = el().h(line).w(1.);
                let (of, part) = rows.line_at(at);
                let Some(tab) = s.editor.tab(id) else {
                    return row;
                };
                let at = drawn_part(tab, of);
                let words = &tab.snapshot[at.clone()];
                let tab_size = tab.indentation.size.max(1) as usize;
                let selected = selected_in(tab, &at);
                let pieces = pieces(words, tab_size, shown, &selected).into_iter();
                if rows.height_of(of) > 1 {
                    let (part, first) = tab.part_of(words, part);
                    let signs = in_a_row(words, tab_size, pieces, &part);
                    return row.children(signs.into_iter().map(|(before, signs)| {
                        let left = first + rune::text::advance(&before, style);
                        let signs = text(signs).font(style).color(color).nowrap();
                        el().pin(Some(left), Some(0.), None, None).child(signs)
                    }));
                }
                row.children(pieces.map(|piece| {
                    let before = &words[..piece.before];
                    let left = match before.is_ascii() && !before.contains('\t') {
                        true => before.len() as f32 * digit,
                        false => rune::text::advance(&cells(before, tab_size), style),
                    };
                    let signs = text(piece.signs).font(style).color(color).nowrap();
                    el().pin(Some(left), Some(0.), None, None).child(signs)
                }))
            },
        )
        .virtual_rows_append_only()
        .virtual_rows_prefix_version(0_u8)
        .virtual_rows_version(count)
}

/// The parts of a line that are selected, from the start of the line.
fn selected_in(tab: &Tab, line: &Range<usize>) -> Vec<Range<usize>> {
    let main = tab.edit.anchor.min(tab.edit.focus)..tab.edit.anchor.max(tab.edit.focus);
    let others = tab.edit.secondary_carets();
    let others = others.map(|(anchor, focus, _)| anchor.min(focus)..anchor.max(focus));
    let parts = std::iter::once(main).chain(others);
    let parts = parts.map(|range| range.start.max(line.start)..range.end.min(line.end));
    let parts = parts.filter(|range| range.start < range.end);
    parts
        .map(|range| range.start - line.start..range.end - line.start)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;

    const ALL: Shown = Shown {
        leading: true,
        inner: true,
        trailing: true,
        selected: true,
    };
    const NONE: Shown = Shown {
        leading: false,
        inner: false,
        trailing: false,
        selected: false,
    };

    fn signs(line: &str, shown: Shown, selected: &[Range<usize>]) -> Vec<(usize, String)> {
        let pieces = pieces(line, 4, shown, selected).into_iter();
        pieces.map(|piece| (piece.before, piece.signs)).collect()
    }

    /// E39, ED-103: a dot in the cell of each space, an arrow where a tab begins, each at its place in the line.
    #[test]
    fn e39_ed103_each_blank_has_its_sign() {
        let line = "  a b\t c  ";
        let of = |signs_: &str| vec![(0, signs_.to_owned())];
        assert_eq!(signs(line, ALL, &[]), of("·· · →  · ··"));
        let only = |part: Shown| signs(line, part, &[]);
        assert_eq!(
            only(Shown {
                leading: true,
                ..NONE
            }),
            of("··")
        );
        assert_eq!(
            only(Shown {
                inner: true,
                ..NONE
            }),
            of("   · →  ·")
        );
        assert_eq!(
            only(Shown {
                trailing: true,
                ..NONE
            }),
            of("          ··")
        );
        assert_eq!(only(NONE), []);
        assert_eq!(signs("   ", ALL, &[]), of("···"), "a line of blanks");
        assert_eq!(signs("", ALL, &[]), []);
    }

    /// E39: what is selected has its signs also where the others have none.
    #[test]
    fn e39_the_blanks_of_the_selection() {
        let selected = Shown {
            selected: true,
            ..NONE
        };
        assert_eq!(
            signs("a b c d", selected, slice::from_ref(&(2..5))),
            [(0, "   ·".to_owned())]
        );
        assert_eq!(signs("a b c d", selected, &[]), []);
        assert_eq!(signs("a b c d", NONE, slice::from_ref(&(0..7))), []);
    }

    /// E39: letters that may be wider than a cell are not counted by cells: the signs after them say what is before them.
    #[test]
    fn e39_the_signs_after_wide_letters() {
        let expected = [(0, "·".to_owned()), (4, "··".to_owned())];
        assert_eq!(signs(" 漢  b", ALL, &[]), expected);
    }
}

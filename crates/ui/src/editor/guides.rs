//! The guides of the indentation (RS-12, docs/decisions/0173): a thin line down the code at each level a line is indented
//! by, as in `main`, where gpui-kit drew them. Only the lines in sight are read: the start of a line is counted from the
//! line looked at last, so a scroll of a long text costs the lines it passes.

use std::{cell::Cell, rc::Rc};

use rune::{El, GrowthSpec, col, el};
use webcyclone_view_api::Look;

use super::{
    Tab,
    code_view::rows::Rows,
    view::{PAD_X, PAD_Y},
};
use crate::window::State;

/// How much of the color of a border a guide has.
const SHARE: f32 = 0.85;
/// How far up an empty line looks for the line whose guides go on through it.
const EMPTY_LINES: usize = 100;

/// The start of a line of the text of a tab, and the number of that line: the one looked at last.
#[derive(Default)]
pub struct Near(Cell<(usize, usize)>);

impl Near {
    /// The text is another one: counts from the line of the caret now, which starts at or before `caret`.
    pub(super) fn text_changed(&self, text: &str, caret: usize, line: usize) {
        let before = &text.as_bytes()[..caret.min(text.len())];
        self.0.set((after_the_line_feed(before), line));
    }

    /// A place whose line is known: counts from there when it is nearer to `line` than the line looked at last. What a
    /// fold hides is not gone through then.
    pub(super) fn known(&self, text: &str, at: usize, of: usize, line: usize) {
        if of.abs_diff(line) < self.0.get().1.abs_diff(line) {
            self.text_changed(text, at, of);
        }
    }

    /// Where the line `line` starts; the start of the last one when there are fewer.
    pub(super) fn start_of(&self, text: &str, line: usize) -> usize {
        let bytes = text.as_bytes();
        let (mut start, mut at) = self.0.get();
        while at > line {
            start = after_the_line_feed(&bytes[..start.saturating_sub(1)]);
            at -= 1;
        }
        while at < line {
            let Some(end) = bytes[start..].iter().position(|&byte| byte == b'\n') else {
                break;
            };
            start += end + 1;
            at += 1;
        }
        self.0.set((start, at));
        start
    }

    /// How many columns the line `line` is indented by; an empty line as the line before it.
    fn indentation(&self, text: &str, line: usize, tab_size: usize) -> usize {
        for line in (line.saturating_sub(EMPTY_LINES)..=line).rev() {
            let start = self.start_of(text, line);
            let rest = &text.as_bytes()[start..];
            if !rest.is_empty() && rest[0] != b'\n' {
                return columns(rest, tab_size);
            }
        }
        0
    }
}

/// The start of the line that `before` ends in.
fn after_the_line_feed(before: &[u8]) -> usize {
    let feed = before.iter().rposition(|&byte| byte == b'\n');
    feed.map_or(0, |at| at + 1)
}

/// The columns of the blanks a line begins with: a tab goes to the next stop.
fn columns(line: &[u8], tab_size: usize) -> usize {
    let mut count = 0;
    for byte in line {
        match byte {
            b' ' => count += 1,
            b'\t' => count += tab_size - count % tab_size,
            _ => break,
        }
    }
    count
}

/// The columns the guides of a line stand at.
fn levels(indentation: usize, tab_size: usize) -> impl Iterator<Item = usize> {
    (0..indentation).step_by(tab_size)
}

/// The key of a guide: the line, from zero, and its column.
pub fn guide_key(line: usize, column: usize) -> String {
    format!("guide-{line}-{column}")
}

/// The guides of a tab, behind its text: `left` is where the field of the text begins, `digit` how wide a column is.
pub(super) fn view(
    tab: &Tab,
    rows: &Rc<Rows>,
    look: &Look,
    left: f32,
    digit: f32,
    line: f32,
) -> El {
    let id = tab.id;
    let count = rows.count();
    let rows = rows.clone();
    let color = look.border().alpha(SHARE);
    col()
        .key(format!("editor-guides-{id}"))
        .pin(Some(left + PAD_X), Some(0.), None, None)
        .w(1.)
        .py(PAD_Y)
        .a11y_hidden()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            |_: &State, at| format!("guides-{at}").into(),
            move |s: &State, at| {
                let row = el().h(line).w(1.);
                let Some(tab) = s.editor.tab(id) else {
                    return row;
                };
                let (at, _) = rows.line_at(at);
                tab.start_of(at);
                let tab_size = tab.indentation.size.max(1) as usize;
                let indentation = tab.near.indentation(&tab.snapshot, at, tab_size);
                let guides = levels(indentation, tab_size).map(|column| {
                    el().key(guide_key(at, column))
                        .pin(Some(column as f32 * digit), Some(0.), None, Some(0.))
                        .w(1.)
                        .fill(color)
                });
                row.children(guides)
            },
        )
        .virtual_rows_append_only()
        .virtual_rows_prefix_version(0_u8)
        .virtual_rows_version(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a {\n    b {\n        c\n\n    }\n\td\n}\n";

    /// RS-12: a line has a guide at each level it is indented by, an empty line the ones of the line before it, whatever
    /// line was looked at before.
    #[test]
    fn rs12_a_line_has_a_guide_at_each_level_of_its_indentation() {
        let expected: [&[usize]; 8] = [&[], &[0], &[0, 4], &[0, 4], &[0], &[0], &[], &[]];
        let near = Near::default();
        let of = |line: usize| levels(near.indentation(TEXT, line, 4), 4).collect::<Vec<_>>();
        for (line, columns) in expected.iter().enumerate() {
            assert_eq!(of(line), *columns, "down, line {line}");
        }
        for (line, columns) in expected.iter().enumerate().rev() {
            assert_eq!(of(line), *columns, "up, line {line}");
        }
    }

    /// RS-12: after an edit the lines are counted from the line of the caret in the new text.
    #[test]
    fn rs12_the_guides_count_from_the_caret_after_an_edit() {
        let near = Near::default();
        assert_eq!(near.indentation(TEXT, 4, 4), 4);
        let edited = format!("// one more line\n{TEXT}");
        let caret = edited.find("c\n").unwrap();
        near.text_changed(&edited, caret, 3);
        assert_eq!(near.indentation(&edited, 3, 4), 8);
        assert_eq!(near.indentation(&edited, 1, 4), 0);
        assert_eq!(near.indentation(&edited, 5, 4), 4);
    }
}

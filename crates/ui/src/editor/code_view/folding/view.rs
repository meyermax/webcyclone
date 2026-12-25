//! How the folds are drawn (E35, ED-79, ED-80, docs/decisions/0180): an arrow beside the first line of what folds, a ground
//! under a placeholder that unfolds it when it is pressed, and what it hides while the pointer is over it. Only the rows
//! in sight have them, as the words do (`words`), so a file with thousands of regions costs what one with a few does.

use std::{f32::consts::PI, ops::Range, time::Duration};

use rune::{Align, Cursor, El, Side, TextStyle, Tx, el, text};
use rust_i18n::t;
use webcyclone_core::SettingsStore;
use webcyclone_view_api::UI_TEXT_SIZE;

use super::{AtFirst, Command};
use crate::{
    color_schemes,
    editor::{
        Tab,
        code_view::{
            rows::Rows,
            settings::{choice, is_on},
        },
        view::{PAD_X, PAD_Y, scroll_key},
        words,
    },
    icons, surface,
    window::State,
};

/// Whether the arrows of what is not folded are there always or while the pointer is over the margin.
pub const ARROWS: &str = "editor.folding-arrows";
pub const ALWAYS: &str = "always";
pub const ON_HOVER: &str = "on-hover";
/// Whether the last line of what folds has an arrow too.
pub const BOTTOM_ARROWS: &str = "editor.folding-bottom-arrows";
/// What is folded when a file opens.
pub const IMPORTS: &str = "editor.fold-imports";
pub const HEADER: &str = "editor.fold-file-header";
pub const DOCUMENTATION: &str = "editor.fold-documentation";
pub const FUNCTIONS: &str = "editor.fold-method-bodies";
pub const CUSTOMS: &str = "editor.fold-custom-regions";

/// How wide the place of the arrows is, between the numbers and the text.
pub const LANE: f32 = 14.;
const ARROW: f32 = 12.;
/// How much of the color of the text lies under a placeholder.
const GROUND: f32 = 0.1;
/// The lines of the hidden text that the popup shows, and how wide it is at most.
const LINES: usize = 30;
const WIDTH: f32 = 720.;
/// How long the pointer rests on a placeholder before its text is shown.
const REST: Duration = Duration::from_millis(300);

/// The popup with the text of a placeholder.
pub const PEEK: &str = "editor-text-folded";

/// The key of the arrow of what folds from a line, from zero, and of the one at its last line.
pub fn arrow_key(line: usize) -> String {
    format!("fold-arrow-{line}")
}

pub fn bottom_arrow_key(line: usize) -> String {
    format!("fold-bottom-arrow-{line}")
}

/// The key of a placeholder by the place where the hidden text begins.
pub fn placeholder_key(at: usize) -> String {
    format!("folded-{at}")
}

/// What the person wants folded when a file opens.
pub fn at_first(settings: &SettingsStore) -> AtFirst {
    AtFirst {
        imports: is_on(settings, IMPORTS),
        header: is_on(settings, HEADER),
        documentation: is_on(settings, DOCUMENTATION),
        functions: is_on(settings, FUNCTIONS),
        customs: is_on(settings, CUSTOMS),
    }
}

/// The arrows of the rows in sight, over the margin of a tab, from `left`.
pub(in crate::editor) fn arrows(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    left: f32,
    line: f32,
) -> Vec<El> {
    let folding = &tab.parts.code_view.folding;
    let Some(link) = s
        .editor
        .link
        .as_ref()
        .filter(|_| !folding.regions.is_empty())
    else {
        return Vec::new();
    };
    let always = choice(&link.settings, ARROWS) == ALWAYS;
    let is_dark = color_schemes::on_code(&s.look).dark;
    let id = tab.id;
    let in_sight = words::rows_in_sight(tab, rows, line, s.editor.height.points_of(tab.id));
    let arrow = |key: String, row: usize, of: usize, folded: bool, at_the_end: bool| {
        let label = match folded {
            true => t!("editor.code_view.unfold_line", line = of + 1),
            false => t!("editor.code_view.fold_line", line = of + 1),
        };
        let picture = icons::chevron(!folded).element(is_dark, ARROW, None);
        let picture = match at_the_end {
            true => picture.rotate(PI),
            false => picture,
        };
        // What is folded is always seen: without the arrow nobody would find it.
        let rest = if always || folded { 1. } else { 0. };
        el().key(key)
            .pin(Some(left), Some(PAD_Y + row as f32 * line), None, None)
            .w(LANE)
            .h(line)
            .center()
            .role("button")
            .label(label.into_owned())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .group_opacity(rest, 1.)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let command = match tx.mods().alt {
                    true if folded => Command::UnfoldRecursively,
                    true => Command::FoldRecursively,
                    false => Command::Toggle,
                };
                super::press_an_arrow(&mut s.editor, id, of, command);
            })
            .child(picture)
    };
    let mut arrows = Vec::new();
    for row in in_sight.clone() {
        let (at, 0) = rows.line_at(row) else {
            continue;
        };
        if let Some((_, folded)) = folding.arrow_of(at) {
            arrows.push(arrow(arrow_key(at), row, at, folded, false));
        }
    }
    if is_on(&link.settings, BOTTOM_ARROWS) {
        let first = rows.line_at(in_sight.start).0;
        let last = rows.line_at(in_sight.end).0;
        let ends = folding.regions.iter();
        let ends = ends.filter(|region| (first..=last).contains(&region.last));
        let mut taken = Vec::new();
        for region in ends {
            let of = folding.arrow_of(region.first);
            let is_its = of.is_some_and(|(of, folded)| of.hidden == region.hidden && !folded);
            // A line that begins something has its own arrow there: `} else {`.
            let is_free = folding.arrow_of(region.last).is_none() && !taken.contains(&region.last);
            if is_its && is_free && !rows.is_hidden(region.last) {
                taken.push(region.last);
                let row = rows.of(region.last);
                let key = bottom_arrow_key(region.last);
                arrows.push(arrow(key, row, region.first, false, true));
            }
        }
    }
    arrows
}

/// The grounds of the placeholders in sight, over the field of the text, which begins at `left`.
pub(in crate::editor) fn placeholders(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    left: f32,
    style: TextStyle,
) -> Vec<El> {
    let line = style.line_px();
    let seen = tab.parts.code_view.folding.folds().seen();
    if seen.is_empty() || *tab.edit.text != *tab.snapshot {
        return Vec::new();
    }
    let in_sight = words::rows_in_sight(tab, rows, line, s.editor.height.points_of(tab.id));
    let after = seen.partition_point(|fold| rows.of(fold.region.first) < in_sight.start);
    let seen = seen[after..]
        .iter()
        .map(|fold| (rows.of(fold.region.first), fold));
    let id = tab.id;
    let ground = color_schemes::on_code(&s.look).text().alpha(GROUND);
    seen.take_while(|(row, _)| *row < in_sight.end)
        .map(|(row, fold)| {
            let hidden = fold.region.hidden.clone();
            let line_of_the_row = rows.shown(fold.region.first);
            let (part, before) = tab.in_its_row(line_of_the_row, hidden.start);
            let x = rune::text::advance(&before, style);
            let width = rune::text::advance(&fold.placeholder, style);
            let (unfolded, peeked) = (hidden.clone(), hidden.clone());
            el().key(placeholder_key(hidden.start))
                .pin(
                    Some(left + PAD_X + x),
                    Some(PAD_Y + (row + part) as f32 * line + 1.),
                    None,
                    None,
                )
                .w(width)
                .h(line - 2.)
                .radius(4.)
                .fill(ground)
                .role("button")
                .label(
                    t!("editor.code_view.unfold_line", line = fold.region.first + 1).into_owned(),
                )
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut State, _: &mut Tx| {
                    super::press_a_placeholder(&mut s.editor, id, &unfolded);
                })
                .hover_delays(REST, Duration::ZERO)
                .on_hover_change(move |s: &mut State, over, _: &mut Tx| {
                    let peek = &mut s.editor.parts.code_view.peek;
                    *peek = over.then(|| (id, peeked.clone()));
                })
        })
        .collect()
}

/// The text of the placeholder under the pointer, over the window.
pub fn peek(s: &State) -> Option<El> {
    let (id, hidden) = s.editor.parts.code_view.peek.as_ref()?;
    let tab = s.editor.tab(*id)?;
    if !tab.parts.code_view.folding.folds().has(hidden) {
        return None;
    }
    let look = &s.look;
    let lines = lines_of(&tab.snapshot, hidden, tab.indentation.size.max(1) as usize);
    let more = lines.len().saturating_sub(LINES);
    let code = s.code_font.style();
    let shown = lines.into_iter().take(LINES).map(|line| {
        text(line)
            .font(code)
            .color(look.text())
            .h(code.line_px())
            .truncate()
    });
    let card = surface::card(look.popup(), look)
        .key(PEEK)
        .role("tooltip")
        .max_w(WIDTH)
        .px(10.)
        .py(8.)
        .children(shown);
    let card = match more {
        0 => card,
        more => card.child(
            text(t!("editor.code_view.more_lines", count = more).into_owned())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(look.muted()),
        ),
    };
    let card = card
        .instant_changes()
        .anchored(
            placeholder_key(hidden.start),
            Side::Bottom,
            Align::Start,
            2.,
        )
        .anchored_in(scroll_key(*id));
    Some(card)
}

/// The lines of the hidden text with the first one as it stands, the ones after it without the blanks all of them begin
/// with.
fn lines_of(content: &str, hidden: &Range<usize>, tab_size: usize) -> Vec<String> {
    let of_a_tab = " ".repeat(tab_size);
    let lines = content[hidden.clone()].trim_end().split('\n');
    let lines: Vec<String> = lines
        .map(|line| line.trim_end().replace('\t', &of_a_tab))
        .collect();
    let blanks = |line: &String| line.len() - line.trim_start_matches(' ').len();
    let after = lines.iter().skip(1).filter(|line| !line.is_empty());
    let common = after.map(blanks).min().unwrap_or(0);
    let shown = lines.iter().enumerate().map(|(at, line)| match at {
        0 => line.clone(),
        _ => line.get(common..).unwrap_or_default().to_owned(),
    });
    shown.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E35, ED-79: the popup has the hidden text without the indentation all of its lines have.
    #[test]
    fn e35_ed79_the_text_of_a_placeholder_is_moved_to_the_left() {
        let text = "  a {\n    b;\n\n\t\tc;\n  }\n";
        let hidden = text.find('{').unwrap()..text.rfind('}').unwrap() + 1;
        assert_eq!(lines_of(text, &hidden, 2), ["{", "  b;", "", "  c;", "}"]);
    }
}

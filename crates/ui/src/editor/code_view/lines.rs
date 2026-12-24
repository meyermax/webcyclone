//! Thin lines over the ground of the text (E39, ED-104, ED-105, docs/decisions/0180): the vertical ones at the columns a line
//! should end at, and the horizontal ones between the methods; and the braces of the block the caret is in (ED-106).

use std::ops::Range;

use rune::{El, TextHighlight, el};
use webcyclone_core::{
    SettingsStore,
    api::{settings::Settings as _, values::Value},
};
use webcyclone_view_api::Look;

use super::{folding::folds::Change, rows::Rows, settings::is_on, sticky::LinesOf};
use crate::editor::{
    Tab,
    sight::Height,
    structure::{ScopeKind, Structure},
    view::{PAD_X, PAD_Y},
    words,
};

/// Whether the vertical lines are drawn.
pub const GUIDES: &str = "editor.show-visual-guides";
/// The column a line is as long as at most, and the other columns with a line.
pub const HARD_WRAP: &str = "editor.hard-wrap-at";
pub const COLUMNS: &str = "editor.visual-guides";
pub const HARD_WRAP_STANDARD: i64 = 120;
pub const SEPARATORS: &str = "editor.method-separators";
pub const SCOPE: &str = "editor.highlight-current-scope";

/// No line is told to be longer.
const WIDEST: i64 = 1_000;
/// How much of the color of a border the lines have.
const SHARE: f32 = 0.7;
/// How many lines of comments and decorators before a method are looked through.
const BEFORE: usize = 200;

/// The keys of the lines: a vertical one by its column, a horizontal one by the line under it, from zero.
pub fn guide_key(column: usize) -> String {
    format!("visual-guide-{column}")
}

pub fn separator_key(line: usize) -> String {
    format!("method-separator-{line}")
}

/// The lines of a tab that are read of its structure.
#[derive(Default)]
pub struct Lines {
    /// The first lines of the methods that have a line over them.
    separators: Vec<usize>,
    /// The version and the lines they are of.
    of: Option<(u32, usize, usize)>,
    /// The braces of the block around the caret, with the version and the caret they are of.
    braces: Option<[Range<usize>; 2]>,
    braces_of: Option<(u32, usize)>,
}

impl Lines {
    /// The text is another version: what is after the edit goes with it until the text is read.
    pub fn edited(&mut self, change: &Change, line: usize) {
        self.of = None;
        self.braces_of = None;
        let after = line.saturating_add_signed(-change.lines.max(0));
        for separator in &mut self.separators {
            if *separator > after {
                *separator = separator.saturating_add_signed(change.lines);
            }
        }
        let is_between = self.braces.as_ref().is_some_and(|[open, close]| {
            open.end <= change.replaced.start && change.replaced.end <= close.start
        });
        match &mut self.braces {
            Some([_, close]) if is_between => {
                let moved = |at: usize| at + change.inserted - change.replaced.len();
                *close = moved(close.start)..moved(close.end);
            }
            braces => *braces = None,
        }
    }
}

/// The columns of the vertical lines, each once.
fn columns(settings: &SettingsStore) -> Vec<usize> {
    if !is_on(settings, GUIDES) {
        return Vec::new();
    }
    let hard = match settings.get(HARD_WRAP.into()) {
        Ok(Value::Integer(column)) => column,
        _ => HARD_WRAP_STANDARD,
    };
    let others = match settings.get(COLUMNS.into()) {
        Ok(Value::Texts(columns)) => columns,
        _ => Vec::new(),
    };
    let others = others
        .iter()
        .filter_map(|column| column.trim().parse().ok());
    let columns = others.chain([hard]);
    let mut columns: Vec<usize> = columns
        .filter(|column| (1..=WIDEST).contains(column))
        .map(|column| column as usize)
        .collect();
    columns.sort_unstable();
    columns.dedup();
    columns
}

/// Finds the methods in sight and the block of the caret when they may be others. Whether the tab looks another way.
pub(super) fn follow(tab: &mut Tab, settings: &SettingsStore, height: &Height) -> bool {
    let (has_separators, has_scope) = (is_on(settings, SEPARATORS), is_on(settings, SCOPE));
    let mut is_changed = false;
    if !has_separators && !has_scope {
        let before = std::mem::take(&mut tab.parts.code_view.lines);
        return before.braces.is_some() || !before.separators.is_empty();
    }
    let Some(structure) = tab.structure().cloned() else {
        return false;
    };
    let caret = Some((tab.version, tab.edit.focus));
    if tab.parts.code_view.lines.braces_of != caret {
        let block = has_scope.then(|| structure.block_around(tab.edit.focus));
        let braces = block
            .flatten()
            .map(|block| [block.opening(), block.closing()]);
        let lines = &mut tab.parts.code_view.lines;
        is_changed |= lines.braces != braces;
        lines.braces = braces;
        lines.braces_of = caret;
    }
    let Some((first, last)) = height.lines_around(tab, words::STEP) else {
        return is_changed;
    };
    let first = first / words::STEP * words::STEP;
    let last = (last / words::STEP + 1) * words::STEP;
    let of = Some((tab.version, first, last));
    if tab.parts.code_view.lines.of != of {
        let last = last.min(tab.lines.saturating_sub(1));
        let range = tab.start_of(first)..tab.start_of(last);
        let separators = match has_separators {
            true => separators(&structure, &tab.snapshot, range, first),
            false => Vec::new(),
        };
        let lines = &mut tab.parts.code_view.lines;
        is_changed |= lines.separators != separators;
        lines.separators = separators;
        lines.of = of;
    }
    is_changed
}

/// The lines the functions of a range begin on, with the comments and the decorators before them: the members of a class
/// and the declarations that are in nothing, but the first ones. `line`: the line the range begins on.
fn separators(
    structure: &Structure,
    content: &str,
    range: Range<usize>,
    line: usize,
) -> Vec<usize> {
    let mut lines = LinesOf::new(content, range.start, line);
    let mut separators = Vec::new();
    for scope in structure.scopes_in(content, range) {
        let around = structure.parent(scope.node);
        let around = around.map(|around| structure.scope_of(content, around));
        let is_a_member = match around {
            None => true,
            Some(around) => around.is_some_and(|around| around.kind == ScopeKind::Class),
        };
        if scope.kind != ScopeKind::Function || !is_a_member {
            continue;
        }
        let start = with_comments(content, scope.range.start);
        let before = content[..start].trim_end();
        if !before.is_empty() && !before.ends_with('{') {
            separators.push(lines.of(start));
        }
    }
    separators.sort_unstable();
    separators.dedup();
    separators
}

/// The start of the line a declaration begins on, or of the first of the comments and the decorators right over it.
fn with_comments(content: &str, at: usize) -> usize {
    let start_of = |at: usize| content[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let mut start = start_of(at);
    for _ in 0..BEFORE {
        let Some(before) = start.checked_sub(1).map(start_of) else {
            break;
        };
        let line = content[before..start].trim();
        let belongs = ["//", "/*", "*", "@"];
        if !belongs.iter().any(|begins| line.starts_with(begins)) {
            break;
        }
        start = before;
    }
    start
}

/// The lines, behind the text and as wide as it: `left` is where the field of the text begins, `digit` how wide a column
/// is, `height` how high the viewport is.
pub(in crate::editor) fn view(
    settings: &SettingsStore,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    (left, digit, line): (f32, f32, f32),
    height: f32,
) -> Option<El> {
    let columns = columns(settings);
    let separators = &tab.parts.code_view.lines.separators;
    if columns.is_empty() && separators.is_empty() {
        return None;
    }
    let color = look.border().alpha(SHARE);
    let vertical = columns.into_iter().map(|column| {
        let x = left + PAD_X + column as f32 * digit;
        el().key(guide_key(column))
            .pin(Some(x), Some(0.), None, Some(0.))
            .w(1.)
            .fill(color)
    });
    let separators = separators.iter().filter(|line| !rows.is_hidden(**line));
    let horizontal = separators.map(|of| {
        let y = PAD_Y + rows.of(*of) as f32 * line;
        el().key(separator_key(*of))
            .pin(Some(left), Some(y), Some(0.), None)
            .h(1.)
            .fill(color)
    });
    let of_the_text = rows.count() as f32 * line + 2. * PAD_Y;
    let lines = el()
        .key(format!("editor-lines-{}", tab.id))
        .pin(Some(0.), Some(0.), Some(0.), None)
        .h(of_the_text.max(height))
        // A column that the text does not reach does not make the text wider.
        .clip_x()
        .a11y_hidden()
        .children(vertical)
        .children(horizontal);
    Some(lines)
}

/// The braces of the block the caret is in, where they are in sight.
pub(in crate::editor) fn scope(
    tab: &Tab,
    look: &Look,
    in_sight: &[Range<usize>],
) -> Vec<TextHighlight> {
    let Some(braces) = &tab.parts.code_view.lines.braces else {
        return Vec::new();
    };
    let is_seen = |at: &&Range<usize>| {
        let mut parts = in_sight.iter();
        parts.any(|part| part.start <= at.start && at.end <= part.end)
    };
    let seen = braces.iter().filter(is_seen);
    seen.map(|at| TextHighlight::new(at.clone(), look.accent().alpha(0.3)).pad(0.))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E39, ED-105: a line over each method but the first of a class, over its comment and its decorators; none in a
    /// function and none over what is no function.
    #[test]
    fn e39_ed105_the_lines_between_the_methods() {
        let content = "\
import a from 'a';

function b() {}

class C {
  d() { const e = () => { f(); }; }
  /** Of g. */
  @h()
  g() {}

  i = 1;
  j() {}
}
const k = () => {};
";
        let structure = Structure::of("typescript", content);
        let found = separators(&structure, content, 0..content.len(), 0);
        let line_of = |words: &str| {
            content[..content.find(words).unwrap()]
                .matches('\n')
                .count()
        };
        let expected = ["function b", "  /**", "  j()", "const k"].map(line_of);
        assert_eq!(found, expected);
    }

    /// E39: the braces and the lines after an edit go with it; an edit of a brace takes them away.
    #[test]
    fn e39_the_lines_go_with_an_edit() {
        let lines = || Lines {
            separators: vec![2, 9],
            of: Some((1, 0, 32)),
            braces: Some([10..11, 40..41]),
            braces_of: Some((1, 20)),
        };
        let edited = |replaced: Range<usize>, inserted, count, line| {
            let mut lines = lines();
            lines.edited(
                &Change {
                    replaced,
                    inserted,
                    lines: count,
                },
                line,
            );
            assert_eq!((lines.of, lines.braces_of), (None, None));
            (lines.separators, lines.braces)
        };
        assert_eq!(
            edited(20..20, 6, 1, 5),
            (vec![2, 10], Some([10..11, 46..47]))
        );
        assert_eq!(edited(39..41, 0, 0, 5), (vec![2, 9], None));
        assert_eq!(edited(5..6, 0, 0, 1), (vec![2, 9], None));
    }
}

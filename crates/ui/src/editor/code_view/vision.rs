//! Code Vision (N31, NV-36, docs/decisions/0186): how often a function, a class, a method is used and how many
//! implementations it has, after the end of its first line; a press lists them. The provider of the language is asked for
//! the declarations in sight, one after another, after the text has stayed the same for [`PAUSE`]: such a question costs a
//! server more than most others, so it is off until a person turns it on.
//!
//! The reference shows it over the line or beside it: the field of Rune has no room between two lines, so it is beside.

use std::time::Duration;

use rune::{Cursor, El, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_core::{
    Calls, SettingsStore,
    api::{
        documents::Document as Record,
        languages::{Feature, Target},
    },
};
use webcyclone_view_api::Look;

use super::{
    folding::folds::Change,
    hints,
    marks::Services,
    reading::{Read, Reading},
    rows::Rows,
    settings::{self, is_on},
};
use crate::{
    editor::{
        Editor, Tab, blame, follow_the_front,
        language::{ask::Question, tools},
        sight::Height,
        splits::view::enter_tab,
        structure::{ScopeKind, Structure},
        take_focus, text as positions,
        view::{PAD_X, PAD_Y},
        words,
    },
    shell::power,
    window::State,
};

/// Whether it is shown, and which of the two counts.
pub const VISION: &str = "editor.code-vision";
pub const USAGES: &str = "editor.code-vision-usages";
pub const IMPLEMENTATIONS: &str = "editor.code-vision-implementations";
/// Who wrote most of the declaration (G17, NV-37): of version control, not of the language.
pub const AUTHOR: &str = "editor.code-vision-author";
pub const TOGGLE: &str = "editor.toggle-code-vision";

/// How long the text stays the same before it is counted again.
const PAUSE: Duration = Duration::from_millis(1_500);
/// How many declarations are asked about at once: more do not fit into a window.
const MOST: usize = 60;
/// The room between the end of the line and the counts, and between the two, in cells.
const GAP: f32 = 3.;
/// How much smaller than the code the counts are.
const SHARE: f32 = 0.85;

/// The key of a count by its line, from zero.
pub fn vision_key(line: usize, target: Target) -> String {
    let of = match target {
        Target::Implementation => "implementations",
        _ => "usages",
    };
    format!("code-vision-{of}-{line}")
}

/// The key of the authors of the declaration of a line, from zero.
pub fn author_key(line: usize) -> String {
    format!("code-vision-author-{line}")
}

/// Whether the authors are shown.
pub(in crate::editor) fn has_authors(settings: &SettingsStore) -> bool {
    is_on(settings, VISION) && is_on(settings, AUTHOR)
}

/// A declaration and what is known of it: `None`, nothing was asked or the provider said nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    /// The byte its name begins at, and the line of that.
    pub offset: usize,
    pub line: usize,
    /// How many lines it has.
    pub lines: usize,
    pub usages: Option<usize>,
    pub implementations: Option<usize>,
}

/// What an answer is about: the version of the text, the other texts that are open, the lines, and which counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of {
    version: u32,
    others: u64,
    first: usize,
    last: usize,
    counts: (bool, bool),
}

/// The counts of a tab.
#[derive(Default)]
pub struct Vision {
    /// In the order of the text.
    shown: Vec<Counted>,
    of: Option<Of>,
    asking: Option<(Of, Question)>,
}

impl Vision {
    /// The text is another version: the counts go with their names until they are counted again.
    pub fn edited(&mut self, change: &Change) {
        let replaced = &change.replaced;
        self.shown.retain(|of| !replaced.contains(&of.offset));
        for of in &mut self.shown {
            if of.offset >= replaced.end {
                of.offset = of.offset + change.inserted - replaced.len();
                of.line = of.line.saturating_add_signed(change.lines);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn shown(&self) -> &[Counted] {
        &self.shown
    }

    #[cfg(test)]
    pub(super) fn is_asking(&self) -> bool {
        self.asking.is_some()
    }
}

/// A declaration to ask about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Declared {
    offset: usize,
    line: usize,
    lines: usize,
    /// Something else may implement or extend it.
    has_implementations: bool,
}

/// The declarations of a range with a name of their own: what is in no function. `line`: the line the range begins on.
fn declared(
    structure: &Structure,
    content: &str,
    range: std::ops::Range<usize>,
    line: usize,
) -> Vec<Declared> {
    let mut near = (range.start, line);
    let mut found = Vec::new();
    for scope in structure.scopes_in(content, range) {
        use ScopeKind::{Class, Enum, Function, Interface, Namespace};
        let around = structure.parent(scope.node);
        let around = around.map(|around| structure.scope_of(content, around));
        let (is_seen_outside, is_a_member) = match around {
            None => (true, false),
            Some(None) => (false, false),
            Some(Some(around)) => (
                matches!(around.kind, Class | Interface | Namespace),
                around.kind == Class,
            ),
        };
        let is_a_declaration = matches!(scope.kind, Function | Class | Interface | Enum);
        if !is_a_declaration || !scope.is_named || !is_seen_outside || found.len() == MOST {
            continue;
        }
        let offset = scope.name.start;
        near.1 += positions::count_line_feeds(&content.as_bytes()[near.0.min(offset)..offset]);
        near.0 = offset;
        let after = &content.as_bytes()[offset..scope.range.end.max(offset)];
        found.push(Declared {
            offset,
            line: near.1,
            lines: positions::count_line_feeds(after) + 1,
            has_implementations: matches!(scope.kind, Class | Interface) || is_a_member,
        });
    }
    found
}

/// Asks for the counts of the declarations in sight, unless they are there or on their way. Whether the tab looks another
/// way.
pub(super) fn ask(
    tab: &mut Tab,
    services: &Services,
    others: u64,
    height: &Height,
    reading: &mut Reading,
) -> bool {
    let settings = services.settings;
    let has = |feature| services.calls.has_feature(&tab.language, feature);
    let counts = (
        is_on(settings, USAGES) && has(Feature::Usages),
        is_on(settings, IMPLEMENTATIONS) && has(Feature::Implementation),
    );
    let has_none = counts == (false, false) && !has_authors(settings);
    if !power::may(settings, VISION) || has_none {
        let before = std::mem::take(&mut tab.parts.code_view.vision);
        return !before.shown.is_empty();
    }
    let Some(structure) = tab.structure().cloned() else {
        return false;
    };
    let Some((first, last)) = height.lines_around(tab, words::STEP) else {
        return false;
    };
    let of = Of {
        version: tab.version,
        others,
        first: first / words::STEP * words::STEP,
        last: ((last / words::STEP + 1) * words::STEP).min(tab.lines.saturating_sub(1)),
        counts,
    };
    let vision = &tab.parts.code_view.vision;
    let asked = vision.asking.as_ref().map(|(asked, _)| asked);
    if vision.of.as_ref() == Some(&of) || asked == Some(&of) {
        return false;
    }
    let end = tab.start_of(of.last);
    let end = tab.snapshot[end..]
        .find('\n')
        .map_or(tab.snapshot.len(), |at| end + at);
    let range = tab.start_of(of.first)..end;
    let declared = declared(&structure, &tab.snapshot, range, of.first);
    let pause = services.runtime.timer(PAUSE);
    let calls = services.calls.clone();
    let (id, record, content) = (tab.id, tab.record(), tab.snapshot.clone());
    let question = reading.ask(move |_| async move {
        pause.await;
        let mut found = Vec::new();
        for declared in declared {
            found.push(counted(&calls, &record, &content, declared, counts).await);
        }
        Read::Vision { tab: id, of, found }
    });
    tab.parts.code_view.vision.asking = Some((of, question));
    false
}

/// The counts of one declaration, as many as the list of a press has rows.
async fn counted(
    calls: &Calls,
    record: &Record,
    content: &str,
    declared: Declared,
    (usages, implementations): (bool, bool),
) -> Counted {
    let at = positions::position(content, declared.offset);
    let places = async |target| {
        let answer = calls.locate(record, at, target).ok()?.await.ok()??;
        Some(answer.value)
    };
    let mut of = Counted {
        offset: declared.offset,
        line: declared.line,
        lines: declared.lines,
        usages: None,
        implementations: None,
    };
    if usages && let Some(mut places) = places(Target::Usages).await {
        let declarations = calls.locate(record, at, Target::Declaration).ok();
        tools::without_declarations(&mut places, declarations).await;
        of.usages = Some(places.len());
    }
    if implementations
        && declared.has_implementations
        && let Some(mut places) = places(Target::Implementation).await
    {
        places.retain(|place| {
            place.path != record.path || !(place.range.start <= at && at <= place.range.end)
        });
        of.implementations = Some(places.len());
    }
    of
}

/// What the provider answered. Whether the tab looks another way.
pub(super) fn heard(tab: &mut Tab, of: Of, found: Vec<Counted>) -> bool {
    let version = tab.version;
    let vision = &mut tab.parts.code_view.vision;
    let answered = vision.asking.take_if(|(asked, _)| *asked == of);
    if answered.is_none() || version != of.version {
        return false;
    }
    vision.of = Some(of);
    let is_another = vision.shown != found;
    vision.shown = found;
    is_another
}

/// Does the command; `false`: it is another one.
pub fn run(s: &mut State, command: &str) -> bool {
    if command != TOGGLE {
        return false;
    }
    settings::toggle(s, VISION);
    true
}

/// The counts of the lines in sight: `left` is where the field of the text begins.
pub(in crate::editor) fn view(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
    height: f32,
) -> Vec<El> {
    let shown = &tab.parts.code_view.vision.shown;
    if shown.is_empty() {
        return Vec::new();
    }
    let line = style.line_px();
    let digit = rune::text::advance("0", style);
    let in_sight = words::rows_in_sight(tab, rows, line, height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let from = shown.partition_point(|of| of.line < first);
    let there = shown[from..].iter().take_while(|of| of.line <= last);
    let there = there.filter(|of| !rows.is_hidden(of.line));
    let id = tab.id;
    let small = TextStyle::new(style.size * SHARE, 400.);
    let counts = there.filter_map(|of| {
        let counts = said(tab, of);
        if counts.is_empty() {
            return None;
        }
        let end = end_of_the_row(tab, of.line);
        let (part, from_left) = tab.in_its_row(of.line, end, style);
        let after = hints::after_the_end(tab, end, digit) + GAP * digit;
        let x = left + PAD_X + from_left + after;
        let y = PAD_Y + (rows.of(of.line) + part) as f32 * line;
        let at = of.line;
        let buttons = counts.into_iter().map(|(what, says)| {
            row()
                .key(match what {
                    What::Places(target) => vision_key(at, target),
                    What::Author => author_key(at),
                })
                .role("button")
                .label(says.clone())
                .h(line)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut State, _: &mut Tx| match what {
                    What::Places(target) => press(&mut s.editor, id, at, target),
                    What::Author => blame::open(&mut s.editor, id),
                })
                .child(text(says).font(small).color(look.muted()).nowrap())
        });
        Some(
            row()
                .key(format!("code-vision-{id}-{at}"))
                .pin(Some(x), Some(y), None, None)
                .h(line)
                .gap(GAP * digit)
                .children(buttons),
        )
    });
    counts.collect()
}

/// What one of the words after a declaration is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Places(Target),
    Author,
}

/// The words after a declaration, in their order.
fn said(tab: &Tab, of: &Counted) -> Vec<(What, String)> {
    let usages = of.usages.map(|count| (Target::Usages, count));
    // A class that nothing extends is no news.
    let implementations = of.implementations.filter(|count| *count > 0);
    let implementations = implementations.map(|count| (Target::Implementation, count));
    let counts = [usages, implementations].into_iter().flatten();
    let counts = counts.map(|(target, count)| {
        let words = words_of(count, target == Target::Implementation);
        (What::Places(target), words)
    });
    let author = named(&blame::authors(tab, of.line..of.line + of.lines));
    let author = author.map(|words| (What::Author, words));
    counts.chain(author).collect()
}

/// The first author, and how many others there are.
fn named(authors: &[&str]) -> Option<String> {
    let first = authors.first()?;
    Some(match authors.len() {
        1 => (*first).to_owned(),
        count => t!("editor.blame.authors", author = first, others = count - 1).into_owned(),
    })
}

/// How much the words after a line take, with the room before them.
pub(in crate::editor) fn after_the_end(tab: &Tab, line: usize, style: TextStyle) -> f32 {
    let shown = &tab.parts.code_view.vision.shown;
    let digit = rune::text::advance("0", style);
    let small = TextStyle::new(style.size * SHARE, 400.);
    let there = shown[shown.partition_point(|of| of.line < line)..].iter();
    let there = there.take_while(|of| of.line == line);
    let words = there.flat_map(|of| said(tab, of));
    words
        .map(|(_, says)| rune::text::advance(&says, small) + GAP * digit)
        .sum()
}

fn words_of(count: usize, are_implementations: bool) -> String {
    let words = match (are_implementations, count) {
        (false, 0) => t!("editor.code_view.vision.no_usages"),
        (false, 1) => t!("editor.code_view.vision.usages_one"),
        (false, _) => t!("editor.code_view.vision.usages", count = count),
        (true, 1) => t!("editor.code_view.vision.implementations_one"),
        (true, _) => t!("editor.code_view.vision.implementations", count = count),
    };
    words.into_owned()
}

/// The last byte of the row a line begins: behind the folds that begin on it.
pub(in crate::editor) fn end_of_the_row(tab: &Tab, line: usize) -> usize {
    let mut last = line;
    let folds = tab.parts.code_view.folding.folds().seen();
    let from = folds.partition_point(|fold| fold.region.first < line);
    for fold in &folds[from..] {
        if fold.region.first != last {
            break;
        }
        last = fold.region.last;
    }
    let start = tab.start_of(last);
    let rest = &tab.snapshot[start..];
    start + rest.find('\n').unwrap_or(rest.len())
}

/// A count was pressed: the caret goes to the name, and the command that lists the places runs there.
fn press(editor: &mut Editor, id: u64, line: usize, target: Target) {
    enter_tab(editor, id);
    take_focus(editor);
    if editor.dirty {
        follow_the_front(editor);
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let shown = &tab.parts.code_view.vision.shown;
    let Some(at) = shown.iter().find(|of| of.line == line).map(|of| of.offset) else {
        return;
    };
    tab.select(at, at);
    editor.touched();
    follow_the_front(editor);
    tools::go_to(editor, target);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N31, NV-36: what others can name is counted: the functions, the classes and their members, no function in a function;
    /// only a class, an interface and a member of a class may be implemented.
    #[test]
    fn n31_nv36_the_declarations_that_are_counted() {
        let content = "\
import a from 'a';
function b() { function inner() {} }
interface C { d: number }
class E {
  f() { return () => {}; }
}
const g = () => {};
if (a) { function h() {} }
[1].map(function () {});
";
        let structure = Structure::of("typescript", content);
        let found = declared(&structure, content, 0..content.len(), 0);
        let found: Vec<_> = found
            .iter()
            .map(|of| {
                let name = &content[of.offset..of.offset + 1];
                (name, of.line, of.has_implementations)
            })
            .collect();
        let expected = [
            ("b", 1, false),
            ("C", 2, true),
            ("E", 3, true),
            ("f", 4, true),
            ("g", 6, false),
        ];
        assert_eq!(found, expected);
        let from = content.find("class E").unwrap();
        let found = declared(&structure, content, from..content.len(), 3);
        let lines: Vec<_> = found.iter().map(|of| of.line).collect();
        assert_eq!(lines, [3, 4, 6]);
    }

    /// G17: who wrote a declaration alone is only named.
    #[test]
    fn g17_the_authors_in_words() {
        assert_eq!(named(&[]), None);
        assert_eq!(named(&["Anna"]).as_deref(), Some("Anna"));
        assert_eq!(
            named(&["Anna", "Boris", "Vera"]).as_deref(),
            Some("Anna +2")
        );
    }

    /// N31: the counts go with their names; the one whose name is edited goes.
    #[test]
    fn n31_the_counts_go_with_an_edit() {
        let of = |offset, line| Counted {
            offset,
            line,
            lines: 1,
            usages: Some(1),
            implementations: None,
        };
        let edited = |replaced, inserted, lines| {
            let mut vision = Vision {
                shown: vec![of(10, 1), of(40, 5)],
                ..Vision::default()
            };
            vision.edited(&Change {
                replaced,
                inserted,
                lines,
            });
            vision.shown
        };
        assert_eq!(edited(20..22, 6, 2), [of(10, 1), of(44, 7)]);
        assert_eq!(edited(39..42, 0, 0), [of(10, 1)]);
    }
}

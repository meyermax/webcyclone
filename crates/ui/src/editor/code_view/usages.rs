//! The usages of the name at the caret (E16, ED-97, ED-98, docs/decisions/0180): every place of it in the file on a ground
//! of its own, another one where it is written; on `return` and `throw` the ways out of the function; the places of a
//! selected text. Highlight Usages in File keeps them while the caret goes on, until Escape. Where they are says the
//! structure of the text (`structure::names`) at once; then the provider of the language is asked, and what it says takes
//! their place (docs/decisions/0194).

use std::{ops::Range, sync::Arc, time::Duration};

use rune::{Color, TextHighlight};
use rust_i18n::t;
use webcyclone_core::{
    Calls, SettingsStore,
    api::{
        code_insight::HighlightKind, documents::Document as Record, languages::Feature,
        text::Position,
    },
};
use webcyclone_view_api::Look;

use super::{
    folding::{READ_AT_ONCE, folds::Change, view::at_first},
    marks::Services,
    reading::{Read, Reading, read_now},
    settings::is_on,
};
use crate::editor::{
    Editor, Tab, follow_the_front,
    language::{ask::Question, tools},
    sight,
    structure::{MOST, Usage, occurrences, word_at},
    text::{count_line_feeds, offset_near, position_near},
};

/// Whether the places of the name at the caret, and of the selected text, are highlighted.
pub const OF_THE_NAME: &str = "editor.highlight-usages";
pub const OF_THE_SELECTION: &str = "editor.highlight-selected-text";

pub const HIGHLIGHT: &str = "editor.highlight-usages-in-file";
pub const NEXT: &str = "editor.next-highlighted-usage";
pub const PREVIOUS: &str = "editor.previous-highlighted-usage";

/// How long the caret stays at a name before the provider is asked about it: a caret that runs asks nothing.
const PAUSE: Duration = Duration::from_millis(150);

/// The commands and their titles in the strings.
pub const COMMANDS: [(&str, &str); 3] = [
    (
        HIGHLIGHT,
        "editor.code_view.commands.highlight_usages_in_file",
    ),
    (NEXT, "editor.code_view.commands.next_highlighted_usage"),
    (
        PREVIOUS,
        "editor.code_view.commands.previous_highlighted_usage",
    ),
];

/// The grounds of a place that is read and of one that is written, as in the reference: in the dark theme and in the
/// light one.
pub(super) const READ: [u32; 2] = [0x373b39, 0xedebfc];
pub(super) const WRITTEN: [u32; 2] = [0x402f33, 0xfce8f4];

/// What usages are of: the version of the text, the anchor and the caret.
pub type Of = (u32, usize, usize);

/// Usages, in their order, and the line each is on, from zero.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub usages: Vec<Usage>,
    pub lines: Vec<usize>,
}

impl Found {
    pub fn of(text: &str, usages: Vec<Usage>) -> Self {
        let mut near = (0, 0);
        let lines = usages.iter().map(|usage| {
            let start = usage.range.start;
            near.1 += count_line_feeds(&text.as_bytes()[near.0..start]);
            near.0 = start;
            near.1
        });
        Self {
            lines: lines.collect(),
            usages,
        }
    }
}

/// The usages a tab shows.
#[derive(Default)]
pub struct Usages {
    /// Of the name at the caret or of the selected text, and what they are of.
    found: Option<(Of, Found)>,
    /// What a thread looks for, while it does: one at a time, so that a caret that runs does not start many.
    question: Option<Question>,
    /// What the provider of the language was asked about last, and the question while it is on its way.
    asked: Option<(Of, Option<Question>)>,
    /// The ones the person keeps with Highlight Usages in File.
    pub(super) kept: Found,
}

impl Usages {
    /// The ones for this version of the text, in their order.
    pub fn shown(&self, version: u32) -> &[Usage] {
        self.now(version).map_or(&[][..], |found| &found.usages[..])
    }

    /// The lines of [`Self::shown`].
    pub fn lines(&self, version: u32) -> &[usize] {
        self.now(version).map_or(&[][..], |found| &found.lines[..])
    }

    fn now(&self, version: u32) -> Option<&Found> {
        if self.are_kept() {
            return Some(&self.kept);
        }
        let (of, found) = self.found.as_ref()?;
        (of.0 == version).then_some(found)
    }

    /// The text is another version: the kept ones move with it, one that was edited goes.
    pub fn edited(&mut self, change: &Change) {
        let replaced = &change.replaced;
        let moved = |at: usize| at + change.inserted - replaced.len();
        let Found { usages, lines } = std::mem::take(&mut self.kept);
        for (mut usage, mut line) in usages.into_iter().zip(lines) {
            let range = &mut usage.range;
            if range.start >= replaced.end {
                *range = moved(range.start)..moved(range.end);
                line = line.saturating_add_signed(change.lines);
            } else if range.end > replaced.start {
                continue;
            }
            self.kept.usages.push(usage);
            self.kept.lines.push(line);
        }
    }

    /// Whether the person keeps some.
    pub fn are_kept(&self) -> bool {
        !self.kept.usages.is_empty()
    }

    /// Escape: whether there was something to give up.
    pub fn forget(&mut self) -> bool {
        let had = self.are_kept();
        self.kept = Found::default();
        had
    }
}

fn of(tab: &Tab) -> Of {
    (tab.version, tab.edit.anchor, tab.edit.focus)
}

/// Whether the usages that were found are the ones of the caret where it is now: it is at one of them.
fn are_of_the_caret(found: &[Usage], (_, anchor, focus): Of) -> bool {
    let is_there = |usage: &Usage| usage.range.start <= focus && focus <= usage.range.end;
    anchor == focus && found.iter().any(is_there)
}

/// What a thread found.
pub(super) fn heard(tab: &mut Tab, asked: Of, found: Found) -> bool {
    let now = of(tab);
    let usages = &mut tab.parts.code_view.usages;
    usages.question = None;
    if asked != now {
        return false;
    }
    let was_shown = !usages.shown(now.0).is_empty();
    let is_shown = !found.usages.is_empty();
    usages.found = Some((now, found));
    was_shown || is_shown
}

/// The caret or the selection is another one: asks a thread for the usages, once the text is read. Whether something is
/// not shown any more.
pub(super) fn ask(tab: &mut Tab, settings: &SettingsStore, reading: &mut Reading) -> bool {
    let now = of(tab);
    let usages = &tab.parts.code_view.usages;
    if usages.question.is_some() || usages.found.as_ref().is_some_and(|(of, _)| *of == now) {
        return false;
    }
    let (version, anchor, focus) = now;
    let selected = anchor.min(focus)..anchor.max(focus);
    let text = tab.snapshot.clone();
    let wanted = match selected.is_empty() {
        true => is_on(settings, OF_THE_NAME) && word_at(&text, focus).is_some(),
        false => is_on(settings, OF_THE_SELECTION),
    };
    let structure = tab.structure().cloned();
    let usages = &mut tab.parts.code_view.usages;
    match (&mut usages.found, structure) {
        (Some((of, found)), _) if of.0 == version && are_of_the_caret(&found.usages, now) => {
            *of = now;
        }
        // The text is read soon, and then the usages are asked for.
        (_, None) if wanted => {}
        (_, Some(structure)) if wanted && !tab.edit.has_extra_carets() => {
            let id = tab.id;
            usages.question = Some(reading.ask(move |_| async move {
                let found = match selected.is_empty() {
                    true => structure.usages_at(&text, focus),
                    false => same_text(&text, &selected),
                };
                Read::Usages {
                    tab: id,
                    of: now,
                    found: Found::of(&text, found),
                }
            }));
        }
        _ => {
            let before = usages.found.replace((now, Found::default()));
            return before.is_some_and(|(_, found)| !found.usages.is_empty());
        }
    }
    false
}

/// Asks the provider of the language about the name at the caret, once the usages of the text are shown: it knows two
/// names that are written alike apart. One question for a name: the caret may go through its usages.
pub(super) fn ask_the_provider(tab: &mut Tab, services: &Services, reading: &mut Reading) {
    let now = of(tab);
    let (version, anchor, focus) = now;
    let usages = &tab.parts.code_view.usages;
    let Some((_, found)) = usages.found.as_ref().filter(|(of, _)| *of == now) else {
        return;
    };
    let is_asked = usages.asked.as_ref().is_some_and(|(asked, _)| {
        let are_of = |of: Of| are_of_the_caret(&found.usages, of);
        asked.0 == version && (*asked == now || are_of(*asked) && are_of(now))
    });
    if is_asked {
        return;
    }
    let is_a_name = anchor == focus
        && !tab.edit.has_extra_carets()
        && is_on(services.settings, OF_THE_NAME)
        && services
            .calls
            .has_feature(&tab.language, Feature::DocumentHighlights)
        && word_at(&tab.snapshot, focus).is_some();
    let question = is_a_name.then(|| {
        let pause = services.runtime.timer(PAUSE);
        let calls = services.calls.clone();
        let (id, record, text) = (tab.id, tab.record(), tab.snapshot.clone());
        let caret = position_near(&text, focus, (0, 0));
        reading.ask(move |_| async move {
            pause.await;
            Read::Highlights {
                tab: id,
                of: now,
                found: said(&calls, &record, &text, caret).await,
            }
        })
    });
    tab.parts.code_view.usages.asked = Some((now, question));
}

/// What the provider says, in the order of the text. One that failed or is gone says nothing: the usages of the text stay.
async fn said(calls: &Calls, record: &Record, content: &str, caret: Position) -> Found {
    let Ok(request) = calls.highlights(record, caret) else {
        return Found::default();
    };
    let Ok(Some(answer)) = request.await else {
        return Found::default();
    };
    let mut highlights = answer.value;
    highlights.sort_by_key(|highlight| highlight.range.start);
    highlights.dedup_by_key(|highlight| highlight.range.start);
    highlights.truncate(MOST);
    let mut near = (0, 0);
    let usages = highlights.into_iter().map(|highlight| {
        let start = offset_near(content, highlight.range.start, near);
        near = (start, highlight.range.start.line as usize);
        Usage {
            range: start..offset_near(content, highlight.range.end, near),
            is_written: highlight.kind == HighlightKind::Write,
        }
    });
    let usages = usages.collect();
    Found::of(content, usages)
}

/// What the provider said about a name, if the caret is still at it. Whether other places are shown than before.
pub(super) fn heard_the_provider(tab: &mut Tab, about: Of, found: Found) -> bool {
    let now = of(tab);
    let usages = &mut tab.parts.code_view.usages;
    match &mut usages.asked {
        Some((asked, question)) if *asked == about => *question = None,
        _ => return false,
    }
    if about.0 != now.0 || !are_of_the_caret(&found.usages, now) {
        return false;
    }
    let is_another = usages.shown(now.0) != found.usages;
    usages.found = Some((now, found));
    is_another
}

/// The other places of the selected text; nothing when it is the only one.
fn same_text(text: &str, selected: &Range<usize>) -> Vec<Usage> {
    let found = occurrences(text, selected).into_iter();
    found
        .filter(|range| range != selected)
        .map(|range| Usage {
            range,
            is_written: false,
        })
        .collect()
}

/// The grounds of the usages in the parts of the text in sight.
pub(in crate::editor) fn highlights(
    tab: &Tab,
    look: &Look,
    in_sight: &[Range<usize>],
) -> Vec<TextHighlight> {
    let usages = tab.parts.code_view.usages.shown(tab.version);
    if usages.is_empty() || tab.edit.text.len() != tab.snapshot.len() {
        return Vec::new();
    }
    let theme = usize::from(!look.dark);
    let (read, written) = (Color::srgb(READ[theme]), Color::srgb(WRITTEN[theme]));
    let mut highlights = Vec::new();
    for part in in_sight {
        let first = usages.partition_point(|usage| usage.range.end <= part.start);
        let there = usages[first..].iter();
        for usage in there.take_while(|usage| usage.range.start < part.end) {
            let color = if usage.is_written { written } else { read };
            highlights.push(TextHighlight::new(usage.range.clone(), color));
        }
    }
    highlights
}

/// The usages for a command: the ones that are shown, or found here and now.
fn for_a_command(editor: &mut Editor) -> Option<(u64, Vec<Usage>)> {
    if editor.dirty {
        follow_the_front(editor);
    }
    let first = editor.link.as_ref().map(|link| at_first(&link.settings));
    let tab = editor.front.and_then(|id| editor.tab_mut(id))?;
    let shown = tab.parts.code_view.usages.shown(tab.version);
    if are_of_the_caret(shown, of(tab)) {
        return Some((tab.id, shown.to_vec()));
    }
    if tab.lines < READ_AT_ONCE {
        read_now(tab, first.unwrap_or_default());
    }
    let selected = tab.edit.anchor.min(tab.edit.focus)..tab.edit.anchor.max(tab.edit.focus);
    let found = match (selected.is_empty(), tab.structure()) {
        (false, _) => occurrences(&tab.snapshot, &selected)
            .into_iter()
            .map(|range| Usage {
                range,
                is_written: false,
            })
            .collect(),
        (true, Some(structure)) => Arc::clone(structure).usages_at(&tab.snapshot, tab.edit.focus),
        (true, None) => Vec::new(),
    };
    Some((tab.id, found))
}

/// Highlight Usages in File: the usages stay until Escape or until the command runs at one of them again.
pub(in crate::editor) fn keep(editor: &mut Editor) {
    let Some((id, found)) = for_a_command(editor) else {
        return;
    };
    if found.is_empty() {
        return tools::say(editor, t!("editor.code_view.no_usages").into_owned());
    }
    if let Some(tab) = editor.tab_mut(id) {
        let kept = &mut tab.parts.code_view.usages.kept;
        *kept = match kept.usages == found {
            true => Found::default(),
            false => Found::of(&tab.snapshot, found),
        };
    }
}

/// The same, for Find Usages in File without an answer of the language server (N32); the ones that are kept stay.
pub(crate) fn keep_the_ones_at_the_caret(editor: &mut Editor) {
    if let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) {
        tab.parts.code_view.usages.kept = Found::default();
    }
    keep(editor);
}

/// Find Usages in File: these places stay marked, in the order of the text, as the ones of [`keep`] do.
pub(crate) fn keep_these(tab: &mut Tab, places: Vec<Range<usize>>) {
    let text = tab.snapshot.clone();
    let structure = tab.structure().cloned();
    let usages = places.into_iter().map(|range| Usage {
        is_written: structure
            .as_ref()
            .is_some_and(|structure| structure.is_written(&text, &range)),
        range,
    });
    tab.parts.code_view.usages.kept = Found::of(&text, usages.collect());
}

/// The places that stay marked in the text in front.
#[cfg(test)]
pub(crate) fn kept(editor: &Editor) -> Vec<Range<usize>> {
    let tab = editor.front().expect("a text");
    let kept = &tab.parts.code_view.usages.kept;
    kept.usages
        .iter()
        .map(|usage| usage.range.clone())
        .collect()
}

/// The caret goes to the next usage or to the previous one, round.
pub(in crate::editor) fn go(editor: &mut Editor, forward: bool) {
    let Some((id, found)) = for_a_command(editor) else {
        return;
    };
    let kept = editor
        .tab(id)
        .map(|tab| tab.parts.code_view.usages.kept.usages.clone());
    let all = kept.filter(|kept| !kept.is_empty()).unwrap_or(found);
    let Some(tab) = editor.tab_mut(id).filter(|_| !all.is_empty()) else {
        return tools::say(editor, t!("editor.code_view.no_usages").into_owned());
    };
    let caret = tab.edit.focus;
    let next = match forward {
        true => all.iter().find(|usage| usage.range.start > caret),
        // The one the caret is in is not the previous one.
        false => all.iter().rev().find(|usage| usage.range.end < caret),
    };
    let next = next.unwrap_or(match forward {
        true => &all[0],
        false => &all[all.len() - 1],
    });
    let at = next.range.start;
    tab.select(at, at);
    sight::want(editor, id);
    editor.touched();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E16: what the person keeps moves with the text; a place that was edited is not one any more.
    #[test]
    fn e16_the_kept_usages_move_with_the_text() {
        let usage = |range: Range<usize>| Usage {
            range,
            is_written: false,
        };
        let text = "a\n".repeat(20);
        let all = vec![usage(0..3), usage(10..13), usage(20..23)];
        let mut usages = Usages {
            kept: Found::of(&text, all),
            ..Usages::default()
        };
        assert_eq!(usages.lines(0), [0, 5, 10]);
        usages.edited(&Change {
            replaced: 11..12,
            inserted: 5,
            lines: 2,
        });
        assert_eq!(usages.shown(0), [usage(0..3), usage(24..27)]);
        assert_eq!(usages.lines(0), [0, 12]);
        assert!(usages.forget());
        assert!(!usages.forget());
    }
}

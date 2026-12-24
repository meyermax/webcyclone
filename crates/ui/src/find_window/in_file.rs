//! Find Usages in File (N32, NV-44): the usages of the name at the caret are marked in the text in front until Escape, and
//! the note says how many there are. The language server knows them; without an answer the structure of the code does.

use rust_i18n::t;
use webcyclone_core::api::{positions::Lines, text::Range};

use super::usages;
use crate::{
    bell::{Inbox, answer_of},
    editor::{code_view::usages as marked, language::tools},
    window::State,
};

pub(super) struct Question {
    tab: u64,
    /// The version of the text that is asked about.
    version: u32,
    name: String,
    answer: Inbox<Vec<Range>>,
}

pub(super) fn ask(s: &mut State) {
    let Some((name, at)) = usages::name_at_the_caret(s) else {
        return;
    };
    let (Some(project), Some(tab)) = (&s.project, s.editor.front()) else {
        return;
    };
    let question = usages::Question::new(&project.calls, &tab.record(), at.range.start, &name);
    let answer = answer_of(project, &s.bell, question.found_in(at.path));
    s.find_window.in_file = Some(Question {
        tab: tab.id,
        version: tab.version,
        name,
        answer,
    });
}

/// The start of a frame. Whether something changed.
pub(super) fn poll(s: &mut State) -> bool {
    let answer = s.find_window.in_file.as_ref();
    let Some(found) = answer.and_then(|question| question.answer.drain().pop()) else {
        return false;
    };
    let Some(question) = s.find_window.in_file.take() else {
        return false;
    };
    // The person sees another text by now.
    let front = s.editor.front().map(|tab| (tab.id, tab.version));
    if front != Some((question.tab, question.version)) {
        return false;
    }
    let Some(tab) = s.editor.tab_mut(question.tab) else {
        return false;
    };
    if found.is_empty() {
        // It says itself that there are none.
        marked::keep_the_ones_at_the_caret(&mut s.editor);
        return true;
    }
    let lines = Lines::new(&tab.snapshot);
    let found = found
        .into_iter()
        .map(|range| lines.offsets(&tab.snapshot, range));
    let found: Vec<_> = found.collect();
    let count = found.len();
    marked::keep_these(tab, found);
    let name = question.name;
    let says = match count {
        1 => t!("find_usages.in_file_one", name = name),
        count => t!("find_usages.in_file_other", count = count, name = name),
    };
    let says = says.into_owned();
    tools::say(&mut s.editor, says);
    true
}

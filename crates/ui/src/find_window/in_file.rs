//! Find Usages in File (N32, NV-44): the usages of the name at the caret are marked in the text in front until Escape, and
//! the note says how many there are. The language server knows them: it is asked about the file alone first, which is
//! quick in a big project, then about the whole project; without an answer the structure of the code says them.

use rust_i18n::t;
use webcyclone_core::api::{code_insight::Highlight, positions::Lines, text::Range};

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
    let (calls, record, asked) = (project.calls.clone(), tab.record(), name.clone());
    let start = at.range.start;
    // Asked now, in the order of the events of documents.
    let in_the_file = calls.highlights(&record, start);
    let found = async move {
        let answer = match in_the_file {
            Ok(request) => request.await.ok().flatten(),
            Err(_) => None,
        };
        let said = answer.map(|answer| answer.value).unwrap_or_default();
        if !said.is_empty() {
            return in_order(said);
        }
        let question = usages::Question::new(&calls, &record, start, &asked);
        question.found_in(at.path).await
    };
    let answer = answer_of(project, &s.bell, found);
    s.find_window.in_file = Some(Question {
        tab: tab.id,
        version: tab.version,
        name,
        answer,
    });
}

/// The places that the server says about the file alone (docs/decisions/0194), in the order of the text.
fn in_order(said: Vec<Highlight>) -> Vec<Range> {
    let mut places: Vec<Range> = said.into_iter().map(|highlight| highlight.range).collect();
    places.sort_by_key(|range| range.start);
    places.dedup();
    places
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

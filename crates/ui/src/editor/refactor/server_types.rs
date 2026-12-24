//! The types that a refactoring asks the server for (N47, docs/decisions/0187): what it says about the names, by the
//! question of the hover. A refactoring goes on without the types that do not come in time.

use std::{collections::HashMap, sync::Arc, time::Duration};

use super::{code::Code, introduce::is_of, typed::type_in_a_hover};
use crate::editor::{Editor, News, text};

/// How long a refactoring waits for all of its types.
const TYPES_LIMIT: Duration = Duration::from_millis(1500);

/// The types that came, by the numbers that they were asked with.
pub type Types = HashMap<usize, String>;

/// A name whose type is asked.
pub struct Name {
    /// The caller knows the answer by it.
    pub of: usize,
    /// Where the name is in the text.
    pub range: std::ops::Range<usize>,
}

type Then = Box<dyn FnOnce(&mut Editor, &Types) + Send + Sync>;

/// What goes on when the types are there. A later question takes the place of an earlier one.
pub struct Waiting {
    question: u64,
    tab: u64,
    code: Arc<Code>,
    then: Then,
}

/// Asks for the types and goes on with the ones that came; the text has to be the same then.
pub fn ask(
    editor: &mut Editor,
    tab: u64,
    code: &Arc<Code>,
    names: Vec<Name>,
    then: impl FnOnce(&mut Editor, &Types) + Send + Sync + 'static,
) {
    let question = editor.parts.refactor.questions + 1;
    editor.parts.refactor.questions = question;
    editor.parts.refactor.waiting = Some(Waiting {
        question,
        tab,
        code: code.clone(),
        then: Box::new(then),
    });
    let record = editor.tab(tab).map(|tab| tab.record());
    let (Some(link), Some(record)) = (&editor.link, record) else {
        return heard(editor, question, &Types::new());
    };
    let requests = names.into_iter().filter_map(|name| {
        let position = text::position(&code.text, name.range.start);
        let request = link.calls.hover(&record, position).ok()?;
        Some((name.of, code.text[name.range].to_owned(), request))
    });
    let requests: Vec<_> = requests.collect();
    if requests.is_empty() {
        return heard(editor, question, &Types::new());
    }
    let (runtime, send) = (link.runtime.clone(), link.send.clone());
    link.runtime.spawn(Box::pin(async move {
        let mut types = Types::new();
        let asking = async {
            for (of, name, request) in requests {
                let answer = request.await.ok().flatten();
                let said = answer.and_then(|it| type_in_a_hover(&it.value.contents, &name));
                types.extend(said.map(|said| (of, said)));
            }
        };
        futures_lite::future::or(asking, runtime.timer(TYPES_LIMIT)).await;
        let _ = send.try_send(News::Types { question, types });
    }));
}

/// The types came, or the time for them is over.
pub(in crate::editor) fn heard(editor: &mut Editor, question: u64, types: &Types) {
    let waiting = &mut editor.parts.refactor.waiting;
    let Some(waiting) = waiting.take_if(|waiting| waiting.question == question) else {
        return;
    };
    if is_of(editor, waiting.tab, &waiting.code) {
        (waiting.then)(editor, types);
    }
}

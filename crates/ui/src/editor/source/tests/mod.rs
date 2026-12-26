//! The tests of what the editor does with the code (docs/decisions/0183): on `rune::Runtime` without a window, with the
//! provider of `language::sample` in a temporary project. Each has the number of its task.

mod aligning;
mod bulk;
mod cleanup;
mod create;
mod generate;
mod go_to_test;
mod imports;
mod prepared;
mod tidy;

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Diagnostics as _, Severity},
    text::Range,
};

use crate::{
    editor::language::{sample::PROVIDER, tests::text},
    testing::{settle, wait_until},
    window::State,
};

/// The place of the `nth` word in the text in front, from zero.
fn place(rt: &Runtime<State>, word: &str, nth: usize) -> Range {
    let text = text(rt);
    let (start, _) = text.match_indices(word).nth(nth).expect(word);
    let position = |offset| crate::editor::text::position(&text, offset);
    Range::new(position(start), position(start + word.len()))
}

/// An error of the server of TypeScript with the number of its message.
fn error(place: Range, code: &str) -> Diagnostic {
    Diagnostic {
        range: place,
        severity: Severity::Error,
        message: format!("TS{code}"),
        code: Some(code.into()),
        source: Some("ts".into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}

/// The provider says what is wrong in the text in front as it is now.
fn publish(rt: &mut Runtime<State>, found: Vec<Diagnostic>) {
    settle(rt, 1);
    let tab = rt.state.editor.front().expect("a document");
    let (name, version) = (tab.name.clone(), tab.version);
    let project = rt.state.project.as_ref().expect("a project");
    let diagnostics = &project.services.diagnostics;
    diagnostics
        .publish(PROVIDER.into(), name, Some(version), found)
        .expect("published");
    let marks = rt.state.editor.language.marks;
    wait_until(rt, "the window has them", |s| {
        s.editor.language.marks > marks
    });
    settle(rt, 2);
}

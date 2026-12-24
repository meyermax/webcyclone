//! Type-Matching Completion (E44, ED-125, docs/decisions/0181): of the names the provider gives, only the ones whose type
//! is the one the place expects. The provider is asked what the place expects and what each name is, as a person would
//! by Quick Documentation: a list does not say types. A task does it; the list opens when it is known.

use std::sync::Arc;

use webcyclone_core::{
    Answer, Calls,
    api::{
        documents::Document as Record,
        languages::{CompletionItem, CompletionList, SignatureHelp, SignatureReason, SymbolKind},
        positions,
        text::Position,
    },
};

use crate::editor::{
    templates::types::{self, Expected, Known},
    text,
};

/// Only the names that fit the type the place expects.
pub const TYPE_MATCHING: &str = "editor.type-matching-completion";

/// How many names are asked about: the ones nearest in the order of the provider.
const MOST: usize = 60;

/// The question about the place of the caret.
pub struct Asked {
    pub record: Record,
    pub text: Arc<str>,
    pub caret: usize,
    /// Where the word at the caret starts.
    pub start: usize,
    pub calls: Calls,
}

/// What fits.
pub struct Matching {
    /// The type the place expects; `None`: nothing says it.
    pub expected: Option<String>,
    pub answer: Option<Answer<CompletionList>>,
}

impl Asked {
    pub async fn matching(self) -> Matching {
        let expected = self.expected().await;
        let expected = expected.filter(|expected| !types::says_nothing(expected));
        let Some(expected) = expected else {
            return Matching {
                expected: None,
                answer: None,
            };
        };
        let position = text::position(&self.text, self.caret);
        let answer = match self.calls.complete(&self.record, position, None) {
            Ok(request) => request.await.ok().flatten(),
            Err(_) => None,
        };
        let answer = match answer {
            Some(answer) => Some(self.only(&expected, answer).await),
            None => None,
        };
        Matching {
            expected: Some(expected),
            answer,
        }
    }

    async fn expected(&self) -> Option<String> {
        match types::expected(&self.text, self.start)? {
            Expected::Type(expected) => Some(expected),
            Expected::OfName(at) => Some(self.known(at).await?.is),
            Expected::Argument => {
                let position = text::position(&self.text, self.caret);
                let reason = SignatureReason::Asked;
                let request = self.calls.signatures(&self.record, position, reason);
                parameter(&request.ok()?.await.ok()??.value)
            }
        }
    }

    /// What the provider says of the name at the byte.
    async fn known(&self, at: usize) -> Option<Known> {
        let position = text::position(&self.text, at);
        let request = self.calls.hover(&self.record, position).ok()?;
        types::said(&request.await.ok()??.value.contents)
    }

    async fn only(
        &self,
        expected: &str,
        mut answer: Answer<CompletionList>,
    ) -> Answer<CompletionList> {
        let typed = &self.text[self.start..self.caret];
        let mut asked = 0;
        let mut fit = Vec::new();
        for item in answer.value.items {
            if !crate::editor::language::completion::has_in_order(&item.label, typed) {
                continue;
            }
            let known = match of_a_value(&item) {
                Some(known) => Some(known),
                None if asked < MOST && has_a_type(item.kind) => match self.place(&item) {
                    Some(at) => {
                        asked += 1;
                        self.known(at).await
                    }
                    None => None,
                },
                None => None,
            };
            if known.is_some_and(|known| does_fit(expected, &known, item.kind)) {
                fit.push(item);
            }
        }
        answer.value.items = fit;
        // Nothing more is asked while the word is typed: the list would lose what it is about.
        answer.value.incomplete = false;
        answer
    }

    /// Where the name of an item stands in the text. The members of a value are not looked for: the same name after
    /// another value is another member.
    fn place(&self, item: &CompletionItem) -> Option<usize> {
        let is_a_member = self.text[..self.start].ends_with('.');
        (!is_a_member)
            .then(|| types::place_of(&self.text, &item.label, self.start))
            .flatten()
    }
}

/// The type of the active parameter.
fn parameter(help: &SignatureHelp) -> Option<String> {
    let signature = help.signatures.get(help.active_signature as usize)?;
    let last = signature.parameters.len().checked_sub(1)?;
    let active = (help.active_parameter? as usize).min(last);
    let span = &signature.parameters[active].label;
    let offset = |unit| positions::offset(&signature.label, Position::new(0, unit));
    types::of_parameter(signature.label.get(offset(span.start)..offset(span.end))?)
}

/// The type of what says it itself: a value of the language, or an item with its type beside.
fn of_a_value(item: &CompletionItem) -> Option<Known> {
    let is = |of: &str| {
        Some(Known {
            is: of.to_owned(),
            gives: None,
        })
    };
    match item.label.as_str() {
        value @ ("true" | "false" | "null" | "undefined") => is(value),
        _ => types::said(item.detail.as_deref()?),
    }
}

fn has_a_type(kind: SymbolKind) -> bool {
    use SymbolKind::{Constant, Function, Method, Property, Variable};
    matches!(kind, Variable | Constant | Property | Function | Method)
}

/// A name fits by its type; a function also by what it gives: it goes in with its parentheses.
fn does_fit(expected: &str, known: &Known, kind: SymbolKind) -> bool {
    let gives = known.gives.as_ref();
    let is_called = matches!(kind, SymbolKind::Function | SymbolKind::Method);
    types::fits(expected, &known.is)
        || is_called && gives.is_some_and(|gives| types::fits(expected, gives))
}

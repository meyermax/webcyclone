//! Type-Matching Completion (E44, ED-125, docs/decisions/0181): of the names the provider gives, only the ones whose type
//! is the one the place expects. The provider is asked what the place expects and what each name is, as a person would
//! by Quick Documentation, or for the details of the item, as the list does of the chosen one: a list does not say types.
//! A task does it; the list opens when it is known.
//!
//! The names of types are compared as they are written. Where that says no, the names are looked at closer ([`Types`]): an
//! alias is what it stands for, and a class or an interface is each of its parents too.

use std::{collections::HashMap, sync::Arc};

use webcyclone_core::{
    Answer, Calls,
    api::{
        documents::Document as Record,
        languages::{
            CompletionItem, CompletionList, SignatureHelp, SignatureReason, SymbolKind, Target,
        },
        positions,
        text::Position,
    },
    documents::DocumentService,
};

use super::parents;
use crate::editor::{
    templates::{
        member,
        types::{self, Expected, Known},
    },
    text,
};

/// Only the names that fit the type the place expects.
pub const TYPE_MATCHING: &str = "editor.type-matching-completion";

/// How many names are asked about: the ones nearest in the order of the provider.
const MOST: usize = 60;
/// How many names of types are looked at for one list, and how many aliases of aliases.
const MOST_TYPES: usize = 24;
const ALIASES: usize = 4;

/// The question about the place of the caret.
pub struct Asked {
    pub record: Record,
    pub text: Arc<str>,
    pub caret: usize,
    /// Where the word at the caret starts.
    pub start: usize,
    pub calls: Calls,
    /// The files that declare the types.
    pub documents: Option<DocumentService>,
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
        let mut types = Types::of(self, expected).await;
        for item in std::mem::take(&mut answer.value.items) {
            if !crate::editor::language::completion::has_in_order(&item.label, typed) {
                continue;
            }
            let at = (asked < MOST && has_a_type(item.kind))
                .then(|| self.place(&item))
                .flatten();
            let known = match of_a_value(&item) {
                Some(known) => Some(known),
                None if asked < MOST && has_a_type(item.kind) => {
                    asked += 1;
                    match at {
                        Some(at) => self.known(at).await,
                        None => self.resolved(&answer.provider, &item).await,
                    }
                }
                None => None,
            };
            if let Some(known) = known
                && types.does_fit(&known, item.kind, at).await
            {
                fit.push(item);
            }
        }
        answer.value.items = fit;
        // Nothing more is asked while the word is typed: the list would lose what it is about.
        answer.value.incomplete = false;
        answer
    }

    /// What the provider says of an item when it is asked for its details: a member of a value stands nowhere in the text.
    async fn resolved(&self, provider: &str, item: &CompletionItem) -> Option<Known> {
        let request = self
            .calls
            .resolve_completion(provider, &self.record, &item.data);
        types::said(request.ok()?.await.ok()?.detail.as_deref()?)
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

/// What is known of the types while one list is sifted: each name is asked about once.
struct Types<'a> {
    asked: &'a Asked,
    /// As it is written at the place, and with its aliases open.
    expected: String,
    opened: String,
    /// What the names stand for; `None`: for themselves.
    meanings: HashMap<String, Option<String>>,
    /// The parents of a type, as it is written, and how many times they were looked for.
    parents: HashMap<String, Vec<String>>,
    looked: usize,
}

impl<'a> Types<'a> {
    async fn of(asked: &'a Asked, expected: &str) -> Self {
        let mut types = Self {
            asked,
            expected: expected.to_owned(),
            opened: String::new(),
            meanings: HashMap::new(),
            parents: HashMap::new(),
            looked: 0,
        };
        types.opened = types.open(expected).await;
        types
    }

    /// A name fits by its type; a function also by what it gives: it goes in with its parentheses. `at`: where the name
    /// stands in the text.
    async fn does_fit(&mut self, known: &Known, kind: SymbolKind, at: Option<usize>) -> bool {
        let is_called = matches!(kind, SymbolKind::Function | SymbolKind::Method);
        let gives = known.gives.as_ref().filter(|_| is_called);
        let found = [Some(&known.is), gives];
        let found = || found.into_iter().flatten();
        if found().any(|one| types::fits(&self.expected, one)) {
            return true;
        }
        for one in found() {
            let one = self.open(one).await;
            if types::fits(&self.opened, &one) || self.is_under(&one, at).await {
                return true;
            }
        }
        false
    }

    /// The type with what its aliases stand for.
    async fn open(&mut self, code: &str) -> String {
        let mut code = code.to_owned();
        for _ in 0..ALIASES {
            let before = code.clone();
            for one in types::variants(&before) {
                let Some((name, _)) = types::named(&one).filter(|(name, _)| *name == one) else {
                    continue;
                };
                if !self.meanings.contains_key(name) && self.meanings.len() < MOST_TYPES {
                    let meaning = self.asked.meaning(name).await;
                    self.meanings.insert(name.to_owned(), meaning);
                }
                if let Some(Some(meaning)) = self.meanings.get(name) {
                    code = types::opened(&code, name, meaning);
                }
            }
            if code == before {
                break;
            }
        }
        code
    }

    /// Whether each type of a union is expected, or has a parent that is.
    async fn is_under(&mut self, found: &str, at: Option<usize>) -> bool {
        let variants = types::variants(found);
        // The provider knows the type of the name itself, but not which one of several.
        let at = at.filter(|_| variants.len() == 1);
        for one in &variants {
            if types::fits(&self.opened, one) {
                continue;
            }
            if types::named(one).is_none() {
                return false;
            }
            let known = self.parents.get(one);
            // Another name of the type may tell where it is declared when the first one did not.
            let is_known = known.is_some_and(|known| !known.is_empty() || at.is_none());
            if !is_known && self.looked < MOST_TYPES {
                self.looked += 1;
                let parents = self.asked.parents(one, at).await;
                self.parents.insert(one.clone(), parents);
            }
            let parents = self.parents.get(one).map(Vec::as_slice);
            let mut parents = parents.unwrap_or_default().iter();
            if !parents.any(|parent| types::fits(&self.opened, parent)) {
                return false;
            }
        }
        !variants.is_empty()
    }
}

impl Asked {
    /// What the name of a type stands for, asked about where it stands in the text.
    async fn meaning(&self, name: &str) -> Option<String> {
        let at = types::place_of(&self.text, name, self.start)?;
        let position = text::position(&self.text, at);
        let request = self.calls.hover(&self.record, position).ok()?;
        types::meaning(&request.await.ok()??.value.contents, name)
    }

    /// The parents of a type: the provider says where the type of the name at `at`, or the name of the type itself, is
    /// declared, and the text there says the rest.
    async fn parents(&self, one: &str, at: Option<usize>) -> Vec<String> {
        let Some(((name, arguments), documents)) = types::named(one).zip(self.documents.as_ref())
        else {
            return Vec::new();
        };
        let own = types::place_of(&self.text, name, self.start);
        let places = [(at, Target::TypeDefinition), (own, Target::Declaration)];
        for (at, target) in places {
            let Some(at) = at else {
                continue;
            };
            let position = text::position(&self.text, at);
            let Ok(request) = self.calls.locate(&self.record, position, target) else {
                continue;
            };
            let answer = request.await.ok().flatten();
            for place in answer.map(|answer| answer.value).unwrap_or_default() {
                let Some((text, at)) = parents::text_at(documents, &place).await else {
                    continue;
                };
                let found = member::ancestors(&text, name, at, arguments.clone());
                if !found.is_empty() {
                    return found;
                }
            }
        }
        Vec::new()
    }
}

//! The methods of the parents of a class in its body (E46, docs/decisions/0181): the provider says where a parent is
//! declared, its text says the signatures. A task does it after the list is shown; the methods come into the list when
//! they are known, in the place of the names the provider gave.

use std::sync::Arc;

use webcyclone_core::{
    Calls,
    api::{
        documents::{Document as Record, Documents as _},
        languages::{Location, Target},
    },
    documents::DocumentService,
};

use super::own;
use crate::editor::{
    Editor,
    language::{completion::Item, is_on},
    templates::{
        call::has_calls,
        member::{self, Declared, InClass},
    },
    text,
};

/// The setting: whether a method of a parent goes in with its signature and its body.
pub const METHOD_BODIES: &str = "editor.completion-method-bodies";

/// How many parents are read, the ones of the parents too: a chain that goes round ends.
const MOST: usize = 12;

/// A question about the parents of the class at the caret.
pub struct Asked {
    record: Record,
    text: Arc<str>,
    class: InClass,
    calls: Calls,
    documents: DocumentService,
}

/// The question, when the word that starts at `start` is the name of a member of a class with parents.
pub fn at(editor: &Editor, start: usize) -> Option<Asked> {
    let tab = editor.front()?;
    if !has_calls(&tab.language) || !is_on(editor, METHOD_BODIES) {
        return None;
    }
    let class = member::class_around(&tab.snapshot, start)?;
    if class.parents.is_empty() {
        return None;
    }
    let link = editor.link.as_ref()?;
    Some(Asked {
        record: tab.record(),
        text: tab.snapshot.clone(),
        class,
        calls: link.calls.clone(),
        documents: link.windows.shared()?.documents.clone(),
    })
}

/// The text of the file of a place, and the byte of the place in it.
pub(super) async fn text_at(
    documents: &DocumentService,
    place: &Location,
) -> Option<(String, usize)> {
    let text = match documents.text(place.path.clone()) {
        Some(open) => open.text,
        None => documents.read(place.path.clone()).await.ok()?,
    };
    let at = text::offset(&text, place.range.start);
    Some((text, at))
}

impl Asked {
    /// The methods of the parents that the class has not yet.
    pub(crate) async fn methods(self) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let mut names = self.class.own.clone();
        let mut left = MOST;
        for parent in &self.class.parents {
            let position = text::position(&self.text, parent.name.start);
            let asked = self
                .calls
                .locate(&self.record, position, Target::Declaration);
            let Ok(request) = asked else {
                return items;
            };
            let answer = request.await.ok().flatten();
            let places = answer.map(|answer| answer.value).unwrap_or_default();
            // The place of an interface may be several: the first one that can be read.
            for place in places {
                let Some((text, at)) = text_at(&self.documents, &place).await else {
                    continue;
                };
                let Some(declared) = member::declared(&text, at) else {
                    continue;
                };
                let name = &self.text[parent.name.clone()];
                let declared = declared.with_arguments(&parent.arguments);
                self.take(&text, name, declared, &mut names, &mut left, &mut items);
                break;
            }
        }
        items
    }

    /// The methods of a declaration and of its own parents in the same file, the nearest one of a name.
    fn take(
        &self,
        text: &str,
        name: &str,
        declared: Declared,
        names: &mut Vec<String>,
        left: &mut usize,
        items: &mut Vec<Item>,
    ) {
        *left = left.saturating_sub(1);
        let types = self.record.language.starts_with("typescript");
        for method in &declared.methods {
            if names.contains(&method.name) || !method.is_after(&self.class.typed) {
                continue;
            }
            names.push(method.name.clone());
            let template = method.template(&self.class.typed, types);
            items.push(own::method(
                &method.name,
                method.signature(),
                template,
                name,
            ));
        }
        for (parent, arguments) in &declared.parents {
            let place = member::declaration_of(text, parent).filter(|_| *left > 0);
            if let Some(above) = place.and_then(|at| member::declared(text, at)) {
                let above = above.with_arguments(arguments);
                self.take(text, parent, above, names, left, items);
            }
        }
    }
}

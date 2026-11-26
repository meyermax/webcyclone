// Added by The WebCyclone Authors, see third_party/README.md.
//! The completion menu while the next items are waited for.
//!
//! Every edit closes the menu and a typed word asks for new items, so the menu used to vanish with every
//! character until the answer came. What was shown for the characters before is good enough until then:
//! the items that still match stay, and accepting one takes what was typed meanwhile into account.

use std::{ops::Range, rc::Rc};

use gpui::Context;
use lsp_types::CompletionItem;
use ropey::Rope;

use super::completions::chars_eq_ignore_case;
use crate::input::{EditorMode, InputBaseState, RopeExt as _};

/// What the items of the menu are about.
#[derive(Clone, Debug, Default)]
pub(super) struct Origin {
    /// The text and the cursor the items were asked for.
    text: Rope,
    cursor: usize,
    /// The document they are good for: the same one, or the one after only a part of the word was typed
    /// at the cursor.
    revision: u64,
    len: usize,
}

impl InputBaseState<EditorMode> {
    /// The items of the menu are about the document as it is.
    pub(super) fn completions_arrived(&mut self) {
        let origin = Origin {
            text: self.text.clone(),
            cursor: self.cursor(),
            revision: self.document_revision,
            len: self.text.len(),
        };
        self.extras.context_menu_content.completion.origin = Some(Rc::new(origin));
    }

    /// Closes the menus as [`Self::hide_context_menu`] does, for an edit.
    pub(crate) fn hide_context_menu_for_edit(&mut self, cx: &mut Context<Self>) {
        let was_open = self.extras.context_menu_content.completion.open;
        self.hide_context_menu(cx);
        self.extras
            .context_menu_content
            .completion
            .closed_by_this_edit = was_open;
    }

    /// Opens the menu again after `typed` continued the word it is for, with the items that match `query`
    /// and until the items for it come. Does nothing if this edit did something else.
    pub(super) fn refine_completions(
        &mut self,
        start_offset: usize,
        typed: &str,
        query: &str,
        cx: &mut Context<Self>,
    ) {
        let revision = self.document_revision;
        let len = self.text.len();
        let menu = &mut self.extras.context_menu_content.completion;
        if !std::mem::take(&mut menu.closed_by_this_edit)
            || menu.trigger_start_offset != Some(start_offset)
            || typed.contains(char::is_whitespace)
        {
            return;
        }
        // One edit that only inserted what was typed: no brackets that close by themselves, no other
        // cursors, no selection that was replaced.
        let Some(origin) = menu.origin.as_deref().filter(|origin| {
            origin.revision.wrapping_add(1) == revision && origin.len + typed.len() == len
        }) else {
            return;
        };
        let origin = Origin {
            revision,
            len,
            ..origin.clone()
        };
        menu.items.retain(|item| matches(query, item));
        if menu.items.is_empty() {
            return;
        }
        menu.origin = Some(Rc::new(origin));
        menu.query = query.to_owned();
        menu.open = true;
        menu.bump();
        cx.notify();
    }

    /// The text of the items that were shown before the last characters were typed, if there are such
    /// characters.
    fn refined_origin(&self) -> Option<Rc<Origin>> {
        let origin = self.extras.context_menu_content.completion.origin.clone()?;
        let is_behind = origin.revision == self.document_revision && origin.cursor < self.cursor();
        is_behind.then_some(origin)
    }

    /// The place of an edit of an item, in the text as it is.
    pub(super) fn completion_edit_range(&self, range: &lsp_types::Range) -> Range<usize> {
        let Some(origin) = self.refined_origin() else {
            return self.text.position_to_offset(&range.start)
                ..self.text.position_to_offset(&range.end);
        };
        let typed = self.cursor() - origin.cursor;
        let start = origin.text.position_to_offset(&range.start);
        let end = origin.text.position_to_offset(&range.end);
        // Typed at the cursor of that time: a range that reached it has it all.
        let moved = |offset, is_moved| if is_moved { offset + typed } else { offset };
        moved(start, start > origin.cursor)..moved(end, end >= origin.cursor)
    }

    /// The end of the word an item without an edit replaces.
    pub(super) fn completion_word_end(&self, shown: usize) -> usize {
        self.refined_origin().map_or(shown, |_| self.cursor())
    }

    /// What an item inserts at the cursor, without what was typed of it meanwhile.
    pub(super) fn completion_insert_text<'a>(&self, insert_text: &'a str) -> &'a str {
        let typed = self
            .refined_origin()
            .map(|origin| self.text.slice(origin.cursor..self.cursor()).to_string());
        typed
            .and_then(|typed| insert_text.strip_prefix(typed.as_str()))
            .unwrap_or(insert_text)
    }
}

/// Whether the characters of `query` are in the item, in their order. The provider decides what fits; this
/// only keeps out what cannot.
fn matches(query: &str, item: &CompletionItem) -> bool {
    let has_query = |text: &str| {
        let mut characters = text.chars();
        query.chars().all(|wanted| {
            characters
                .by_ref()
                .any(|character| chars_eq_ignore_case(character, wanted))
        })
    };
    has_query(&item.label) || item.filter_text.as_deref().is_some_and(has_query)
}

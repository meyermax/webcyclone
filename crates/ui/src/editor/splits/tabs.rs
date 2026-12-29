//! The tabs of the splits in the editors (E26, UI-3, docs/decisions/0177). A document is one [`Tab`] of `Editor::tabs`,
//! with its text and its history; each other tab of it is a twin that is kept here. A command asks `Editor::tab` for
//! either of them by its number, and the one in front is always the document itself: when the person goes over to a twin,
//! the two change their numbers and what each of them shows ([`go_over`]).
//!
//! A number is thus a place of the window — an element, a caret, a scroll — and never moves to another split by itself.
//! What is about the document and holds a number for a while — a write that runs, an answer of a thread — finds the
//! document by [`Splits::document_of`].

use std::{collections::HashMap, mem};

use super::{
    layout::{GroupId, Layout, Side},
    settings::{self, wants},
    twin::View,
};
use crate::editor::{
    Conflict, Editor, Tab, bring_to_front, changes::Changes, follow_the_front, language, parts,
    requests::Where, tabs::strip::Rules,
};

/// What the splits keep for the window.
#[derive(Default)]
pub struct Splits {
    pub(super) layout: Layout,
    /// The tabs of documents that have more than one, but for the one that has the document.
    twins: Vec<Tab>,
    /// Where the document of a number is: from the number of a twin, or of a tab that closed, to another number of the
    /// same document, and so on to the one that has it, which is not here.
    numbers: HashMap<u64, u64>,
    /// The tabs of the last frame and where in the tree each of them was.
    pub(super) drawn: Vec<(String, u64)>,
}

/// What the splits keep for a tab.
#[derive(Default)]
pub struct InTab {
    /// The problems of a text that is seen but not the one the person works in, and the version they were asked for.
    problems: language::problems::Problems,
    marked: Option<u32>,
}

impl Splits {
    pub(in crate::editor) fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The tab that has the document of a tab; the tab itself for a view.
    pub(in crate::editor) fn document_of(&self, tab: u64) -> u64 {
        let mut tab = tab;
        while let Some(next) = self.numbers.get(&tab) {
            tab = *next;
        }
        tab
    }

    pub(in crate::editor) fn twin(&self, id: u64) -> Option<&Tab> {
        self.twins.iter().find(|twin| twin.id == id)
    }

    pub(in crate::editor) fn twins_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.twins.iter_mut()
    }

    pub(in crate::editor) fn twin_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.twins.iter_mut().find(|twin| twin.id == id)
    }

    /// Whether a tab is in front of its group: seen in the window.
    pub(in crate::editor) fn is_seen(&self, tab: u64) -> bool {
        let groups = self.layout.groups();
        groups.iter().any(|group| group.front() == Some(tab))
    }

    /// The tab of the same document in a group.
    fn tab_in(&self, group: GroupId, tab: u64) -> Option<u64> {
        let document = self.document_of(tab);
        let tabs = self.layout.group(group)?.tabs();
        let mut tabs = tabs.iter().copied();
        tabs.find(|tab| self.document_of(*tab) == document)
    }

    /// The document of `from` has the number `to` now.
    fn moved(&mut self, from: u64, to: u64) {
        self.numbers.remove(&to);
        self.numbers.insert(from, to);
    }

    /// The tab is in front of its group, where the person works from now on.
    pub(in crate::editor) fn show(&mut self, tab: u64) {
        self.layout.show(tab);
    }

    /// The splits of the last run instead of the only group there is; its tabs that they do not have come after theirs.
    pub(super) fn replace(&mut self, layout: Layout) {
        let was = mem::replace(&mut self.layout, layout);
        self.layout.rules = was.rules;
        self.layout.is_even = was.is_even;
        for tab in was.current().tabs() {
            self.layout.add(*tab);
        }
    }

    /// What the person chose for the bars.
    pub(in crate::editor) fn obey(&mut self, rules: Rules) {
        self.layout.rules = rules;
    }

    /// Whether the parts of nested splits are even from now on, after one is made or goes (ED-22).
    pub(in crate::editor) fn stay_even(&mut self, is_even: bool) {
        self.layout.is_even = is_even;
    }

    /// The tabs of every bar in the order of their names. Whether an order changed.
    pub(in crate::editor) fn sort(&mut self, name: impl Fn(u64) -> String) -> bool {
        self.layout.sort(name)
    }

    /// The tab is not a preview any more. Whether it was.
    pub(in crate::editor) fn keep(&mut self, tab: u64) -> bool {
        self.layout.keep_tab(tab)
    }

    /// The tab is pinned in its group, or not any more.
    pub(in crate::editor) fn pin(&mut self, tab: u64, is_pinned: bool) {
        self.layout.pin(tab, is_pinned);
    }

    pub(in crate::editor) fn is_pinned(&self, tab: u64) -> bool {
        let group = self
            .layout
            .group_of(tab)
            .and_then(|id| self.layout.group(id));
        group.is_some_and(|group| group.strip().is_pinned(tab))
    }

    /// The tab of a document was made: it comes to the end of the group the person works in.
    pub(in crate::editor) fn opened(&mut self, id: u64) {
        self.layout.add(id);
    }

    /// A document closed: nothing asks for its numbers any more.
    fn forget(&mut self, document: u64) {
        let known = mem::take(&mut self.numbers);
        let root = |mut tab: u64| {
            while let Some(next) = known.get(&tab) {
                tab = *next;
            }
            tab
        };
        self.numbers = known
            .iter()
            .filter(|(tab, _)| root(**tab) != document)
            .map(|(tab, next)| (*tab, *next))
            .collect();
    }
}

impl Editor {
    /// The groups with the names of their tabs, as `[a.ts* b.ts] | [b.ts*!]`: `*` is in front of its group, `!` is where
    /// the person works. For the tests.
    pub fn groups_shown(&self) -> String {
        self.parts.splits.layout.shape(&|id| {
            let view = self.views.iter().find(|tab| tab.id == id);
            let name = self.tab(id).map(|tab| tab.name.clone());
            name.or_else(|| view.map(|tab| tab.name()))
                .unwrap_or_else(|| format!("? {id}"))
        })
    }
}

impl Tab {
    fn view(&mut self) -> View<'_> {
        View {
            edit: &mut self.edit,
            caret_line: &mut self.caret_line,
            scroll: &mut self.scroll,
            near: &mut self.near,
            anchor: &mut self.anchor,
        }
    }

    /// Another tab of the document, which shows what this one does.
    fn twin(&mut self, id: u64) -> Self {
        let mut twin = Self {
            id,
            name: self.name.clone(),
            file: self.file.clone(),
            language: self.language.clone(),
            edit: rune::TextEdit::default(),
            version: self.version,
            snapshot: self.snapshot.clone(),
            saved: self.saved.clone(),
            format: self.format,
            indentation: self.indentation,
            on_disk: self.on_disk,
            conflict: self.conflict.clone(),
            saving: self.saving,
            unwritten: self.unwritten.clone(),
            writing: self.writing,
            lines: self.lines,
            caret_line: self.caret_line,
            scroll: Default::default(),
            changes: Changes::default(),
            anchor: self.anchor,
            near: Default::default(),
            parts: parts::OfTab::default(),
            told_selection: None,
            compared: Default::default(),
        };
        twin.view().show_as(&self.view());
        twin.changes.show(&self.changes);
        twin
    }

    /// A twin shows the document as it is now; whether it looks another way.
    fn follow_the_document(&mut self, document: &Self) -> bool {
        let mut changed = self.version != document.version;
        if changed {
            self.version = document.version;
            self.snapshot = document.snapshot.clone();
            self.lines = document.lines;
            let now = self.snapshot.clone();
            // What the parts keep by the places of the text is of each tab.
            if let Some(change) = self.view().follow(&now) {
                parts::edited(self, &change);
            }
        }
        changed |= take(&mut self.name, &document.name);
        changed |= take(&mut self.file, &document.file);
        changed |= take(&mut self.language, &document.language);
        changed |= take(&mut self.saved, &document.saved);
        changed |= take(&mut self.format, &document.format);
        changed |= take(&mut self.indentation, &document.indentation);
        changed |= take(&mut self.on_disk, &document.on_disk);
        changed |= take(&mut self.unwritten, &document.unwritten);
        self.saving = document.saving;
        self.writing = document.writing;
        if !is_same(&self.conflict, &document.conflict) {
            self.conflict.clone_from(&document.conflict);
            changed = true;
        }
        changed | self.changes.show(&document.changes)
    }
}

/// `mine` is as `other`; whether it was not.
fn take<T: PartialEq + Clone>(mine: &mut T, other: &T) -> bool {
    let differs = mine != other;
    if differs {
        mine.clone_from(other);
    }
    differs
}

/// Whether the bar of the tab says the same of both.
fn is_same(one: &Option<Conflict>, other: &Option<Conflict>) -> bool {
    match (one, other) {
        (None, None) | (Some(Conflict::Changed(_)), Some(Conflict::Changed(_))) => true,
        (Some(Conflict::NotText { reason }), Some(Conflict::NotText { reason: other })) => {
            reason == other
        }
        _ => false,
    }
}

/// The twins show their documents as they are now, after the edits of this frame. Whether one looks another way.
pub(super) fn follow(editor: &mut Editor) -> bool {
    let mut twins = mem::take(&mut editor.parts.splits.twins);
    let mut changed = false;
    for twin in &mut twins {
        let document = editor.parts.splits.document_of(twin.id);
        let mut documents = editor.tabs.iter();
        if let Some(document) = documents.find(|tab| tab.id == document) {
            changed |= twin.follow_the_document(document);
        }
    }
    editor.parts.splits.twins = twins;
    changed
}

/// Another tab of the document of the tab `of`, at the end of the group the person works in. A view has none.
pub(super) fn twin(editor: &mut Editor, of: u64) -> Option<u64> {
    follow_the_front(editor);
    let document = editor.parts.splits.document_of(of);
    let id = editor.next_id + 1;
    let tab = editor.tabs.iter_mut().find(|tab| tab.id == document)?;
    let twin = tab.twin(id);
    editor.next_id = id;
    let splits = &mut editor.parts.splits;
    splits.twins.push(twin);
    splits.numbers.insert(id, document);
    parts::opened(editor, id);
    Some(id)
}

/// The person goes over to the tab `id`: when it is a twin, the document comes to it with its text and its history, and
/// the twin stays where the document was.
pub(in crate::editor) fn go_over(editor: &mut Editor, id: u64) {
    if editor.parts.splits.twin(id).is_none() {
        return;
    }
    // Both have the same text then: what was typed since the last frame too.
    follow_the_front(editor);
    follow(editor);
    let from = editor.parts.splits.document_of(id);
    let Editor { tabs, parts, .. } = editor;
    let document = tabs.iter_mut().find(|tab| tab.id == from);
    let Some((document, twin)) = document.zip(parts.splits.twin_mut(id)) else {
        return;
    };
    document.changes.close_panel();
    document.view().change_places(&mut twin.view());
    mem::swap(&mut document.id, &mut twin.id);
    mem::swap(&mut document.parts, &mut twin.parts);
    mem::swap(&mut document.told_selection, &mut twin.told_selection);
    twin.edit.focused = false;
    renumber(editor, from, id);
}

/// What waits for something of the document by its number finds it by the new one.
fn renumber(editor: &mut Editor, from: u64, to: u64) {
    editor.parts.splits.moved(from, to);
    editor.groups.renumber(from, to);
    editor.leaving.renumber(from, to);
    let moved = |id: &mut u64| {
        if *id == from {
            *id = to;
        }
    };
    editor.closing_after_save.iter_mut().for_each(moved);
    if let Some(link) = &mut editor.link {
        if let Some(waiting) = link.waiting.remove(&from) {
            link.waiting.entry(to).or_default().extend(waiting);
        }
        link.again.iter_mut().for_each(|(id, _)| moved(id));
    }
}

/// The group where the file of a tab opens: the one the person works in; another one that has a tab of it, in front rather
/// than behind, when they want to go there (ED-22).
fn group_for(editor: &Editor, id: u64) -> GroupId {
    let splits = &editor.parts.splits;
    let current = splits.layout.current().id;
    if splits.tab_in(current, id).is_some() || !wants(editor, settings::TO_THE_OPEN_TAB) {
        return current;
    }
    let groups = splits.layout.groups().into_iter();
    let having = groups.filter_map(|group| Some((group, splits.tab_in(group.id, id)?)));
    let having: Vec<_> = having.collect();
    let in_front = having
        .iter()
        .find(|(group, tab)| group.front() == Some(*tab));
    in_front
        .or(having.first())
        .map_or(current, |(group, _)| group.id)
}

/// The tab of a document that comes to the front when it is asked for: the one of the group the person works in, as in
/// WebStorm, made when there is none ([`group_for`]), or the one of the split at the right. `is_new`: the tab was made for
/// this.
pub(in crate::editor) fn place(editor: &mut Editor, id: u64, to: Where, is_new: bool) -> u64 {
    let to_the_right = editor.parts.splits.layout.right_of_current();
    let there = match (to, to_the_right) {
        (Where::Here, _) if is_new => {
            editor.parts.splits.layout.show_new(id);
            return id;
        }
        (Where::Here, _) => return in_group(editor, group_for(editor, id), id),
        (Where::RightSplit, Some(right)) if !is_new => return in_group(editor, right, id),
        (Where::RightSplit, Some(right)) => {
            editor.parts.splits.layout.send(id, right);
            return id;
        }
        (Where::RightSplit, None) if is_new => id,
        (Where::RightSplit, None) => twin(editor, id).unwrap_or(id),
    };
    // The first tab of a window has nothing to be at the right of.
    editor.parts.splits.layout.split(there, Side::Right);
    there
}

/// The tab of a document in the group where its file opens ([`group_for`]), as the preview when it is made for this, and the preview whose
/// place it took: that one closes when this one is in front.
pub(in crate::editor) fn preview(editor: &mut Editor, id: u64, is_new: bool) -> (u64, Option<u64>) {
    let group = group_for(editor, id);
    if !is_new && let Some(there) = editor.parts.splits.tab_in(group, id) {
        return (there, None);
    }
    let there = match is_new {
        true => id,
        false => twin(editor, id).unwrap_or(id),
    };
    (there, editor.parts.splits.layout.show_preview(there))
}

/// The tab of the document of `id` in a group, made when there is none. A view, which has one tab, comes there.
pub(super) fn in_group(editor: &mut Editor, group: GroupId, id: u64) -> u64 {
    if let Some(there) = editor.parts.splits.tab_in(group, id) {
        return there;
    }
    let there = twin(editor, id).unwrap_or(id);
    editor.parts.splits.layout.send(there, group);
    there
}

/// The tab leaves its group for good; the one in front where the person works now, which has its document.
pub(in crate::editor) fn left(editor: &mut Editor, id: u64) -> Option<u64> {
    let layout = &mut editor.parts.splits.layout;
    layout.close(id);
    let front = layout.current().front();
    if let Some(front) = front {
        go_over(editor, front);
    }
    front
}

/// Closes a tab whose document has another one: nothing is lost, so nobody is asked. `false`: it is the only one.
pub(in crate::editor) fn close_one(editor: &mut Editor, id: u64) -> bool {
    let splits = &editor.parts.splits;
    let document = splits.document_of(id);
    if id == document {
        let mut twins = splits.twins.iter().map(|twin| twin.id);
        let Some(other) = twins.find(|twin| splits.document_of(*twin) == document) else {
            return false;
        };
        go_over(editor, other);
    }
    if editor.parts.splits.twin(id).is_none() {
        return false; // a tab that is closed already
    }
    editor.parts.splits.twins.retain(|twin| twin.id != id);
    if editor.closing == Some(id) {
        editor.closing = None;
    }
    let was_in_front = editor.front == Some(id);
    let front = left(editor, id);
    parts::closed(editor, id);
    if was_in_front {
        editor.front = None;
        if let Some(front) = front {
            bring_to_front(editor, front);
        }
    }
    editor.dirty = true;
    true
}

/// Closes every tab of a document but the one that has it, before the document itself goes.
pub(in crate::editor) fn close_twins(editor: &mut Editor, document: u64) {
    let splits = &editor.parts.splits;
    let twins = splits.twins.iter().map(|twin| twin.id);
    let twins: Vec<u64> = twins
        .filter(|twin| splits.document_of(*twin) == document)
        .collect();
    for twin in twins {
        close_one(editor, twin);
    }
}

/// The document of a tab is gone.
pub(in crate::editor) fn closed(editor: &mut Editor, id: u64) {
    let splits = &mut editor.parts.splits;
    if splits.document_of(id) == id {
        splits.forget(id);
    }
}

/// The groups that came together have one tab of a document each: the one in front, or the first one.
pub(super) fn one_tab_each(editor: &mut Editor) {
    let splits = &editor.parts.splits;
    let group = splits.layout.current();
    let mut kept: Vec<u64> = group.front().into_iter().collect();
    let mut more = Vec::new();
    for tab in group.tabs().iter().copied() {
        let document = splits.document_of(tab);
        let is_kept = |kept: &u64| *kept != tab && splits.document_of(*kept) == document;
        if kept.iter().any(is_kept) {
            more.push(tab);
        } else if !kept.contains(&tab) {
            kept.push(tab);
        }
    }
    for tab in more {
        close_one(editor, tab);
    }
}

/// The problems a tab shows: the ones of the document in front in each of its tabs, for another text its own.
pub(in crate::editor) fn problems_of<'a>(
    editor: &'a Editor,
    tab: &'a Tab,
) -> &'a language::problems::Problems {
    let document = editor.parts.splits.document_of(tab.id);
    match editor.front == Some(document) {
        true => &editor.language.problems,
        false => &tab.parts.splits.problems,
    }
}

/// The problems of these documents, or of all of them, may be others: the texts that are seen ask for them again.
pub(in crate::editor) fn diagnosed(editor: &mut Editor, is_about: impl Fn(&str) -> bool) {
    let twins = editor.parts.splits.twins.iter_mut();
    for tab in editor.tabs.iter_mut().chain(twins) {
        if is_about(&tab.name) {
            tab.parts.splits.marked = None;
        }
    }
}

/// Finds the problems of the texts that are seen in the other groups. Whether one shows others now.
pub(super) fn mark_the_others(editor: &mut Editor) -> bool {
    let layout = &editor.parts.splits.layout;
    if !layout.is_split() {
        return false;
    }
    let seen = layout
        .groups()
        .into_iter()
        .filter_map(|group| group.front());
    let seen: Vec<u64> = seen.collect();
    let mut changed = false;
    for id in seen {
        if Some(editor.parts.splits.document_of(id)) == editor.front {
            continue;
        }
        let Some(tab) = editor.tab(id) else {
            continue; // a view
        };
        let version = tab.version;
        if tab.parts.splits.marked == Some(version) {
            continue;
        }
        let found = language::problems::of(editor, tab);
        let Some(tab) = editor.tab_mut(id) else {
            continue;
        };
        let splits = &mut tab.parts.splits;
        splits.marked = Some(version);
        // Without an answer the ones of a text before stay until the next publication, as in front.
        if let Some(found) = found {
            changed |= splits.problems.differ(&found);
            splits.problems = found;
        }
    }
    changed
}

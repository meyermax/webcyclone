//! The splits between the runs of the program (REL-3, E26, docs/decisions/0177): which tabs were in which group, each with
//! a caret and a scroll of its own. The set of the projects writes and reads them (`crate::projects::session`).

use std::collections::HashSet;

use super::{
    super::{Editor, Tab},
    layout::{Kept, Layout},
    tabs,
};

/// What is kept of the splits; `None` without them. `of`: what is kept of a tab, `None` for one that does not come back.
pub(crate) fn kept<T>(editor: &Editor, of: &dyn Fn(&Tab) -> Option<T>) -> Option<Kept<T>> {
    let layout = editor.parts.splits.layout();
    let kept = layout.keep(&|id| of(editor.tab(id)?))?;
    matches!(kept, Kept::Division { .. }).then_some(kept)
}

/// The tabs of the documents in the order of the groups, one of a document: the one that has it.
pub(crate) fn documents(editor: &Editor) -> Vec<&Tab> {
    let mut seen = HashSet::new();
    let splits = &editor.parts.splits;
    let tabs = splits.layout().groups().into_iter();
    let documents = tabs.flat_map(|group| group.tabs().iter().map(|tab| splits.document_of(*tab)));
    documents
        .filter(|document| seen.insert(*document))
        .filter_map(|document| editor.tab(document))
        .collect()
}

/// The groups come back with the documents that are open. `name`: the file of what was kept of a tab, `show`: puts its
/// caret and its scroll. Tabs the splits do not know stay in the group where the person works; the splits the person made
/// meanwhile stay as they are. The tab in front where the person worked, for the one who calls to bring there.
pub(crate) fn put_back<T>(
    editor: &mut Editor,
    kept: Kept<T>,
    name: &dyn Fn(&T) -> &str,
    show: &dyn Fn(&mut Editor, u64, &T),
) -> Option<u64> {
    if editor.parts.splits.layout().is_split() {
        return None;
    }
    let mut taken = HashSet::new();
    let layout = Layout::restore(kept, &mut |place: T| {
        let document = editor.named(name(&place))?.id;
        let id = match taken.insert(document) {
            true => document,
            false => tabs::twin(editor, document)?,
        };
        show(editor, id, &place);
        Some(id)
    });
    let front = layout.current().front();
    editor.parts.splits.replace(layout);
    front
}

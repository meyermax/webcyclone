//! The one way the commands of the parts change the text of a tab (docs/decisions/0175): one step of undo, the caret where
//! the command puts it and in sight. What must hold for every such change — a text that an input method composes in is
//! left alone, a file that is not the person's own is asked about — is here once. The plugins hear of the change with the
//! next frame, as of what is typed.

use std::ops::Range;

use rune::Caret;

use super::{
    Editor,
    kinds::protection::{self, Wanted},
    sight, tab,
};

/// Makes the edits — ranges of the text of the field as it is now, which do not overlap — and selects `selection`, the
/// anchor and the caret in the text after them; without it the carets and the selections move with the text around them.
/// `false`: nothing was changed.
pub fn make(
    editor: &mut Editor,
    id: u64,
    edits: &[(Range<usize>, String)],
    selection: Option<(usize, usize)>,
) -> bool {
    let caret = selection.map(|(anchor, caret)| Caret::selection(anchor, caret));
    make_with_carets(editor, id, edits, caret.as_slice())
}

/// [`make`] with every caret that is there after the edits, in the text after them, the main one first; with none of them
/// the carets and the selections move with the text around them.
pub fn make_with_carets(
    editor: &mut Editor,
    id: u64,
    edits: &[(Range<usize>, String)],
    carets: &[Caret],
) -> bool {
    // Of the tabs of a document the one in front has its text and its history; the others follow it.
    let id = editor.parts.splits.document_of(id);
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    if edits.is_empty() || tab.is_composing() {
        return false;
    }
    // A file of a library changes after the person said so: the edits are made then (E22).
    if protection::asks(editor, id, |tab| Wanted::Edits {
        text: tab.edit.text.clone(),
        edits: edits.to_vec(),
        carets: carets.to_vec(),
    }) {
        return false;
    }
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let moved = match carets.is_empty() && tab.edit.has_extra_carets() {
        true => moved(&tab.edit.carets(), edits),
        false => Vec::new(),
    };
    tab::apply(&mut tab.edit, edits);
    let carets = if moved.is_empty() { carets } else { &moved };
    if let [main, others @ ..] = carets {
        tab.edit.set_carets(*main, others.iter().copied());
    }
    sight::want(editor, id);
    editor.touched();
    true
}

/// Where the carets are after the edits.
fn moved(carets: &[Caret], edits: &[(Range<usize>, String)]) -> Vec<Caret> {
    let mut edits = edits.to_vec();
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let at = |offset: usize| tab::moved(offset, &edits);
    let carets = carets.iter();
    carets
        .map(|caret| Caret::selection(at(caret.anchor), at(caret.focus)))
        .collect()
}

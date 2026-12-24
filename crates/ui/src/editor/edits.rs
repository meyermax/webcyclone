//! The one way the commands of the parts change the text of a tab (docs/decisions/0175): one step of undo, the caret where
//! the command puts it and in sight. What must hold for every such change — a text that an input method composes in is
//! left alone — is here once. The plugins hear of the change with the next frame, as of what is typed.

use std::ops::Range;

use super::{Editor, sight, tab};

/// Makes the edits — ranges of the text of the field as it is now, which do not overlap — and selects `selection`, the
/// anchor and the caret in the text after them; without it the caret and the selection move with the text around them.
/// `false`: nothing was changed.
pub fn make(
    editor: &mut Editor,
    id: u64,
    edits: &[(Range<usize>, String)],
    selection: Option<(usize, usize)>,
) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    if edits.is_empty() || tab.is_composing() {
        return false;
    }
    tab::apply(&mut tab.edit, edits);
    if let Some((anchor, caret)) = selection {
        tab.edit.set_selection(anchor, caret);
    }
    sight::want(editor, id);
    editor.touched();
    true
}

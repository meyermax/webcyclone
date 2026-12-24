//! What a choice in the completion list puts at several carets (E42, ED-123, docs/decisions/0179). Which places it
//! replaces is in [`super::completion`]; this is the side of the editors.

use std::ops::Range;

use rune::Caret;

use super::completion::{after_the_calls, elsewhere};
use crate::editor::{
    Editor,
    completion::{Put, heard},
    edits, sight, tab,
};

/// Puts what was chosen at every caret, in one step of undo with the `others` (the imports). `range` is what goes at the
/// main caret. Each caret is then at the first place to fill in, between the parentheses of a call, or after the text;
/// Tab goes through the places of a template of one caret only.
pub fn at_every_caret(
    editor: &mut Editor,
    id: u64,
    range: Range<usize>,
    put: &Put,
    others: Vec<(Range<usize>, String)>,
) -> bool {
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    let mut places = vec![range];
    places.extend(elsewhere(&tab.edit.text, &tab.edit.carets(), &places[0]));
    let text = put.text();
    let mut all = others;
    all.extend(places.iter().map(|place| (place.clone(), text.to_owned())));
    all.sort_by_key(|(place, _)| place.start);
    let first = first_place(put);
    let carets = places.iter().map(|place| {
        let start = tab::moved(place.end, &all) - text.len();
        Caret::selection(start + first.start, start + first.end)
    });
    let carets: Vec<_> = carets.collect();
    if !edits::make_with_carets(editor, id, &all, &carets) {
        return false;
    }
    heard(editor, id);
    if let Some(tab) = editor.tab_mut(id) {
        let snapshot = tab.snapshot.clone();
        tab.parts.completion.stops.edited(&all, snapshot);
    }
    true
}

/// Where a caret goes in what was put, in bytes of its text.
fn first_place(put: &Put) -> Range<usize> {
    match put {
        Put::Text(text) => text.len()..text.len(),
        Put::Places(_, out) => {
            let first = out.stops.first().and_then(|places| places.first());
            first.cloned().unwrap_or(out.end..out.end)
        }
    }
}

/// The call that was just put at every caret has no parameters: each caret goes after its parentheses, if nothing was
/// typed there.
pub fn leave_the_empty_calls(editor: &mut Editor, id: u64) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let Some(after) = after_the_calls(&tab.edit.text, &tab.edit.carets()) else {
        return false;
    };
    let Some((main, others)) = after.split_first() else {
        return false;
    };
    tab.edit.set_carets(*main, others.iter().copied());
    sight::want(editor, id);
    editor.touched();
    true
}

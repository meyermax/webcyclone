//! Next and Previous Method (NV-10, ED-67, N27, docs/decisions/0185): the caret goes to the name of the next function,
//! method or class of the document. The symbols are the ones of the window Structure when it has them, else the provider
//! of the language is asked, and the caret goes when it answers, if the person is still there.

use webcyclone_core::api::{languages::SymbolKind, text::Position};

use super::{
    UserPlace,
    structure::Symbols,
    symbols::{Above, SymbolTree},
};
use crate::{
    editor::{history, language::ask::Question},
    window::State,
};

/// Where the caret goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Next,
    Previous,
}

/// The symbols on their way, and from where the person wants to go.
pub(super) struct Asking {
    question: Question,
    way: Way,
    place: UserPlace,
}

/// The name before or after the caret of what the reference takes as a method: functions, and the types they are in.
fn target(tree: &SymbolTree, caret: Position, way: Way) -> Option<Position> {
    let is_a_method = |kind: SymbolKind| {
        matches!(
            kind,
            SymbolKind::Function
                | SymbolKind::Method
                | SymbolKind::Constructor
                | SymbolKind::Class
                | SymbolKind::Interface
        )
    };
    let names = (0..tree.own()).map(|index| tree.symbol(index));
    let names = names.filter(|symbol| is_a_method(symbol.kind));
    let names = names.map(|symbol| symbol.selection.start);
    match way {
        Way::Next => names.filter(|start| *start > caret).min(),
        Way::Previous => names.filter(|start| *start < caret).max(),
    }
}

/// The commands. The last one counts when the provider is slow.
pub(super) fn go(s: &mut State, way: Way) {
    history::look_now(&mut s.editor);
    let Some(place) = super::user_place(s) else {
        return;
    };
    let Some(structure) = &mut s.navigation.structure else {
        return;
    };
    match structure.symbols_of(&place.document) {
        Some(tree) => {
            s.navigation.method = None;
            go_in(s, &tree, &place, way);
        }
        None => {
            let question = structure.ask_once(&place.document, Above::Hidden);
            s.navigation.method = Some(Asking {
                question,
                way,
                place,
            });
        }
    }
}

fn go_in(s: &mut State, tree: &SymbolTree, place: &UserPlace, way: Way) {
    if let Some(target) = target(tree, place.caret, way) {
        history::go_in_front(&mut s.editor, target);
    }
}

/// The symbols that came. Whether the caret may have moved.
pub(super) fn take(s: &mut State, answers: &[(u64, Symbols)]) -> bool {
    let is_answered = |asking: &mut Asking| answers.iter().any(|(id, _)| asking.question.is(*id));
    let Some(asking) = s.navigation.method.take_if(is_answered) else {
        return false;
    };
    let mut found = answers.iter().filter(|(id, _)| asking.question.is(*id));
    let tree = found.next().and_then(|(_, symbols)| symbols.tree());
    // The person went on meanwhile: the caret is where they put it.
    let is_there = super::user_place(s).as_ref() == Some(&asking.place);
    let Some(tree) = tree.filter(|_| is_there) else {
        return false;
    };
    go_in(s, tree, &asking.place, asking.way);
    true
}

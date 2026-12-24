//! File Structure (NAV-7): the symbols of the document in front, each as deep as it is inside of others. Typing leaves
//! the ones that match and the ones they are inside of; Enter puts the caret on the name. It opens at once and shows the
//! symbols when the provider answers (AR-4); the ones the window Structure has are not asked for again.

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    api::{languages::Location, search::SearchTarget, text::Range},
    fuzzy_score,
};

use super::{UserPlace, icon_of, structure::Symbols, symbols::SymbolTree};
use crate::{
    editor::language::ask::Question,
    palettes::{self, Decor, Kind, Row, Target, matched},
    window::State,
};

/// What a palette is when it is File Structure.
#[derive(Default)]
pub struct FileStructure {
    place: Option<UserPlace>,
    pub symbols: Symbols,
    /// The question on its way; it is cancelled when the palette closes.
    asking: Option<Question>,
}

/// Opens File Structure for the document in front; one that is open stays as it is.
pub fn open(s: &mut State, tx: &mut Tx) {
    if palettes::is_open(s, Kind::FileStructure) {
        return;
    }
    let place = super::user_place(s);
    let Some(structure) = &mut s.navigation.structure else {
        return;
    };
    let (symbols, asking) = match &place {
        None => (Symbols::Nothing, None),
        Some(place) => match structure.symbols_of(&place.document) {
            Some(tree) => {
                let version = place.document.version;
                (Symbols::Found { version, tree }, None)
            }
            None => {
                let asking = structure.ask_once(&place.document);
                (Symbols::Asking, Some(asking))
            }
        },
    };
    palettes::open_structure(
        s,
        FileStructure {
            place,
            symbols,
            asking,
        },
        tx,
    );
}

/// The symbols that came for the palette. Whether it changed.
pub fn poll(s: &mut State) -> bool {
    let Some(structure) = &mut s.navigation.structure else {
        return false;
    };
    let answers = structure.answers();
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    let mut changed = false;
    for (id, symbols) in answers {
        let structure = &mut palette.structure;
        if structure
            .asking
            .as_ref()
            .is_some_and(|asking| asking.is(id))
        {
            structure.asking = None;
            structure.symbols = symbols;
            changed = true;
        }
    }
    if changed {
        palettes::refresh(s, true);
    }
    changed
}

/// The rows for a query, and the one to highlight: every symbol without a query, the one with the caret highlighted;
/// else the ones that match and the ones they are inside of, the best match highlighted.
pub(crate) fn rows(structure: &FileStructure, query: &str) -> (Vec<Row>, Option<usize>) {
    let (Some(tree), Some(place)) = (structure.symbols.tree(), &structure.place) else {
        return (Vec::new(), None);
    };
    let query = query.trim();
    if query.is_empty() {
        let rows = (0..tree.len()).map(|index| row(tree, index, place, query, false));
        let rows: Vec<Row> = rows.collect();
        let highlighted = tree.innermost(place.caret).unwrap_or(0);
        return (rows, (!tree.is_empty()).then_some(highlighted));
    }
    let scores: Vec<Option<i32>> = (0..tree.len())
        .map(|index| fuzzy_score(query, &tree.symbol(index).name))
        .collect();
    let mut is_shown = vec![false; tree.len()];
    for index in (0..tree.len()).filter(|&index| scores[index].is_some()) {
        let mut around = Some(index);
        while let Some(symbol) = around.filter(|&symbol| !is_shown[symbol]) {
            is_shown[symbol] = true;
            around = tree.parent(symbol);
        }
    }
    let shown: Vec<usize> = (0..tree.len()).filter(|&index| is_shown[index]).collect();
    // The first of the best ones.
    let best = (0..tree.len())
        .filter_map(|index| Some((scores[index]?, index)))
        .min_by_key(|(score, index)| (std::cmp::Reverse(*score), *index));
    let highlighted = best.and_then(|(_, best)| shown.iter().position(|&index| index == best));
    let rows = shown
        .into_iter()
        .map(|index| row(tree, index, place, query, scores[index].is_none()));
    (rows.collect(), highlighted)
}

/// The row of a symbol: `is_around` a match, it is shown for where the match is.
fn row(tree: &SymbolTree, index: usize, place: &UserPlace, query: &str, is_around: bool) -> Row {
    let symbol = tree.symbol(index);
    Row {
        label: symbol.name.clone(),
        matches: match is_around {
            true => Vec::new(),
            false => matched(query, &symbol.name),
        },
        detail: symbol.detail.clone(),
        keys: None,
        available: true,
        group: None,
        // The start of the name: the editor remembers where the caret was (NAV-7).
        target: Target::Found(SearchTarget::Location(Location {
            path: place.document.path.clone(),
            range: Range::at(symbol.selection.start),
        })),
        decor: Decor {
            depth: tree.depth(index),
            icon: Some(icon_of(symbol.kind)),
            faint: is_around,
            struck: false,
            code: None,
        },
    }
}

/// What the palette says instead of the rows.
pub(crate) fn note(structure: &FileStructure, query: &str) -> Option<String> {
    let Some(tree) = structure.symbols.tree() else {
        return structure.symbols.note();
    };
    Some(match tree.is_empty() || query.trim().is_empty() {
        true => t!("structure.no_symbols").into_owned(),
        false => t!("file_structure.nothing").into_owned(),
    })
}

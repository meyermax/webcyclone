//! File Structure (NAV-7): the symbols of the document in front, each as deep as it is inside of others. Typing leaves
//! the ones that match and the ones they are inside of; Enter puts the caret on the name. It opens at once and shows the
//! symbols when the provider answers (AR-4); the ones the window Structure has are not asked for again.

use std::sync::Arc;

use rune::{El, TextStyle, Tx, TxHandler, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{languages::Location, search::SearchTarget, text::Range},
    fuzzy_score,
    line_changes::Group,
};

use webcyclone_view_api::{Says as _, UI_TEXT_SIZE};

use super::{
    UserPlace, icon_of,
    options::{LIST_BY_NAME, LIST_INHERITED, ListOptions, NARROW},
    signs::{self, Signs},
    structure::{Symbols, detail_of},
    symbols::{Above, SymbolTree},
};
use crate::{
    editor::{code_view::settings, language::ask::Question},
    palettes::{self, Decor, Kind, Row, Target, matched},
    tool_windows::check_box,
    window::State,
};

/// The key context of its field: there the keys that opened it turn the members from above (NV-83).
pub const CONTEXT: &str = "file-structure";

/// What a palette is when it is File Structure.
#[derive(Default)]
pub struct FileStructure {
    place: Option<UserPlace>,
    pub symbols: Symbols,
    pub options: ListOptions,
    /// The lines of the document that changed, as they were when the palette opened: nobody types into it since.
    changed: Vec<Group>,
    /// The question on its way; it is cancelled when the palette closes.
    asking: Option<Question>,
}

/// Opens File Structure for the document in front. The keys of one that is open bring what the types have from above, or
/// take it away (NV-83).
pub fn open(s: &mut State, tx: &mut Tx) {
    if palettes::is_open(s, Kind::FileStructure) {
        return switch(s, LIST_INHERITED);
    }
    let place = super::user_place(s);
    let options = ListOptions::read(s);
    let changed = place
        .as_ref()
        .map(|place| signs::groups_of(s, &place.document.path));
    let changed = changed.unwrap_or_default().to_vec();
    let Some(structure) = &mut s.navigation.structure else {
        return;
    };
    let (symbols, asking) = match &place {
        None => (Symbols::Nothing, None),
        Some(place) => match structure.symbols_of(&place.document) {
            Some(tree) if tree.above() == options.above() => {
                let version = place.document.version;
                (Symbols::Found { version, tree }, None)
            }
            tree => {
                let asking = structure.ask_once(&place.document, options.above());
                let version = place.document.version;
                // Its own symbols are known, or on their way too.
                let own = tree.map(|tree| Arc::new(tree.with_members(Vec::new(), Above::Hidden)));
                let own = own.map(|tree| Symbols::Found { version, tree });
                (own.unwrap_or(Symbols::Asking), Some(asking))
            }
        },
    };
    palettes::open_structure(
        s,
        FileStructure {
            place,
            symbols,
            options,
            changed,
            asking,
        },
        tx,
    );
}

/// The symbols that came for the palette. Whether it changed.
pub(super) fn take(s: &mut State, answers: Vec<(u64, Symbols)>) -> bool {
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
            if symbols.is_whole(structure.options.above()) {
                structure.asking = None;
            }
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
/// else the ones that match and the ones they are inside of, the best match highlighted. Without Narrow Down on Typing
/// all of them stay (NV-83, N37).
pub(crate) fn rows(structure: &FileStructure, query: &str) -> (Vec<Row>, Option<usize>) {
    let (Some(tree), Some(place)) = (structure.symbols.tree(), &structure.place) else {
        return (Vec::new(), None);
    };
    let query = query.trim();
    let options = structure.options;
    let order = options.order().of_all(tree);
    if query.is_empty() {
        let rows = order.iter();
        let rows = rows.map(|&index| row(structure, tree, index, place, query, false));
        let rows: Vec<Row> = rows.collect();
        let with_caret = tree.innermost(place.caret);
        let highlighted = with_caret.and_then(|at| order.iter().position(|&index| index == at));
        return (rows, (!tree.is_empty()).then_some(highlighted.unwrap_or(0)));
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
    let is_there = |&index: &usize| options.keeps_all || is_shown[index];
    let shown: Vec<usize> = order.into_iter().filter(is_there).collect();
    // The first of the best ones.
    let scored = shown.iter().enumerate();
    let best = scored
        .filter_map(|(row, &index)| Some((scores[index]?, row)))
        .min_by_key(|(score, row)| (std::cmp::Reverse(*score), *row));
    let highlighted = best.map(|(_, row)| row);
    let rows = shown.into_iter().map(|index| {
        row(
            structure,
            tree,
            index,
            place,
            query,
            scores[index].is_none(),
        )
    });
    (rows.collect(), highlighted)
}

/// The row of a symbol: `is_around` a match, it is shown for where the match is.
fn row(
    structure: &FileStructure,
    tree: &SymbolTree,
    index: usize,
    place: &UserPlace,
    query: &str,
    is_around: bool,
) -> Row {
    let symbol = tree.symbol(index);
    let own = (place.document.path.clone(), symbol.selection.start);
    let (path, start) = tree.place(index, &place.document.path).unwrap_or(own);
    Row {
        label: symbol.name.clone(),
        matches: match is_around {
            true => Vec::new(),
            false => matched(query, &symbol.name),
        },
        detail: detail_of(tree, index),
        keys: None,
        available: true,
        group: None,
        // The start of the name: the editor remembers where the caret was (NAV-7).
        target: Target::Found(SearchTarget::Location(Location {
            path,
            range: Range::at(start),
        })),
        decor: Decor {
            depth: tree.depth(index),
            icon: Some(icon_of(symbol.kind).into()),
            faint: is_around,
            signs: Some(Signs::of(tree, index, &structure.changed)),
            ..Decor::default()
        },
    }
}

/// The key of a check box of File Structure: the one of its setting.
pub fn option_key(setting: &str) -> String {
    format!("file-structure-option-{setting}")
}

/// The check boxes under the query (NV-83, N37): what they say stays for the next time.
pub(crate) fn options_row(s: &State) -> El {
    let palette = s.palettes.open.as_ref();
    let now = palette.map_or_else(ListOptions::default, |open| open.structure.options);
    rune::row()
        .key("file-structure-options")
        .w_full()
        .px(16.)
        .py(6.)
        .gap(16.)
        .center_y()
        .child(option(
            s,
            LIST_BY_NAME,
            t!("structure.options.alphabetically").into_owned(),
            now.by_name,
        ))
        .child(option(
            s,
            LIST_INHERITED,
            t!("file_structure.inherited").into_owned(),
            now.inherited,
        ))
        .child(option(
            s,
            NARROW,
            t!("file_structure.narrow_down").into_owned(),
            !now.keeps_all,
        ))
}

fn option(s: &State, setting: &'static str, title: String, is_on: bool) -> El {
    let look = &s.look;
    let words = text(title.clone())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.muted());
    rune::row()
        .key(option_key(setting))
        .role("checkbox")
        .label(title)
        .says_checked(is_on)
        .gap(6.)
        .center_y()
        .keyboard_focus_only()
        .on_press(TxHandler::new(move |s: &mut State, _: &mut Tx| {
            switch(s, setting);
        }))
        .child(check_box(is_on, look).a11y_hidden())
        .child(words.a11y_hidden())
}

/// Turns an option of File Structure; the rows follow at once.
fn switch(s: &mut State, setting: &'static str) {
    settings::toggle(s, setting);
    let options = ListOptions::read(s);
    if let Some(palette) = &mut s.palettes.open {
        let open = &mut palette.structure;
        let is_another = open.options.above() != options.above();
        open.options = options;
        if is_another
            && let Some(place) = &open.place
            && let Some(structure) = &mut s.navigation.structure
        {
            open.asking = Some(structure.ask_once(&place.document, options.above()));
        }
    }
    palettes::refresh(s, true);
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

//! What the window Structure and File Structure show and in which order (NV-83, NV-84, NV-85, N37,
//! docs/decisions/0186). Each switch is a setting: it is the same in the next run and for every document.

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        languages::SymbolKind,
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::{
    STRUCTURE, STRUCTURE_OPTIONS,
    symbols::{Above, SymbolTree},
};
use crate::{
    editor::code_view::menu::{self, Line, Menu, Place},
    tool_windows::action_key,
    window::State,
};

pub const BY_VISIBILITY: &str = "navigation.structure-sort-by-visibility";
pub const BY_NAME: &str = "navigation.structure-sort-alphabetically";
pub const FIELDS: &str = "navigation.structure-fields";
/// What the types have from the types above them, and whether it is under the names of those.
pub const INHERITED: &str = "navigation.structure-inherited";
pub const GROUPED: &str = "navigation.structure-group-inherited";
/// The caret goes to the symbol that a person selects in the window.
pub const TO_SOURCE: &str = "navigation.structure-autoscroll-to-source";
/// The window selects the symbol with the caret.
pub const FROM_SOURCE: &str = "navigation.structure-autoscroll-from-source";
/// The same for File Structure, which has its own order.
pub const LIST_BY_NAME: &str = "navigation.file-structure-sort-alphabetically";
pub const LIST_INHERITED: &str = "navigation.file-structure-inherited";
/// Typing hides what does not match; off, it only moves the highlight.
pub const NARROW: &str = "navigation.file-structure-narrow-down";

/// The settings with what they are at first and the keys of their descriptions.
const SETTINGS: [(&str, bool, &str); 10] = [
    (
        BY_VISIBILITY,
        false,
        "structure.settings.sort_by_visibility",
    ),
    (BY_NAME, false, "structure.settings.sort_alphabetically"),
    (FIELDS, true, "structure.settings.fields"),
    (INHERITED, false, "structure.settings.inherited"),
    (GROUPED, false, "structure.settings.group_inherited"),
    (TO_SOURCE, false, "structure.settings.autoscroll_to_source"),
    (
        FROM_SOURCE,
        true,
        "structure.settings.autoscroll_from_source",
    ),
    (
        LIST_BY_NAME,
        false,
        "file_structure.settings.sort_alphabetically",
    ),
    (LIST_INHERITED, false, "file_structure.settings.inherited"),
    (NARROW, true, "file_structure.settings.narrow_down"),
];

pub(super) fn contributions() -> impl Iterator<Item = Contribution> {
    SETTINGS.iter().map(|(key, is_on, description)| {
        Setting {
            key: (*key).into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(*is_on),
            description_key: (*description).into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    })
}

fn is_on(settings: &SettingsStore, key: &str) -> bool {
    matches!(settings.get(key.into()), Ok(Value::Boolean(true)))
}

/// The order of the symbols of a level and which of them are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub by_visibility: bool,
    pub by_name: bool,
    pub fields: bool,
}

/// As the provider gave them.
impl Default for Order {
    fn default() -> Self {
        Self {
            by_visibility: false,
            by_name: false,
            fields: true,
        }
    }
}

impl Order {
    /// The symbols of a level, by their places in the tree.
    pub fn of(&self, tree: &SymbolTree, level: &[usize]) -> Vec<usize> {
        // A field with symbols of its own, such as a function, stays.
        let is_shown = |&index: &usize| {
            self.fields
                || tree.symbol(index).kind != SymbolKind::Property
                || !tree.children(index).is_empty()
        };
        let mut shown: Vec<usize> = level.iter().copied().filter(is_shown).collect();
        if self.by_visibility || self.by_name {
            // The ones that are the same stay in the order of the text.
            shown.sort_by_cached_key(|&index| {
                let visibility = self.by_visibility.then(|| tree.visibility(index));
                let name = self.by_name.then(|| tree.symbol(index).name.to_lowercase());
                (visibility, name)
            });
        }
        shown
    }

    /// All the symbols, each before the ones inside of it.
    pub fn of_all(&self, tree: &SymbolTree) -> Vec<usize> {
        let mut all = Vec::with_capacity(tree.len());
        let mut next = self.of(tree, tree.top());
        next.reverse();
        while let Some(index) = next.pop() {
            all.push(index);
            let inside = self.of(tree, tree.children(index));
            next.extend(inside.into_iter().rev());
        }
        all
    }
}

/// How the window Structure is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub order: Order,
    pub above: Above,
    pub to_source: bool,
    pub from_source: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            order: Order::default(),
            above: Above::Hidden,
            to_source: false,
            from_source: true,
        }
    }
}

impl Options {
    pub fn read(settings: &SettingsStore) -> Self {
        Self {
            order: Order {
                by_visibility: is_on(settings, BY_VISIBILITY),
                by_name: is_on(settings, BY_NAME),
                fields: is_on(settings, FIELDS),
            },
            above: match (is_on(settings, INHERITED), is_on(settings, GROUPED)) {
                (false, _) => Above::Hidden,
                (true, false) => Above::Shown,
                (true, true) => Above::Grouped,
            },
            to_source: is_on(settings, TO_SOURCE),
            from_source: is_on(settings, FROM_SOURCE),
        }
    }
}

/// How File Structure is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListOptions {
    pub by_name: bool,
    pub inherited: bool,
    /// Every symbol stays while a person types.
    pub keeps_all: bool,
}

impl ListOptions {
    pub fn read(s: &State) -> Self {
        let Some(project) = &s.project else {
            return Self::default();
        };
        Self {
            by_name: is_on(&project.settings, LIST_BY_NAME),
            inherited: is_on(&project.settings, LIST_INHERITED),
            keeps_all: !is_on(&project.settings, NARROW),
        }
    }

    pub fn above(&self) -> Above {
        match self.inherited {
            true => Above::Shown,
            false => Above::Hidden,
        }
    }

    pub fn order(&self) -> Order {
        Order {
            by_name: self.by_name,
            ..Order::default()
        }
    }
}

/// View Options of the window Structure: the menu under its button.
pub(super) fn open_menu(s: &mut State, tx: &mut Tx) {
    let switch = |title: String, key| menu::switch(s, title, key);
    let lines = vec![
        Line::Title(t!("structure.options.sort").into_owned()),
        switch(
            t!("structure.options.by_visibility").into_owned(),
            BY_VISIBILITY,
        ),
        switch(t!("structure.options.alphabetically").into_owned(), BY_NAME),
        Line::Separator,
        Line::Title(t!("structure.options.show").into_owned()),
        switch(t!("structure.options.fields").into_owned(), FIELDS),
        switch(t!("structure.options.inherited").into_owned(), INHERITED),
        switch(t!("structure.options.grouped").into_owned(), GROUPED),
        Line::Separator,
        switch(t!("structure.options.to_source").into_owned(), TO_SOURCE),
        switch(
            t!("structure.options.from_source").into_owned(),
            FROM_SOURCE,
        ),
    ];
    let under = Place::Under(action_key(STRUCTURE, STRUCTURE_OPTIONS));
    menu::open_of_window(s, STRUCTURE, Menu::new(under, lines), tx);
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        languages::DocumentSymbol,
        text::{Position, Range},
    };

    use super::*;

    const TEXT: &str = "\
class Menu {
  private zoom() {}
  open() {}
  #items = 1;
  protected Close() {}
  @Input({ private: true }) label = '';
  handler = () => { const inner = 1; };
}
";

    fn tree() -> SymbolTree {
        let symbol = |name: &str, kind, depth, line: u32, at: u32| {
            let end = if line == 0 { 7 } else { line };
            DocumentSymbol {
                name: name.into(),
                detail: None,
                kind,
                depth,
                range: Range::new(
                    Position::new(line, 2 * depth.min(1)),
                    Position::new(end, 40),
                ),
                selection: Range::at(Position::new(line, at)),
            }
        };
        let symbols = vec![
            symbol("Menu", SymbolKind::Class, 0, 0, 6),
            symbol("zoom", SymbolKind::Method, 1, 1, 10),
            symbol("open", SymbolKind::Method, 1, 2, 2),
            symbol("#items", SymbolKind::Property, 1, 3, 2),
            symbol("Close", SymbolKind::Method, 1, 4, 12),
            symbol("label", SymbolKind::Property, 1, 5, 28),
            symbol("handler", SymbolKind::Property, 1, 6, 2),
            symbol("inner", SymbolKind::Constant, 2, 6, 26),
        ];
        SymbolTree::of_text(symbols, TEXT)
    }

    fn names(order: Order) -> Vec<String> {
        let tree = tree();
        let level = order.of(&tree, tree.children(0)).into_iter();
        level.map(|index| tree.symbol(index).name.clone()).collect()
    }

    #[test]
    fn n37_nv84_a_level_is_sorted_by_name_by_visibility_and_by_both() {
        let order = Order::default();
        let as_written = ["zoom", "open", "#items", "Close", "label", "handler"];
        assert_eq!(names(order), as_written);
        let by_name = Order {
            by_name: true,
            ..order
        };
        let sorted = ["#items", "Close", "handler", "label", "open", "zoom"];
        assert_eq!(names(by_name), sorted, "the case does not matter");
        let by_visibility = Order {
            by_visibility: true,
            ..order
        };
        let sorted = ["open", "label", "handler", "Close", "zoom", "#items"];
        assert_eq!(names(by_visibility), sorted);
        let by_both = Order {
            by_name: true,
            ..by_visibility
        };
        let sorted = ["handler", "label", "open", "Close", "#items", "zoom"];
        assert_eq!(names(by_both), sorted);
    }

    #[test]
    fn n37_nv84_without_fields_only_the_ones_with_symbols_inside_stay() {
        let order = Order {
            fields: false,
            ..Order::default()
        };
        assert_eq!(names(order), ["zoom", "open", "Close", "handler"]);
    }

    #[test]
    fn n37_nv83_the_list_has_each_symbol_before_the_ones_inside_of_it() {
        let tree = tree();
        let order = Order {
            by_name: true,
            ..Order::default()
        };
        let all = order.of_all(&tree).into_iter();
        let all: Vec<&str> = all.map(|index| tree.symbol(index).name.as_str()).collect();
        let sorted = [
            "Menu", "#items", "Close", "handler", "inner", "label", "open", "zoom",
        ];
        assert_eq!(all, sorted);
    }
}

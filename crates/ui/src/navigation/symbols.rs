//! The symbols of a document as a tree: what File Structure and the window Structure show. A provider gives a flat list,
//! each symbol before the ones inside it, with how deep it is (`languages.wit`). The model is the one of `main`
//! (`crates/ui/src/navigation/symbols.rs`).

use std::collections::HashMap;

use webcyclone_core::api::{languages::DocumentSymbol, positions, text::Position};

/// Who sees a symbol, as its text says: the first ones come first in Sort by Visibility (NV-84, N37).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Visibility {
    #[default]
    Public,
    Protected,
    Private,
}

impl Visibility {
    /// The words before the name in its line say it: the contract has no visibility. What is in the brackets of a
    /// decorator is not about the symbol.
    fn of(symbol: &DocumentSymbol, lines: &[&str]) -> Self {
        if symbol.name.starts_with('#') {
            return Self::Private;
        }
        let name = symbol.selection.start;
        let Some(line) = lines.get(name.line as usize) else {
            return Self::Public;
        };
        let start = symbol.range.start;
        let from = match start.line == name.line {
            true => positions::offset(line, Position::new(0, start.character)),
            false => 0,
        };
        let to = positions::offset(line, Position::new(0, name.character));
        let before = line.get(from..to).unwrap_or_default();
        let before = before.rsplit(')').next().unwrap_or_default();
        let mut words = before.split_whitespace();
        words
            .find_map(|word| match word {
                "private" => Some(Self::Private),
                "protected" => Some(Self::Protected),
                _ => None,
            })
            .unwrap_or_default()
    }
}

/// The symbols, with their parents and ids. Nothing here draws or asks anybody.
#[derive(Debug, Default)]
pub struct SymbolTree {
    symbols: Vec<DocumentSymbol>,
    /// How deep each one is: the depth of the provider where it is possible.
    depths: Vec<usize>,
    parents: Vec<Option<usize>>,
    top: Vec<usize>,
    children: Vec<Vec<usize>>,
    ids: Vec<String>,
    by_id: HashMap<String, usize>,
    /// Empty when the text is not known: all are public then.
    visibility: Vec<Visibility>,
    /// What each one says before its body (NV-86); empty when the text is not known.
    declarations: Vec<String>,
}

impl SymbolTree {
    /// A symbol deeper than one below the one before it is taken as one below it: the list says what it is
    /// inside of only by its order.
    pub fn new(symbols: Vec<DocumentSymbol>) -> Self {
        let count = symbols.len();
        let mut tree = Self {
            depths: Vec::with_capacity(count),
            parents: Vec::with_capacity(count),
            top: Vec::new(),
            children: vec![Vec::new(); count],
            ids: Vec::with_capacity(count),
            by_id: HashMap::with_capacity(count),
            visibility: Vec::new(),
            declarations: Vec::new(),
            symbols,
        };
        // The symbols that the next one may be inside of, the deepest last.
        let mut around: Vec<usize> = Vec::new();
        for index in 0..count {
            let wanted = tree.symbols[index].depth as usize;
            around.truncate(wanted);
            let parent = around.last().copied();
            let siblings = match parent {
                Some(parent) => &mut tree.children[parent],
                None => &mut tree.top,
            };
            siblings.push(index);
            tree.depths.push(around.len());
            tree.parents.push(parent);
            let id = tree.id_of(index, parent);
            tree.by_id.insert(id.clone(), index);
            tree.ids.push(id);
            around.push(index);
        }
        tree
    }

    /// The symbols of a text, which says who sees them. It reads the whole text: not for the main thread.
    pub fn of_text(symbols: Vec<DocumentSymbol>, text: &str) -> Self {
        let mut tree = Self::new(symbols);
        let lines: Vec<&str> = text.split('\n').collect();
        let symbols = tree.symbols.iter();
        tree.visibility = symbols
            .map(|symbol| Visibility::of(symbol, &lines))
            .collect();
        tree.declarations = super::signs::declarations(&tree.symbols, text);
        tree
    }

    pub fn visibility(&self, index: usize) -> Visibility {
        self.visibility.get(index).copied().unwrap_or_default()
    }

    pub fn declaration(&self, index: usize) -> &str {
        self.declarations.get(index).map_or("", String::as_str)
    }

    /// The kind and the name, after the id of the parent; the same ones once more get a number. Ids stay
    /// when the text changes elsewhere, so the window keeps what is expanded and selected.
    fn id_of(&self, index: usize, parent: Option<usize>) -> String {
        let symbol = &self.symbols[index];
        let own = format!("{:?}:{}", symbol.kind, symbol.name);
        let mut id = match parent {
            Some(parent) => format!("{}\u{0}{own}", self.ids[parent]),
            None => own,
        };
        let base = id.clone();
        let mut repeated = 1;
        while self.by_id.contains_key(&id) {
            repeated += 1;
            id = format!("{base}\u{0}{repeated}");
        }
        id
    }

    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    pub fn symbol(&self, index: usize) -> &DocumentSymbol {
        &self.symbols[index]
    }

    pub fn depth(&self, index: usize) -> usize {
        self.depths[index]
    }

    pub fn id(&self, index: usize) -> &str {
        &self.ids[index]
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    pub fn top(&self) -> &[usize] {
        &self.top
    }

    pub fn children(&self, index: usize) -> &[usize] {
        &self.children[index]
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        self.parents[index]
    }

    /// The deepest symbol whose range has the caret; of two with the caret at their border, the one that
    /// starts there.
    pub fn innermost(&self, caret: Position) -> Option<usize> {
        let mut found: Option<usize> = None;
        for (index, symbol) in self.symbols.iter().enumerate() {
            let range = symbol.range;
            if range.start <= caret && caret <= range.end {
                let is_deeper = found.is_none_or(|found| self.depths[index] >= self.depths[found]);
                if is_deeper {
                    found = Some(index);
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{languages::SymbolKind, text::Range};

    use super::*;

    fn symbol(name: &str, kind: SymbolKind, depth: u32, lines: (u32, u32)) -> DocumentSymbol {
        let range = Range::new(Position::new(lines.0, 0), Position::new(lines.1, 1));
        DocumentSymbol {
            name: name.into(),
            detail: None,
            kind,
            depth,
            range,
            selection: Range::new(range.start, range.start),
        }
    }

    fn sample() -> SymbolTree {
        SymbolTree::new(vec![
            symbol("Menu", SymbolKind::Class, 0, (0, 9)),
            symbol("open", SymbolKind::Method, 1, (1, 3)),
            symbol("items", SymbolKind::Property, 2, (2, 2)),
            symbol("close", SymbolKind::Method, 1, (4, 8)),
            symbol("open", SymbolKind::Method, 1, (9, 9)),
            symbol("main", SymbolKind::Function, 0, (10, 12)),
            // Says it is two deeper than `main`: one deeper is what the order can tell.
            symbol("inner", SymbolKind::Variable, 2, (11, 11)),
        ])
    }

    #[test]
    fn rs1_nav7_the_flat_list_with_depths_is_a_tree() {
        let tree = sample();
        assert_eq!(tree.top(), [0, 5]);
        assert_eq!(tree.children(0), [1, 3, 4]);
        assert_eq!(tree.children(1), [2]);
        assert_eq!(tree.children(5), [6]);
        assert_eq!(tree.depth(6), 1);
        assert_eq!(tree.parent(2), Some(1));
        assert_eq!(tree.parent(5), None);
    }

    #[test]
    fn rs1_ui2_ids_are_stable_and_unique() {
        let tree = sample();
        let ids: Vec<&str> = (0..tree.len()).map(|index| tree.id(index)).collect();
        let unique: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "{ids:?}");
        assert_eq!(tree.find(tree.id(4)), Some(4));
        assert!(tree.id(4).starts_with(tree.id(0)));
        // A symbol added above leaves the ids of the others as they were.
        let mut symbols = vec![symbol("first", SymbolKind::Constant, 0, (0, 0))];
        symbols.extend((0..tree.len()).map(|index| tree.symbol(index).clone()));
        let other = SymbolTree::new(symbols);
        assert_eq!(other.id(4), tree.id(3));
        assert_eq!(other.id(5), tree.id(4));
    }

    #[test]
    fn rs1_ui2_the_caret_is_in_the_deepest_symbol_around_it() {
        let tree = sample();
        assert_eq!(tree.innermost(Position::new(2, 0)), Some(2));
        assert_eq!(tree.innermost(Position::new(3, 0)), Some(1));
        assert_eq!(tree.innermost(Position::new(8, 1)), Some(3));
        assert_eq!(
            tree.innermost(Position::new(9, 0)),
            Some(4),
            "where `open` starts"
        );
        assert_eq!(tree.innermost(Position::new(13, 0)), None);
    }
}

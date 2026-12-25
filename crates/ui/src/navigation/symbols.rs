//! The symbols of a document as a tree: what File Structure and the window Structure show. A provider gives a flat list,
//! each symbol before the ones inside it, with how deep it is (`languages.wit`). The model is the one of `main`
//! (`crates/ui/src/navigation/symbols.rs`).

use std::collections::HashMap;

use webcyclone_core::api::{
    code_insight::{self, Member},
    languages::{DocumentSymbol, Location, SymbolKind},
    positions,
    text::Position,
};

/// Who sees a symbol, as its text says: the first ones come first in Sort by Visibility (NV-84, N37).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Visibility {
    #[default]
    Public,
    Protected,
    Private,
}

impl From<code_insight::Visibility> for Visibility {
    fn from(said: code_insight::Visibility) -> Self {
        match said {
            code_insight::Visibility::Public => Self::Public,
            code_insight::Visibility::Protected => Self::Protected,
            code_insight::Visibility::Private => Self::Private,
        }
    }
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

/// Whether a type has the members that come from the types above it (NV-83, NV-84), and how: among its own ones, or
/// under the types that declare them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Above {
    #[default]
    Hidden,
    Shown,
    Grouped,
}

/// What a row is besides the symbols of the document.
#[derive(Clone, Debug, PartialEq)]
enum Other {
    /// A member from a type above, and where that type declares it.
    Member { of_type: String, place: Location },
    /// The type above that the members under it are of.
    Type,
}

/// The symbols, with their parents and ids. Nothing here draws or asks anybody.
#[derive(Debug, Default)]
pub struct SymbolTree {
    /// The ones of the document, then the ones of `others`.
    symbols: Vec<DocumentSymbol>,
    others: Vec<Other>,
    /// What was asked for, by the places of the types among the symbols: the next tree of the document shows the same
    /// until its answers come.
    from_above: Vec<(usize, Vec<Member>)>,
    above: Above,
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
            others: Vec::new(),
            from_above: Vec::new(),
            above: Above::Hidden,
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

    /// The same document with the members that its types have from above; `found` has the place of each type.
    pub fn with_members(&self, found: Vec<(usize, Vec<Member>)>, above: Above) -> Self {
        let own = self.own();
        let mut tree = Self::new(self.symbols[..own].to_vec());
        let known = |list: usize| list.min(own);
        tree.visibility = self.visibility[..known(self.visibility.len())].to_vec();
        tree.visibility.resize(own, Visibility::default());
        tree.declarations = self.declarations[..known(self.declarations.len())].to_vec();
        tree.declarations.resize(own, String::new());
        tree.above = above;
        for (index, members) in &found {
            tree.put(*index, members);
        }
        tree.from_above = found;
        tree
    }

    /// The same with what the tree before it had from above, until the answers for this one come.
    pub fn as_before(&self, before: &Self) -> Self {
        let found = before.from_above.iter().filter_map(|(index, members)| {
            let index = self.find(before.id(*index)).filter(|&it| it < self.own())?;
            Some((index, members.clone()))
        });
        self.with_members(found.collect(), before.above)
    }

    fn put(&mut self, of: usize, members: &[Member]) {
        if self.above == Above::Hidden {
            return;
        }
        let mut groups: HashMap<&str, usize> = HashMap::new();
        for member in members {
            let parent = match (self.above, groups.get(member.of_type.as_str()).copied()) {
                (Above::Grouped, Some(group)) => group,
                (Above::Grouped, None) => {
                    let symbol = symbol_of(&member.of_type, SymbolKind::Class, &member.location);
                    let group = self.add(of, symbol, Other::Type);
                    groups.insert(&member.of_type, group);
                    group
                }
                _ => of,
            };
            let other = Other::Member {
                of_type: member.of_type.clone(),
                place: member.location.clone(),
            };
            let symbol = symbol_of(&member.name, member.kind, &member.location);
            let index = self.add(parent, symbol, other);
            self.visibility[index] = member.visibility.into();
            self.declarations[index].clone_from(&member.signature);
        }
    }

    fn add(&mut self, parent: usize, symbol: DocumentSymbol, other: Other) -> usize {
        let index = self.symbols.len();
        self.symbols.push(symbol);
        self.others.push(other);
        self.depths.push(self.depths[parent] + 1);
        self.parents.push(Some(parent));
        self.children.push(Vec::new());
        self.children[parent].push(index);
        self.visibility.push(Visibility::default());
        self.declarations.push(String::new());
        let id = self.id_of(index, Some(parent));
        self.by_id.insert(id.clone(), index);
        self.ids.push(id);
        index
    }

    pub fn above(&self) -> Above {
        self.above
    }

    /// How many symbols are the ones of the document: the first ones.
    pub fn own(&self) -> usize {
        self.symbols.len() - self.others.len()
    }

    /// The classes and the interfaces of the document.
    pub fn types(&self) -> impl Iterator<Item = usize> {
        let is_a_type = |&index: &usize| {
            matches!(
                self.symbols[index].kind,
                SymbolKind::Class | SymbolKind::Interface
            )
        };
        (0..self.own()).filter(is_a_type)
    }

    fn other(&self, index: usize) -> Option<&Other> {
        self.others.get(index.checked_sub(self.own())?)
    }

    /// The type above that declares a member; `None` for a symbol of the document.
    pub fn declared_by(&self, index: usize) -> Option<&str> {
        match self.other(index)? {
            Other::Member { of_type, .. } => Some(of_type),
            Other::Type => None,
        }
    }

    /// Where a symbol is, in the document at `path` or where the type above declares it; a type that others are under is
    /// nowhere.
    pub fn place(&self, index: usize, path: &str) -> Option<(String, Position)> {
        Some(match self.other(index) {
            None => (path.to_owned(), self.symbols[index].selection.start),
            Some(Other::Member { place, .. }) => (place.path.clone(), place.range.start),
            Some(Other::Type) => return None,
        })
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
        for (index, symbol) in self.symbols[..self.own()].iter().enumerate() {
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

/// A symbol of another document: its range is there.
fn symbol_of(name: &str, kind: SymbolKind, place: &Location) -> DocumentSymbol {
    DocumentSymbol {
        name: name.to_owned(),
        detail: None,
        kind,
        depth: 0,
        range: place.range,
        selection: place.range,
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Range;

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

    fn member(name: &str, of_type: &str, line: u32) -> Member {
        Member {
            name: name.into(),
            kind: SymbolKind::Method,
            location: Location {
                path: "src/base.ts".into(),
                range: Range::at(Position::new(line, 2)),
            },
            of_type: of_type.into(),
            visibility: code_insight::Visibility::Protected,
            is_static: false,
            is_abstract: false,
            signature: format!("protected {name}(): void"),
        }
    }

    /// N37, NV-83, NV-84: the members from above are after the own ones of their type, or under the types that declare
    /// them; they are nowhere in the document, so the caret is never in one.
    #[test]
    fn n37_nv84_the_members_from_above() {
        let tree = sample();
        assert_eq!(tree.types().collect::<Vec<_>>(), [0]);
        let found = || {
            let members = [
                ("move", "Panel", 2),
                ("draw", "View", 1),
                ("hide", "Panel", 3),
            ];
            vec![(
                0,
                members
                    .map(|(name, of, line)| member(name, of, line))
                    .to_vec(),
            )]
        };
        let names = |tree: &SymbolTree, level: &[usize]| {
            let names = level.iter().map(|&index| tree.symbol(index).name.clone());
            names.collect::<Vec<_>>()
        };
        let shown = tree.with_members(found(), Above::Shown);
        let inside = ["open", "close", "open", "move", "draw", "hide"];
        assert_eq!(names(&shown, shown.children(0)), inside);
        let moved = shown.children(0)[3];
        assert_eq!(shown.declared_by(moved), Some("Panel"));
        assert_eq!(shown.visibility(moved), Visibility::Protected);
        assert_eq!(shown.declaration(moved), "protected move(): void");
        let place = ("src/base.ts".to_owned(), Position::new(2, 2));
        assert_eq!(shown.place(moved, "src/menu.ts"), Some(place));
        let own = ("src/menu.ts".to_owned(), Position::new(1, 0));
        assert_eq!(shown.place(1, "src/menu.ts"), Some(own));
        assert_eq!(
            (shown.own(), shown.depth(moved), shown.parent(moved)),
            (7, 1, Some(0))
        );
        for line in 0..12 {
            let at = Position::new(line, 2);
            assert_eq!(shown.innermost(at), tree.innermost(at), "{line}");
        }

        let grouped = tree.with_members(found(), Above::Grouped);
        let inside = ["open", "close", "open", "Panel", "View"];
        assert_eq!(names(&grouped, grouped.children(0)), inside);
        let panel = grouped.children(0)[3];
        assert_eq!(names(&grouped, grouped.children(panel)), ["move", "hide"]);
        assert_eq!(grouped.place(panel, "src/menu.ts"), None);

        // A tree of a newer text has them by the ids of its types; without the type they are gone.
        let next = sample().as_before(&shown);
        assert_eq!(
            names(&next, next.children(0)),
            names(&shown, shown.children(0))
        );
        let other = SymbolTree::new(vec![symbol("main", SymbolKind::Function, 0, (0, 2))]);
        assert_eq!(other.as_before(&shown).len(), 1);
        let hidden = shown.with_members(Vec::new(), Above::Hidden);
        assert_eq!((hidden.len(), hidden.above()), (7, Above::Hidden));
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

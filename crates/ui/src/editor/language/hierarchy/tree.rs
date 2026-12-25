//! The trees of the window Hierarchy, without the window and the provider (N28, NV-38, NV-39, NV-41, NV-191,
//! docs/decisions/0186): what is known of each, one level at a time, what of it is shown and what is to be asked.

use std::collections::HashMap;

use rust_i18n::t;
use webcyclone_core::api::{
    code_insight::{CallDirection, Hierarchy, HierarchyItem, TypeDirection, TypeMethod},
    icons::Icon,
    languages::{Location, SymbolKind},
    positions,
    text::{Position, Range, Span},
    tool_windows::TreeNode,
};
use webcyclone_view_api::{ContentTab, ContentTabs};

use crate::editor::{
    kinds::foreign::is_foreign,
    source::go_to_test::is_test,
    structure::{self, ScopeKind, Structure},
    text,
};

/// The id of the row that says something in place of a level.
const NOTE: &str = "note";
/// Expand All stops at so many rows: the tree of a small function may be as large as the project.
const UNFOLDED: usize = 1_000;

/// What a tree is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Who calls a function.
    Callers,
    /// Whom it calls.
    Callees,
    /// The classes above a class in one line, and everything below it.
    Class,
    /// The same, with what each class does with a method (NV-40).
    Method,
    /// What a type extends and implements.
    Supertypes,
    /// What extends and implements it.
    Subtypes,
    /// What a file imports.
    Imports,
    /// The files that import it.
    Importers,
}

impl View {
    /// The trees of a function or of a type, in the order of the menu; without a hierarchy of a language the ones of a
    /// file. An interface may have several ones above it, so there is no line to it.
    pub fn of(hierarchy: Option<Hierarchy>, base: &HierarchyItem) -> &'static [Self] {
        match hierarchy {
            None => &[Self::Imports, Self::Importers],
            Some(Hierarchy::Calls) => &[Self::Callers, Self::Callees],
            Some(Hierarchy::Types) if base.kind == SymbolKind::Class => {
                &[Self::Class, Self::Supertypes, Self::Subtypes]
            }
            Some(Hierarchy::Types) => &[Self::Subtypes, Self::Supertypes],
        }
    }

    /// What the provider of the language is asked; `None`: the tree is of files, and nobody is.
    pub fn hierarchy(self) -> Option<Hierarchy> {
        match self {
            Self::Callers | Self::Callees => Some(Hierarchy::Calls),
            Self::Class | Self::Method | Self::Supertypes | Self::Subtypes => {
                Some(Hierarchy::Types)
            }
            Self::Imports | Self::Importers => None,
        }
    }

    fn is_of_files(self) -> bool {
        self.hierarchy().is_none()
    }

    pub fn name(self) -> String {
        let name = match self {
            Self::Callers => t!("editor.code_view.hierarchy.callers"),
            Self::Callees => t!("editor.code_view.hierarchy.callees"),
            Self::Class => t!("editor.code_view.hierarchy.class"),
            Self::Method => t!("editor.code_view.hierarchy.method"),
            Self::Supertypes => t!("editor.code_view.hierarchy.supertypes"),
            Self::Subtypes => t!("editor.code_view.hierarchy.subtypes"),
            Self::Imports => t!("editor.code_view.hierarchy.imports"),
            Self::Importers => t!("editor.code_view.hierarchy.importers"),
        };
        name.into_owned()
    }

    /// The tab of a tree.
    fn title(self, name: &str) -> String {
        let title = match self {
            Self::Callers => t!("editor.code_view.hierarchy.callers_of", name = name),
            Self::Callees => t!("editor.code_view.hierarchy.callees_of", name = name),
            Self::Class => t!("editor.code_view.hierarchy.class_of", name = name),
            Self::Method => t!("editor.code_view.hierarchy.method_of", name = name),
            Self::Supertypes => t!("editor.code_view.hierarchy.supertypes_of", name = name),
            Self::Subtypes => t!("editor.code_view.hierarchy.subtypes_of", name = name),
            Self::Imports => t!("editor.code_view.hierarchy.imports_of", name = name),
            Self::Importers => t!("editor.code_view.hierarchy.importers_of", name = name),
        };
        title.into_owned()
    }
}

/// The files whose functions and types are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    /// Without the packages and the files outside of the project.
    Project,
    /// The tests of the project.
    Tests,
    /// The file of what the tree is about.
    File,
    /// The class that what the tree is about is a member of; without one the file.
    Class,
}

impl Scope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Project,
        Self::Tests,
        Self::File,
        Self::Class,
    ];

    /// As the setting has it.
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Project => "project",
            Self::Tests => "tests",
            Self::File => "file",
            Self::Class => "class",
        }
    }

    pub fn named(id: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|scope| scope.id() == id).unwrap_or_default()
    }

    /// `base`: the place of what the tree is about; `class`: the class around it.
    fn has(self, place: &Location, base: &Location, class: Option<Range>) -> bool {
        let path = &place.path;
        let is_in_the_file = *path == base.path;
        match self {
            Self::All => true,
            Self::Project => !is_foreign(path),
            Self::Tests => !is_foreign(path) && is_test(path),
            Self::File => is_in_the_file,
            Self::Class => {
                let start = place.range.start;
                let is_in = |class: Range| class.start <= start && start < class.end;
                is_in_the_file && class.is_none_or(is_in)
            }
        }
    }
}

/// How a person wants to see the trees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub scope: Scope,
    pub by_name: bool,
    /// The editors show what is selected.
    pub to_source: bool,
}

/// What the provider is asked for a level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Calls(String, CallDirection),
    Types(String, TypeDirection),
    /// The classes above this one, up to the topmost.
    Line(HierarchyItem),
    /// What a file imports: nothing for the provider.
    Imports(String),
    /// Who imports it.
    Importers(String),
}

/// A question about a level of a tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub tree: u64,
    /// How many times the tree was asked for again before.
    round: u32,
    pub node: usize,
    pub provider: String,
    pub what: What,
    /// With the first question of a tree: where what it is about is. The class around it is looked for in the text
    /// ([`class_around`]) and told with [`Trees::is_in_a_class`].
    pub base: Option<Location>,
    /// The types that come are asked what they do with this method ([`Trees::does`]).
    pub method: Option<String>,
}

/// What a type does with the method that a tree is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Declares,
    /// A type above it has the body.
    Inherits,
    /// It is no abstract class, and there is no body for it.
    Lacks,
    /// It is abstract and says nothing of it.
    Nothing,
}

/// A function or a type of a level, with the places of the calls.
pub type Found = (HierarchyItem, Vec<Range>);

/// What is below a node.
#[derive(Debug, Default, PartialEq)]
enum Below {
    #[default]
    Unknown,
    /// Somebody asks; `tells`: the window waits for a word that the level is there.
    Asking {
        tells: bool,
    },
    Known(Vec<usize>),
    /// Why it is not known.
    Failed(String),
}

#[derive(Debug, Default)]
struct Node {
    /// The first node is above everything and is not shown.
    item: Option<HierarchyItem>,
    parent: usize,
    places: Vec<Range>,
    below: Below,
}

/// A tab of the window.
#[derive(Debug)]
pub struct Tree {
    id: u64,
    pub provider: String,
    pub view: View,
    /// What a person asked about.
    pub base: HierarchyItem,
    /// The method of the base, for [`View::Method`], and what each type does with it, by the data of the type.
    pub method: Option<String>,
    methods: HashMap<String, TypeMethod>,
    pub is_pinned: bool,
    /// Expand All: the levels are expanded as they come.
    unfolds: bool,
    round: u32,
    /// Whether somebody looks for the class around the base, and the class.
    is_placed: bool,
    class: Option<Range>,
    /// They stay where they are when the tree is asked for again, so the window finds what was expanded.
    nodes: Vec<Node>,
}

impl Tree {
    fn new(id: u64, provider: String, view: View, base: HierarchyItem) -> Self {
        let mut tree = Self {
            id,
            provider,
            view,
            base,
            method: None,
            methods: HashMap::new(),
            is_pinned: false,
            unfolds: false,
            round: 0,
            is_placed: false,
            class: None,
            nodes: vec![Node::default()],
        };
        tree.begin();
        tree
    }

    /// The first level: what the tree is about, or what is above it is asked first.
    fn begin(&mut self) {
        if !self.is_a_line() {
            let base = (self.base.clone(), Vec::new());
            self.put(0, vec![base]);
        }
    }

    /// Whether the classes above the base are over it: they are asked for first.
    fn is_a_line(&self) -> bool {
        matches!(self.view, View::Class | View::Method)
    }

    pub fn views(&self) -> &'static [View] {
        match self.view {
            View::Method => &[View::Method],
            view => View::of(view.hierarchy(), &self.base),
        }
    }

    /// What the tab says the tree is about.
    fn title(&self) -> String {
        let name = match &self.method {
            Some(method) => format!("{}.{method}", self.base.name),
            None => self.base.name.clone(),
        };
        self.view.title(&name)
    }

    /// What the type of a row does with the method of the tree.
    fn does(&self, at: usize) -> Option<Does> {
        self.method.as_ref()?;
        let of = |at: usize| {
            let item = self.nodes[at].item.as_ref();
            item.and_then(|item| self.methods.get(&item.data))
        };
        let own = of(at)?;
        if own.location.is_some() {
            return Some(Does::Declares);
        }
        let mut above = self.nodes[at].parent;
        while above != 0 {
            if of(above).is_some_and(|above| above.has_body) {
                return Some(Does::Inherits);
            }
            above = self.nodes[above].parent;
        }
        Some(match own.is_concrete {
            true => Does::Lacks,
            false => Does::Nothing,
        })
    }

    /// Everything is asked for again, maybe about a name that is elsewhere by now.
    pub fn renew(&mut self, base: Option<(String, HierarchyItem)>) {
        if let Some((provider, base)) = base {
            (self.provider, self.base) = (provider, base);
        }
        self.round += 1;
        (self.is_placed, self.class) = (false, None);
        self.methods.clear();
        for node in &mut self.nodes {
            node.below = Below::Unknown;
        }
        self.begin();
    }

    pub fn unfold(&mut self) {
        self.unfolds = true;
    }

    fn id_of(&self, node: usize) -> String {
        format!("{}:{node}", self.id)
    }

    /// The question about a level that nobody asked yet.
    fn ask(&mut self, node: usize) -> Option<Ask> {
        let is_first = node == 0;
        let of = self.nodes.get_mut(node)?;
        if of.below != Below::Unknown {
            return None;
        }
        let what = match (&of.item, self.view) {
            (None, _) if is_first => What::Line(self.base.clone()),
            (None, _) => return None,
            (Some(item), View::Callers) => What::Calls(item.data.clone(), CallDirection::Incoming),
            (Some(item), View::Callees) => What::Calls(item.data.clone(), CallDirection::Outgoing),
            (Some(item), View::Class | View::Method | View::Subtypes) => {
                What::Types(item.data.clone(), TypeDirection::Subtypes)
            }
            (Some(item), View::Supertypes) => {
                What::Types(item.data.clone(), TypeDirection::Supertypes)
            }
            (Some(item), View::Imports) => What::Imports(item.data.clone()),
            (Some(item), View::Importers) => What::Importers(item.data.clone()),
        };
        of.below = Below::Asking { tells: false };
        // A file is in no class.
        let is_placed = std::mem::replace(&mut self.is_placed, true) || self.view.is_of_files();
        Some(Ask {
            base: (!is_placed).then(|| self.base.location.clone()),
            tree: self.id,
            round: self.round,
            node,
            provider: self.provider.clone(),
            what,
            method: self.method.clone(),
        })
    }

    /// A level: what was there before keeps its number, by its file and its name.
    fn put(&mut self, parent: usize, found: Vec<Found>) -> Vec<usize> {
        let nodes = self.nodes.iter().enumerate().skip(1);
        let mut before: Vec<usize> = nodes
            .filter(|(_, node)| node.parent == parent)
            .map(|(at, _)| at)
            .collect();
        let mut level = Vec::with_capacity(found.len());
        for (item, places) in found {
            let is_it = |at: &usize| {
                let there = self.nodes[*at].item.as_ref();
                there.is_some_and(|there| {
                    there.name == item.name && there.location.path == item.location.path
                })
            };
            let at = match before.iter().position(is_it) {
                Some(place) => before.remove(place),
                None => {
                    self.nodes.push(Node::default());
                    self.nodes.len() - 1
                }
            };
            let is_the_last = self.is_no_file(&item);
            let node = &mut self.nodes[at];
            (node.item, node.parent, node.places) = (Some(item), parent, places);
            if is_the_last {
                node.below = Below::Known(Vec::new());
            }
            level.push(at);
        }
        self.nodes[parent].below = Below::Known(level.clone());
        level
    }

    /// An answer. Whether the window waits for it.
    fn came(&mut self, ask: &Ask, answer: Result<Vec<Found>, String>) -> bool {
        let Some(node) = self.nodes.get_mut(ask.node) else {
            return false;
        };
        let Below::Asking { tells } = node.below else {
            return false;
        };
        match (answer, &ask.what) {
            (Err(reason), _) => node.below = Below::Failed(reason),
            (Ok(found), What::Line(_)) => {
                let mut above = 0;
                for class in found {
                    above = self.put(above, vec![class])[0];
                }
            }
            (Ok(found), _) => {
                self.put(ask.node, found);
            }
        }
        tells
    }

    /// Whether the node is what the tree is about or is on the way to it: no scope hides it.
    fn leads_to_the_base(&self, at: usize) -> bool {
        let mut node = self.base_node();
        while node != 0 {
            if node == at {
                return true;
            }
            node = self.nodes[node].parent;
        }
        false
    }

    /// What the tree is about: the last one of the first line.
    fn base_node(&self) -> usize {
        let mut at = 0;
        while let Below::Known(below) = &self.nodes[at].below {
            let [only] = below[..] else {
                break;
            };
            at = only;
            let item = self.nodes[at].item.as_ref();
            if item.is_some_and(|item| item.location == self.base.location) {
                break;
            }
        }
        at
    }

    /// The function calls itself in the end, or a type is below itself: there is nothing new below.
    fn is_repeated(&self, at: usize) -> bool {
        let place = |at: usize| self.nodes[at].item.as_ref().map(|item| &item.location);
        let own = place(at);
        let mut above = self.nodes[at].parent;
        while above != 0 {
            if place(above) == own {
                return true;
            }
            above = self.nodes[above].parent;
        }
        false
    }

    /// A package, or a module that is not there, in a tree of files: nothing is known below it.
    fn is_no_file(&self, item: &HierarchyItem) -> bool {
        self.view.is_of_files() && item.kind == SymbolKind::Module
    }

    /// Whether a scope has a row. A file is in no file and in no class: these two hide nothing in its tree.
    fn is_in(&self, scope: Scope, item: &HierarchyItem) -> bool {
        if self.view.is_of_files() && matches!(scope, Scope::File | Scope::Class) {
            return true;
        }
        if self.is_no_file(item) {
            return scope == Scope::All;
        }
        scope.has(&item.location, &self.base.location, self.class)
    }

    /// The nodes of a level that are shown.
    fn shown(&self, parent: usize, options: &Options) -> Vec<usize> {
        let Below::Known(below) = &self.nodes[parent].below else {
            return Vec::new();
        };
        let name = |at: usize| self.nodes[at].item.as_ref().map(|item| &item.name);
        let is_shown = |at: &usize| {
            let item = self.nodes[*at].item.as_ref();
            item.is_some_and(|item| self.is_in(options.scope, item)) || self.leads_to_the_base(*at)
        };
        let mut shown: Vec<usize> = below.iter().copied().filter(is_shown).collect();
        if options.by_name {
            shown.sort_by_cached_key(|at| name(*at).map(|name| name.to_lowercase()));
        }
        shown
    }

    fn level(&self, parent: usize, options: &Options) -> Vec<TreeNode> {
        let note = |text: String| TreeNode::new(format!("{}{NOTE}", self.id_of(parent)), text);
        match &self.nodes[parent].below {
            Below::Unknown | Below::Asking { .. } => {
                let asking = match self.view.is_of_files() {
                    true => t!("editor.code_view.hierarchy.reading"),
                    false => t!("editor.code_view.hierarchy.asking"),
                };
                vec![TreeNode {
                    busy: true,
                    ..note(asking.into_owned())
                }]
            }
            Below::Failed(reason) => {
                let failed = match self.view.is_of_files() {
                    true => t!("editor.code_view.hierarchy.not_read", reason = reason),
                    false => t!("editor.code_view.hierarchy.failed", reason = reason),
                };
                vec![note(failed.into_owned())]
            }
            Below::Known(_) => {
                let shown = self.shown(parent, options).into_iter();
                shown.map(|at| self.row(at, options)).collect()
            }
        }
    }

    fn row(&self, at: usize, options: &Options) -> TreeNode {
        let node = &self.nodes[at];
        let item = node.item.as_ref().expect("only the first node has none");
        let is_empty = matches!(node.below, Below::Known(_)) && self.shown(at, options).is_empty();
        let expandable = !is_empty && !self.is_repeated(at);
        let is_wanted = self.leads_to_the_base(at) || self.unfolds && self.nodes.len() < UNFOLDED;
        let is_marked = self.is_a_line() && at == self.base_node();
        let whole = Span {
            start: 0,
            end: positions::utf16_len(&item.name),
        };
        TreeNode {
            matches: is_marked.then_some(whole).into_iter().collect(),
            detail: Some(self.detail(at, item)),
            icon: Some(match item.kind {
                SymbolKind::File => Icon::File(item.location.path.clone()),
                kind => Icon::Symbol(kind),
            }),
            expandable,
            expanded: expandable && is_wanted,
            ..TreeNode::new(self.id_of(at), item.name.clone())
        }
    }

    /// What stands beside the name of a row.
    fn detail(&self, at: usize, item: &HierarchyItem) -> String {
        if !self.view.is_of_files() {
            let detail = detail(item, self.nodes[at].places.len());
            let does = self.does(at).map(|does| match does {
                Does::Declares => t!("editor.code_view.hierarchy.declares"),
                Does::Inherits => t!("editor.code_view.hierarchy.inherits"),
                Does::Lacks => t!("editor.code_view.hierarchy.lacks"),
                Does::Nothing => t!("editor.code_view.hierarchy.says_nothing"),
            });
            return match does {
                Some(does) => format!("{does}  {detail}"),
                None => detail,
            };
        }
        let place = match &item.detail {
            Some(said) => said.clone(),
            None => item.location.path.clone(),
        };
        match self.is_repeated(at) {
            true => format!("{place}  {}", t!("editor.code_view.hierarchy.circle")),
            false => place,
        }
    }

    /// Where a row leads: a caller to its first call, a file to where it imports the one above it, a type to the method the
    /// tree is about, everything else to its declaration.
    fn place_of(&self, node: usize) -> Option<Location> {
        let node = self.nodes.get(node)?;
        let item = node.item.as_ref()?;
        let method = self.methods.get(&item.data);
        if let Some(method) = method.and_then(|method| method.location.clone()) {
            return Some(method);
        }
        let is_a_user = matches!(self.view, View::Callers | View::Importers);
        let call = node.places.first().filter(|_| is_a_user);
        Some(match call {
            Some(call) => Location {
                path: item.location.path.clone(),
                range: *call,
            },
            None => item.location.clone(),
        })
    }

    /// The levels that are known, a row in a line, four spaces deeper each.
    pub fn text(&self, options: &Options) -> String {
        let mut text = String::new();
        let mut next: Vec<(usize, usize)> = Vec::new();
        let level = |parent, depth| {
            let shown = self.shown(parent, options).into_iter().rev();
            shown.map(move |at| (at, depth)).collect::<Vec<_>>()
        };
        next.extend(level(0, 0));
        while let Some((at, depth)) = next.pop() {
            let node = &self.nodes[at];
            if let Some(item) = &node.item {
                text.push_str(&" ".repeat(4 * depth));
                text.push_str(&item.name);
                text.push_str("  ");
                text.push_str(&self.detail(at, item));
                text.push('\n');
            }
            next.extend(level(at, depth + 1));
        }
        text
    }
}

/// The class or the interface around a place of a text.
pub fn class_around(language: &str, content: &str, place: Position) -> Option<Range> {
    let structure = Structure::of(language, content);
    let scopes = structure.scopes_around(content, text::offset(content, place));
    let is_a_class =
        |scope: &structure::Scope| matches!(scope.kind, ScopeKind::Class | ScopeKind::Interface);
    let class = scopes.into_iter().rfind(is_a_class)?;
    Some(Range::new(
        text::position(content, class.range.start),
        text::position(content, class.range.end),
    ))
}

/// What stands beside the name: of what it is, its file, how many calls there are if there is more than one.
fn detail(item: &HierarchyItem, calls: usize) -> String {
    let calls = (calls > 1).then(|| t!("editor.code_view.hierarchy.calls", count = calls));
    let of = item.detail.clone().filter(|detail| !detail.is_empty());
    let parts = [
        of,
        Some(item.location.path.clone()),
        calls.map(|calls| calls.into_owned()),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join("  ")
}

/// The trees of the window, a tab each.
#[derive(Debug, Default)]
pub struct Trees {
    trees: Vec<Tree>,
    /// The one that is shown.
    selected: u64,
    last: u64,
    pub options: Options,
    /// The row a person selected last.
    pub went_to: Option<String>,
}

impl Trees {
    /// A new tree takes the place of the one that is shown, unless that is pinned.
    pub fn open(&mut self, provider: String, view: View, base: HierarchyItem) {
        let shown = self.place().filter(|at| !self.trees[*at].is_pinned);
        let tree = self.made(provider, view, base);
        match shown {
            Some(at) => self.trees[at] = tree,
            None => self.trees.push(tree),
        }
    }

    /// A tree of what the types around `base` do with its method.
    pub fn open_method(&mut self, provider: String, base: HierarchyItem, method: String) {
        self.open(provider, View::Method, base);
        if let Some(tree) = self.shown_mut() {
            tree.method = Some(method);
        }
    }

    /// The same function or type from another side.
    pub fn look(&mut self, view: View) {
        if let Some(at) = self.place()
            && self.trees[at].view != view
        {
            let shown = &self.trees[at];
            let (provider, is_pinned) = (shown.provider.clone(), shown.is_pinned);
            let mut tree = self.made(provider, view, self.trees[at].base.clone());
            tree.is_pinned = is_pinned;
            self.trees[at] = tree;
        }
    }

    fn made(&mut self, provider: String, view: View, base: HierarchyItem) -> Tree {
        self.last += 1;
        self.selected = self.last;
        self.went_to = None;
        Tree::new(self.last, provider, view, base)
    }

    fn place(&self) -> Option<usize> {
        self.trees.iter().position(|tree| tree.id == self.selected)
    }

    pub fn shown(&self) -> Option<&Tree> {
        self.place().map(|at| &self.trees[at])
    }

    pub fn shown_mut(&mut self) -> Option<&mut Tree> {
        self.place().map(|at| &mut self.trees[at])
    }

    pub fn tabs(&self) -> ContentTabs {
        let tabs = self.trees.iter().map(|tree| ContentTab {
            id: tree.id.to_string(),
            label: tree.title(),
        });
        ContentTabs {
            tabs: tabs.collect(),
            selected: self.selected.to_string(),
        }
    }

    pub fn select(&mut self, id: &str) {
        if let Ok(id) = id.parse()
            && self.trees.iter().any(|tree| tree.id == id)
        {
            self.selected = id;
        }
    }

    /// Closes the tab that is shown; the one after it is shown then, or the one before.
    pub fn close(&mut self) {
        if let Some(at) = self.place() {
            self.trees.remove(at);
            let next = self.trees.get(at).or(self.trees.last());
            self.selected = next.map_or(0, |tree| tree.id);
        }
    }

    /// The tree and the node of a row.
    fn find(&self, row: &str) -> Option<(&Tree, usize)> {
        let (tree, node) = row.split_once(':')?;
        let (tree, node) = (tree.parse::<u64>().ok()?, node.parse::<usize>().ok()?);
        let tree = self.trees.iter().find(|it| it.id == tree)?;
        (node < tree.nodes.len()).then_some((tree, node))
    }

    /// The question about the level of a row, or about the first one of the tree that is shown, if nobody asked it.
    pub fn ask(&mut self, row: Option<&str>) -> Option<Ask> {
        let (tree, node) = match row {
            Some(row) => self.find(row).map(|(tree, node)| (tree.id, node))?,
            None => (self.selected, 0),
        };
        let mut trees = self.trees.iter_mut();
        trees.find(|it| it.id == tree)?.ask(node)
    }

    /// The rows of a level. A level that somebody asks about has one that says it: the window is told when it is there.
    pub fn level(&mut self, row: Option<&str>) -> Vec<TreeNode> {
        let found = match row {
            Some(row) => self.find(row).map(|(tree, node)| (tree.id, node)),
            None => Some((self.selected, 0)),
        };
        let options = self.options;
        let mut trees = self.trees.iter_mut();
        let tree = found.and_then(|(tree, node)| Some((trees.find(|it| it.id == tree)?, node)));
        let Some((tree, node)) = tree else {
            let nothing = t!("editor.code_view.hierarchy.nothing").into_owned();
            return match row {
                None => vec![TreeNode::new(NOTE, nothing)],
                Some(_) => Vec::new(),
            };
        };
        if let Below::Asking { tells } = &mut tree.nodes[node].below {
            *tells = true;
        }
        tree.level(node, &options)
    }

    /// An answer came. The rows whose levels the window has to ask for again; `None` is the first level.
    pub fn came(&mut self, ask: &Ask, answer: Result<Vec<Found>, String>) -> Vec<Option<String>> {
        let options = self.options;
        let mut trees = self.trees.iter_mut();
        let tree = trees.find(|tree| tree.id == ask.tree);
        // The tree was asked for again meanwhile.
        let Some(tree) = tree.filter(|tree| tree.round == ask.round) else {
            return Vec::new();
        };
        let tells = tree.came(ask, answer);
        let row = |node: usize| (node != 0).then(|| tree.id_of(node));
        let mut again = Vec::new();
        let is_known = matches!(tree.nodes[ask.node].below, Below::Known(_));
        if ask.node != 0 && is_known && tree.shown(ask.node, &options).is_empty() {
            // Its arrow goes.
            again.push(row(tree.nodes[ask.node].parent));
        }
        if tells {
            again.push(row(ask.node));
        }
        again
    }

    /// What the types of an answer do with the method, before the answer comes: each by its data.
    pub fn does(&mut self, ask: &Ask, methods: Vec<(String, TypeMethod)>) {
        let mut trees = self.trees.iter_mut();
        let tree = trees.find(|tree| tree.id == ask.tree && tree.round == ask.round);
        if let Some(tree) = tree {
            tree.methods.extend(methods);
        }
    }

    /// The class around what the tree is about, before the answer to the same question comes.
    pub fn is_in_a_class(&mut self, ask: &Ask, class: Option<Range>) {
        let mut trees = self.trees.iter_mut();
        let tree = trees.find(|tree| tree.id == ask.tree && tree.round == ask.round);
        if let Some(tree) = tree {
            tree.class = class;
        }
    }

    pub fn place_of(&self, row: &str) -> Option<Location> {
        let (tree, node) = self.find(row)?;
        tree.place_of(node)
    }

    /// What a row stands for, for a tree of its own; nothing for a package.
    pub fn item_of(&self, row: &str) -> Option<(&Tree, HierarchyItem)> {
        let (tree, node) = self.find(row)?;
        let item = tree.nodes[node].item.clone()?;
        (!tree.is_no_file(&item)).then_some((tree, item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, kind: SymbolKind, path: &str, line: u32) -> HierarchyItem {
        HierarchyItem {
            name: name.into(),
            kind,
            detail: None,
            location: Location {
                path: path.into(),
                range: Range::at(Position::new(line, 4)),
            },
            data: format!("{name}@{path}"),
        }
    }

    fn function(name: &str, path: &str) -> HierarchyItem {
        item(name, SymbolKind::Function, path, 1)
    }

    fn callers(base: HierarchyItem) -> Trees {
        let mut trees = Trees::default();
        trees.open("ts".into(), View::Callers, base);
        trees
    }

    /// Answers the question about a level with functions that call it once.
    fn answer(trees: &mut Trees, row: Option<&str>, found: Vec<HierarchyItem>) {
        let ask = trees.ask(row).expect("a question");
        let found = found.into_iter().map(|item| (item, Vec::new()));
        trees.came(&ask, Ok(found.collect()));
    }

    fn names(nodes: &[TreeNode]) -> Vec<String> {
        let nodes = nodes.iter();
        nodes
            .map(|node| match &node.label {
                webcyclone_core::api::texts::Label::Data(name) => name.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// N28, NV-38: a level is asked for once; until it is there a row says so, and the window is told only when it saw
    /// that row.
    #[test]
    fn n28_nv38_a_level_is_asked_for_once() {
        let mut trees = callers(function("size", "a.ts"));
        assert_eq!(trees.ask(None), None, "the first level is known");
        let top = trees.level(None);
        assert_eq!(names(&top), ["size"]);
        assert!(top[0].expandable && top[0].expanded);
        let base = top[0].id.clone();
        let ask = trees.ask(Some(&base)).unwrap();
        let asked = What::Calls("size@a.ts".into(), CallDirection::Incoming);
        assert_eq!(ask.what, asked);
        assert_eq!(trees.ask(Some(&base)), None, "it is on its way");
        assert!(trees.level(Some(&base))[0].busy);
        let found = vec![(function("draw", "b.ts"), Vec::new())];
        assert_eq!(trees.came(&ask, Ok(found)), [Some(base.clone())]);
        let level = trees.level(Some(&base));
        assert_eq!(names(&level), ["draw"]);
        assert!(level[0].expandable && !level[0].expanded);

        // Nobody waits for this one, and there is nothing: the level above goes without its arrow.
        let draw = level[0].id.clone();
        let ask = trees.ask(Some(&draw)).unwrap();
        assert_eq!(trees.came(&ask, Ok(Vec::new())), [Some(base.clone())]);
        assert!(!trees.level(Some(&base))[0].expandable);
    }

    /// N28: a function that calls itself in the end is there and is not gone into again.
    #[test]
    fn n28_a_circle_ends() {
        let mut trees = callers(function("size", "a.ts"));
        let base = trees.level(None)[0].id.clone();
        answer(&mut trees, Some(&base), vec![function("draw", "b.ts")]);
        let draw = trees.level(Some(&base))[0].id.clone();
        answer(&mut trees, Some(&draw), vec![function("size", "a.ts")]);
        let again = trees.level(Some(&draw));
        assert_eq!(names(&again), ["size"]);
        assert!(!again[0].expandable);
    }

    /// N28, NV-41: the order and the scope; what the tree is about stays in every scope.
    #[test]
    fn n28_nv41_the_order_and_the_scope() {
        let mut trees = callers(function("size", "node_modules/x/a.ts"));
        let base = trees.level(None)[0].id.clone();
        let found = vec![
            function("Zoom", "src/z.ts"),
            function("area", "src/z.spec.ts"),
            function("lib", "node_modules/x/b.ts"),
            function("own", "node_modules/x/a.ts"),
        ];
        answer(&mut trees, Some(&base), found);
        let mut shown = |scope, by_name| {
            trees.options.scope = scope;
            trees.options.by_name = by_name;
            assert_eq!(names(&trees.level(None)), ["size"]);
            names(&trees.level(Some(&base)))
        };
        assert_eq!(shown(Scope::All, false), ["Zoom", "area", "lib", "own"]);
        assert_eq!(shown(Scope::All, true), ["area", "lib", "own", "Zoom"]);
        assert_eq!(shown(Scope::Project, false), ["Zoom", "area"]);
        assert_eq!(shown(Scope::Tests, false), ["area"]);
        assert_eq!(shown(Scope::File, false), ["own"]);
        assert_eq!(shown(Scope::Class, false), ["own"], "without a class");
    }

    /// N28, NV-41: This Class has the members of the class around the method, not the rest of its file.
    #[test]
    fn n28_nv41_the_scope_of_a_class() {
        let content = "\
class Shop {
  size() {}
  draw() {}
}
function draw() {}
interface Place {
  size(): void;
}
";
        let around = |line| {
            let class = class_around("typescript", content, Position::new(line, 2));
            class.map(|class| (class.start.line, class.end.line))
        };
        assert_eq!(around(1), Some((0, 3)));
        assert_eq!(around(4), None);
        assert_eq!(around(6), Some((5, 7)));

        let method = |name: &str, line| item(name, SymbolKind::Method, "a.ts", line);
        let mut trees = callers(method("size", 1));
        trees.options.scope = Scope::Class;
        let row = trees.level(None)[0].id.clone();
        let ask = trees.ask(Some(&row)).unwrap();
        let place = ask.base.clone().expect("the first question");
        let class = class_around("typescript", content, place.range.start);
        trees.is_in_a_class(&ask, class);
        let elsewhere = item("other", SymbolKind::Method, "b.ts", 2);
        let found = [method("draw", 2), method("outside", 4), elsewhere];
        let found = found.map(|item| (item, Vec::new()));
        trees.came(&ask, Ok(found.into()));
        let level = trees.level(Some(&row));
        assert_eq!(names(&level), ["draw"]);
        let next = trees.ask(Some(&level[0].id)).unwrap();
        assert_eq!(next.base, None, "the class is known");
        // About a name that is elsewhere by now the class is looked for again.
        trees.shown_mut().unwrap().renew(None);
        assert!(trees.ask(Some(&row)).unwrap().base.is_some());
    }

    /// N28, NV-39: the classes above stand in one line over the class, which stands out; below it is what extends it.
    #[test]
    fn n28_nv39_a_class_has_the_line_above_it() {
        let class = |name: &str, line| item(name, SymbolKind::Class, "a.ts", line);
        let mut trees = Trees::default();
        trees.open("ts".into(), View::Class, class("Shop", 5));
        let ask = trees.ask(None).unwrap();
        assert_eq!(ask.what, What::Line(class("Shop", 5)));
        assert!(trees.level(None)[0].busy);
        let line = [class("Base", 1), class("Place", 3), class("Shop", 5)];
        let line = line.map(|class| (class, Vec::new()));
        assert_eq!(trees.came(&ask, Ok(line.into())), [None]);
        let mut row = None;
        for name in ["Base", "Place", "Shop"] {
            assert_eq!(trees.ask(row.as_deref()), None);
            let level = trees.level(row.as_deref());
            assert_eq!(names(&level), [name]);
            assert!(level[0].expanded);
            assert_eq!(level[0].matches.len(), usize::from(name == "Shop"));
            row = Some(level[0].id.clone());
        }
        let ask = trees.ask(row.as_deref()).unwrap();
        let below = What::Types("Shop@a.ts".into(), TypeDirection::Subtypes);
        assert_eq!(ask.what, below);
        let views = trees.shown().unwrap().views();
        assert_eq!(views, [View::Class, View::Supertypes, View::Subtypes]);
        let interface = item("Sized", SymbolKind::Interface, "a.ts", 1);
        let views = View::of(Some(Hierarchy::Types), &interface);
        assert_eq!(views, [View::Subtypes, View::Supertypes]);
    }

    /// N28, NV-41: a caller leads to its first call, another row to the declaration.
    #[test]
    fn n28_nv41_where_a_row_leads() {
        let calls = vec![
            Range::at(Position::new(7, 2)),
            Range::at(Position::new(9, 2)),
        ];
        let place_in = |view| {
            let mut trees = Trees::default();
            trees.open("ts".into(), view, function("size", "a.ts"));
            let base = trees.level(None)[0].id.clone();
            assert_eq!(trees.place_of(&base).unwrap().range.start.line, 1);
            let ask = trees.ask(Some(&base)).unwrap();
            let found = vec![(function("draw", "b.ts"), calls.clone())];
            trees.came(&ask, Ok(found));
            let row = &trees.level(Some(&base))[0];
            assert_eq!(row.detail.as_deref(), Some("b.ts  2 calls"));
            let place = trees.place_of(&row.id).unwrap();
            (place.path, place.range.start.line)
        };
        assert_eq!(place_in(View::Callers), ("b.ts".to_owned(), 7));
        assert_eq!(place_in(View::Callees), ("b.ts".to_owned(), 1));
    }

    /// N28, NV-41: a tree takes the place of the one before, unless that is pinned; a tab that closes gives its place to
    /// the next one.
    #[test]
    fn n28_nv41_the_tabs() {
        let mut trees = callers(function("size", "a.ts"));
        let labels = |trees: &Trees| -> Vec<String> {
            let tabs = trees.tabs().tabs.into_iter();
            tabs.map(|tab| tab.label).collect()
        };
        trees.look(View::Callees);
        assert_eq!(labels(&trees), ["Callees of size"]);
        trees.shown_mut().unwrap().is_pinned = true;
        trees.look(View::Callers);
        assert!(trees.shown().unwrap().is_pinned);
        trees.open("ts".into(), View::Callers, function("draw", "a.ts"));
        trees.open("ts".into(), View::Callers, function("area", "a.ts"));
        assert_eq!(labels(&trees), ["Callers of size", "Callers of area"]);
        let first = trees.tabs().tabs[0].id.clone();
        trees.select(&first);
        assert_eq!(trees.shown().unwrap().base.name, "size");
        trees.close();
        assert_eq!(trees.shown().unwrap().base.name, "area");
        trees.close();
        assert!(trees.shown().is_none());
        assert_eq!(names(&trees.level(None)).len(), 1);
    }

    /// N28, NV-41: the tree is asked for again, and what is there still has the same row; the answer to the question
    /// before does not count.
    #[test]
    fn n28_nv41_a_renewed_tree_keeps_its_rows() {
        let mut trees = callers(function("size", "a.ts"));
        let base = trees.level(None)[0].id.clone();
        let (draw, area) = (function("draw", "b.ts"), function("area", "b.ts"));
        answer(&mut trees, Some(&base), vec![draw.clone(), area.clone()]);
        let before = trees.level(Some(&base));
        let late = trees.ask(Some(&before[1].id)).unwrap();
        let moved = item("size", SymbolKind::Function, "a.ts", 9);
        let shown = trees.shown_mut().unwrap();
        shown.renew(Some(("ts".into(), moved)));
        assert!(trees.ask(Some(&before[1].id)).is_some());
        let answer_before = Ok(vec![(draw, Vec::new())]);
        assert_eq!(
            trees.came(&late, answer_before),
            Vec::<Option<String>>::new()
        );
        assert!(trees.level(Some(&before[1].id))[0].busy);
        assert_eq!(trees.place_of(&base).unwrap().range.start.line, 9);
        answer(&mut trees, Some(&base), vec![area]);
        let after = trees.level(Some(&base));
        assert_eq!(names(&after), ["area"]);
        assert_eq!(after[0].id, before[1].id);
    }

    /// N28, NV-41: the file has the levels that are known, as they are shown.
    #[test]
    fn n28_nv41_the_text_of_a_tree() {
        let mut trees = callers(function("size", "a.ts"));
        let base = trees.level(None)[0].id.clone();
        let found = vec![function("draw", "b.ts"), function("area", "c.ts")];
        answer(&mut trees, Some(&base), found);
        let draw = trees.level(Some(&base))[0].id.clone();
        answer(&mut trees, Some(&draw), vec![function("main", "d.ts")]);
        let mut options = Options::default();
        let tree = trees.shown().unwrap();
        let text = "size  a.ts\n    draw  b.ts\n        main  d.ts\n    area  c.ts\n";
        assert_eq!(tree.text(&options), text);
        options.by_name = true;
        let text = "size  a.ts\n    area  c.ts\n    draw  b.ts\n        main  d.ts\n";
        assert_eq!(tree.text(&options), text);
    }

    /// N28: a provider that fails says why in place of the level.
    #[test]
    fn n28_a_level_that_failed_says_why() {
        let mut trees = callers(function("size", "a.ts"));
        let base = trees.level(None)[0].id.clone();
        let ask = trees.ask(Some(&base)).unwrap();
        trees.came(&ask, Err("the server stopped".into()));
        let level = names(&trees.level(Some(&base)));
        assert!(level[0].contains("the server stopped"), "{level:?}");
        assert_eq!(trees.ask(Some(&base)), None);
    }

    fn package(name: &str, path: &str) -> HierarchyItem {
        HierarchyItem {
            detail: Some("package".into()),
            ..item(name, SymbolKind::Module, path, 0)
        }
    }

    /// N54, NV-191: a tree of files asks for the files; a package has nothing below it and leads to where it is imported,
    /// a file that stands above itself is a circle and has nothing new.
    #[test]
    fn n54_nv191_the_tree_of_the_imports() {
        let file = super::super::files::file;
        let mut trees = Trees::default();
        let base = file("src/a.ts");
        let views = View::of(None, &base);
        assert_eq!(views, [View::Imports, View::Importers]);
        trees.open(String::new(), views[0], base);
        assert_eq!(names(&trees.level(None)), ["a.ts"]);
        let first = trees.level(None).remove(0);
        assert_eq!(first.icon, Some(Icon::File("src/a.ts".into())));
        assert_eq!(first.detail.as_deref(), Some("src/a.ts"));
        let ask = trees.ask(Some(&first.id)).expect("a question");
        assert_eq!(ask.what, What::Imports("src/a.ts".into()));
        assert_eq!(ask.base, None, "a file is in no class");
        let there = vec![package("react", "src/a.ts"), file("src/b.ts")];
        let there = there.into_iter().map(|item| (item, Vec::new())).collect();
        trees.came(&ask, Ok(there));
        let level = trees.level(Some(&first.id));
        assert_eq!(names(&level), ["react", "b.ts"]);
        assert!(!level[0].expandable && level[1].expandable);
        assert_eq!(level[0].detail.as_deref(), Some("package"));
        assert_eq!(level[0].icon, Some(Icon::Symbol(SymbolKind::Module)));
        let place = trees.place_of(&level[0].id).unwrap();
        assert_eq!(
            (place.path.as_str(), place.range.start.line),
            ("src/a.ts", 0)
        );
        assert!(
            trees.item_of(&level[0].id).is_none(),
            "no tree of a package"
        );
        assert!(trees.item_of(&level[1].id).is_some());
        assert_eq!(trees.ask(Some(&level[0].id)), None);
        answer(&mut trees, Some(&level[1].id), vec![file("src/a.ts")]);
        let circle = trees.level(Some(&level[1].id)).remove(0);
        assert_eq!(
            circle.detail.as_deref(),
            Some("src/a.ts  (circular import)")
        );
        assert!(!circle.expandable);

        // The scope hides the packages, and the ones about one file or one class hide nothing.
        trees.options.scope = Scope::Project;
        assert_eq!(names(&trees.level(Some(&first.id))), ["b.ts"]);
        trees.options.scope = Scope::File;
        assert_eq!(names(&trees.level(Some(&first.id))), ["react", "b.ts"]);
    }

    /// N54, NV-191: from the other side a file leads to where it imports the one above it.
    #[test]
    fn n54_nv191_the_tree_of_the_importers() {
        let file = super::super::files::file;
        let mut trees = Trees::default();
        trees.open(String::new(), View::Imports, file("a.ts"));
        trees.look(View::Importers);
        assert_eq!(trees.tabs().tabs[0].label, "Importers of a.ts");
        let first = trees.level(None).remove(0).id;
        let ask = trees.ask(Some(&first)).expect("a question");
        assert_eq!(ask.what, What::Importers("a.ts".into()));
        let place = Range::new(Position::new(3, 20), Position::new(3, 23));
        trees.came(&ask, Ok(vec![(file("b.ts"), vec![place])]));
        let row = trees.level(Some(&first)).remove(0);
        let at = trees.place_of(&row.id).unwrap();
        assert_eq!((at.path.as_str(), at.range), ("b.ts", place));
        let base = trees.place_of(&first).unwrap();
        assert_eq!(base.range, Range::at(Position::new(0, 0)));
    }

    /// N28, NV-40: a type declares the method, has it from a type above, lacks it, or is abstract and says nothing; a row
    /// leads to the method where there is one, else to the type.
    #[test]
    fn n28_nv40_what_the_types_do_with_a_method() {
        let class = |name: &str, line| item(name, SymbolKind::Class, "src/a.ts", line);
        let found = |names: &[&str]| -> Vec<Found> {
            let names = names.iter().enumerate();
            names
                .map(|(at, name)| (class(name, at as u32), Vec::new()))
                .collect()
        };
        let own = |name: &str| Location {
            range: Range::at(Position::new(40, 2)),
            ..class(name, 0).location
        };
        let method = |name: &str, is_own: bool, has_body, is_concrete| {
            let location = is_own.then(|| own(name));
            let method = TypeMethod {
                location,
                has_body,
                is_concrete,
            };
            (class(name, 0).data, method)
        };
        let mut trees = Trees::default();
        trees.open_method("ts".into(), class("Shop", 1), "open".into());
        assert_eq!(trees.tabs().tabs[0].label, "Method Hierarchy of Shop.open");
        let ask = trees.ask(None).unwrap();
        assert_eq!(ask.method.as_deref(), Some("open"));
        assert!(matches!(ask.what, What::Line(_)));
        let above = vec![
            method("Place", true, false, false),
            method("Shop", true, true, true),
        ];
        trees.does(&ask, above);
        trees.came(&ask, Ok(found(&["Place", "Shop"])));
        let ask = trees.ask(Some("1:2")).unwrap();
        let below = vec![method("Kiosk", false, false, true)];
        trees.does(&ask, below);
        trees.came(&ask, Ok(found(&["Kiosk"])));
        let does = |trees: &mut Trees, row: Option<&str>| {
            let level = trees.level(row).into_iter();
            let detail = level.map(|row| row.detail.unwrap_or_default());
            detail
                .map(|detail| detail.split("  ").next().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(does(&mut trees, None), ["declares it"]);
        assert_eq!(does(&mut trees, Some("1:1")), ["declares it"]);
        assert_eq!(does(&mut trees, Some("1:2")), ["inherits it"]);
        assert_eq!(trees.place_of("1:2"), Some(own("Shop")));
        assert_eq!(trees.place_of("1:3"), Some(class("Kiosk", 0).location));

        // Without a body above it a class has to have one, unless it is abstract.
        let mut trees = Trees::default();
        trees.open_method("ts".into(), class("Place", 0), "open".into());
        let ask = trees.ask(None).unwrap();
        trees.does(&ask, vec![method("Place", true, false, false)]);
        trees.came(&ask, Ok(found(&["Place"])));
        let ask = trees.ask(Some("1:1")).unwrap();
        let below = vec![
            method("Shop", false, false, true),
            method("Hall", false, false, false),
        ];
        trees.does(&ask, below);
        trees.came(&ask, Ok(found(&["Shop", "Hall"])));
        assert_eq!(
            does(&mut trees, Some("1:1")),
            ["has to have it", "says nothing of it"]
        );
    }
}

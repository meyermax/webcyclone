//! The notes of the files of a project (N40, NV-98, docs/decisions/0185) as the tool window TODO shows them: what was
//! found in each file, which of the files and of the patterns are shown, and the tree of them.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use rust_i18n::t;
use webcyclone_core::{
    Statuses,
    api::{
        diagnostics::Severity,
        icons::Icon,
        languages::Location,
        text::{Position, Range},
        texts::Label,
        tool_windows::TreeNode,
        vcs::FileState,
    },
};

use super::patterns::{Patterns, Sign};
use crate::{
    editor::{code_view::todo::todos_of, structure::Structure},
    scopes::{self, Scopes},
};

/// A note in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub at: Position,
    pub text: String,
    /// Which of the patterns found it.
    pub pattern: usize,
}

/// The notes in the comments of a text.
pub fn notes_of(language: &str, text: &str, patterns: &Patterns) -> Vec<Note> {
    let structure = Structure::of(language, text);
    let todos = todos_of(&structure, language, text, patterns).into_iter();
    let notes = todos.map(|todo| {
        let start = text[..todo.range.start].rfind('\n').map_or(0, |at| at + 1);
        let before = text[start..todo.range.start].encode_utf16().count();
        Note {
            at: Position::new(todo.line as u32, before as u32),
            text: todo.text,
            pattern: todo.pattern,
        }
    });
    notes.collect()
}

/// The tabs of the tool window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Project,
    /// The document in front.
    File,
    /// The files of a [`Scope`].
    Scope,
    /// The files with changes that version control knows of.
    Changes,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Project, Self::File, Self::Scope, Self::Changes];

    pub fn id(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::File => "file",
            Self::Scope => "scope",
            Self::Changes => "changes",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// What the tab of a scope shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Open,
    Viewed,
    Changed,
    /// The directory of the document in front, with what is below it.
    Directory,
    /// A scope of the person or of the project ([`crate::scopes`]): [`Shown::named`] says which; not in [`Scope::ALL`].
    Named,
}

impl Scope {
    pub const ALL: [Self; 4] = [Self::Open, Self::Viewed, Self::Changed, Self::Directory];

    pub fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Viewed => "viewed",
            Self::Changed => "changed",
            Self::Directory => "directory",
            Self::Named => "named",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.id() == id)
    }

    pub fn name(self) -> String {
        let name = match self {
            Self::Open => t!("editor.todo.scopes.open"),
            Self::Viewed => t!("editor.todo.scopes.viewed"),
            Self::Changed => t!("editor.todo.scopes.changed"),
            Self::Directory => t!("editor.todo.scopes.directory"),
            Self::Named => t!("editor.todo.tabs.scope"),
        };
        name.into_owned()
    }
}

/// How the person wants to see the notes: the next run has it too, but the tab, which the window keeps itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub tab: Tab,
    pub scope: Scope,
    /// The name of the scope, for [`Scope::Named`].
    pub named: Option<String>,
    /// The filter by its name, or a pattern as it is written.
    pub filter: Option<String>,
    pub by_folder: bool,
    /// The editors show the note that is selected.
    pub scrolls: bool,
}

impl Shown {
    pub fn scope_name(&self) -> String {
        let named = self.named.clone().filter(|_| self.scope == Scope::Named);
        named.unwrap_or_else(|| self.scope.name())
    }
}

/// What is to be looked at in the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    All,
    Files(BTreeSet<String>),
}

/// So many files that changed at once are the whole project.
const MANY: usize = 200;

/// The notes that are known, and what is known of them.
#[derive(Debug, Default)]
pub struct Notes {
    files: BTreeMap<String, Vec<Note>>,
    /// The ones of the document in front: it may be a file that the search leaves out.
    in_front: Vec<Note>,
    front: Option<String>,
    /// The files of the scope, for [`Scope`]s that are lists.
    listed: Vec<String>,
    /// What changed since the files were looked at. `None`: nobody asked for the notes yet.
    stale: Option<Wanted>,
    was_asked: bool,
    /// A thread looks at the files.
    is_looking: bool,
    /// All files were looked at.
    is_whole: bool,
    /// There are more lines than the search gives.
    is_cut: bool,
    /// The window is in sight.
    pub is_seen: bool,
    /// The row the person selected last, for Autoscroll to Source.
    pub selected: Option<String>,
    pub patterns: Arc<Patterns>,
    pub scopes: Scopes,
    pub shown: Shown,
}

/// A file with the notes that are shown, each with its number in the file.
pub struct Found<'a> {
    pub path: &'a str,
    pub notes: Vec<(usize, &'a Note)>,
}

impl Notes {
    /// The window asks for the notes: the files are looked at the first time.
    pub fn asked(&mut self) {
        if !self.was_asked {
            self.was_asked = true;
            self.stale = Some(Wanted::All);
        }
    }

    /// A file or a directory changed.
    pub fn changed(&mut self, path: &str) {
        match &mut self.stale {
            _ if !self.was_asked => {}
            Some(Wanted::All) => {}
            Some(Wanted::Files(files)) => {
                files.insert(path.to_owned());
                if files.len() > MANY {
                    self.stale = Some(Wanted::All);
                }
            }
            None => self.stale = Some(Wanted::Files([path.to_owned()].into())),
        }
    }

    /// Every file is to be looked at again.
    pub fn all_changed(&mut self) {
        if self.was_asked {
            self.stale = Some(Wanted::All);
        }
    }

    /// Whether a thread is to begin to look at what changed.
    pub fn begins(&mut self) -> bool {
        let begins = !self.is_looking && self.stale.is_some();
        self.is_looking |= begins;
        begins
    }

    /// What the thread looks at next; `None`: it is done.
    pub fn take_wanted(&mut self) -> Option<Wanted> {
        let next = self.stale.take();
        self.is_looking = next.is_some();
        next
    }

    pub fn knows(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    /// The notes of a file. Whether they are other ones than before.
    pub fn put(&mut self, path: &str, notes: Vec<Note>) -> bool {
        if notes.is_empty() {
            return self.files.remove(path).is_some();
        }
        let before = self.files.get(path);
        let differs = before != Some(&notes);
        if differs {
            self.files.insert(path.to_owned(), notes);
        }
        differs
    }

    /// A file or a directory is gone. Whether it had notes.
    pub fn gone(&mut self, path: &str) -> bool {
        let before = self.files.len();
        let inside = format!("{path}/");
        self.files
            .retain(|file, _| file != path && !file.starts_with(&inside));
        self.files.len() != before
    }

    /// All files were looked at: these ones have notes.
    pub fn whole(&mut self, files: &BTreeSet<String>, is_cut: bool) {
        self.files.retain(|path, _| files.contains(path));
        self.is_whole = true;
        self.is_cut = is_cut;
    }

    /// Another document is in front, or other files are in the scope. Whether the window shows something else now.
    pub fn told(&mut self, front: Option<&str>, listed: Vec<String>) -> bool {
        let is_new = self.front.as_deref() != front;
        if is_new {
            self.front = front.map(str::to_owned);
            self.in_front = Vec::new();
        }
        let is_listed = self.listed != listed;
        self.listed = listed;
        match self.shown.tab {
            Tab::File => is_new,
            Tab::Scope => is_listed || (is_new && self.shown.scope == Scope::Directory),
            Tab::Project | Tab::Changes => false,
        }
    }

    pub fn front(&self) -> Option<&str> {
        self.front.as_deref()
    }

    pub fn put_front(&mut self, path: &str, notes: Vec<Note>) {
        if self.front() == Some(path) {
            self.in_front = notes;
        }
    }

    fn notes_in(&self, path: &str) -> &[Note] {
        match self.shown.tab {
            Tab::File if self.front() == Some(path) => &self.in_front,
            Tab::File => &[],
            _ => self.files.get(path).map_or(&[], Vec::as_slice),
        }
    }

    /// The files whose notes are shown, in the order of the tree.
    pub fn found(&self, statuses: &Statuses) -> Vec<Found<'_>> {
        let directory = self.front().map(folder_of);
        let named = self.shown.named.as_deref();
        let named = named.and_then(|name| scopes::find(&self.scopes, name));
        let is_shown = |path: &str| match (self.shown.tab, self.shown.scope) {
            (Tab::Project | Tab::File, _) => true,
            (Tab::Changes, _) => !matches!(
                statuses.of(path),
                None | Some(FileState::Ignored | FileState::Untracked)
            ),
            (Tab::Scope, Scope::Directory) => directory.is_some_and(|directory| {
                let below = path.strip_prefix(directory);
                directory.is_empty() || below.is_some_and(|rest| rest.starts_with('/'))
            }),
            (Tab::Scope, Scope::Named) => named.is_some_and(|scope| scope.has(path)),
            (Tab::Scope, _) => self.listed.iter().any(|listed| listed == path),
        };
        let paths: Vec<&str> = match self.shown.tab {
            Tab::File => self.front().into_iter().collect(),
            _ => self.files.keys().map(String::as_str).collect(),
        };
        let found = paths.into_iter().filter(|path| is_shown(path)).map(|path| {
            let notes = self.notes_in(path).iter().enumerate();
            let filter = self.shown.filter.as_deref();
            let notes = notes.filter(|(_, note)| self.patterns.shows(filter, note.pattern));
            Found {
                path,
                notes: notes.collect(),
            }
        });
        let mut found: Vec<Found> = found.filter(|found| !found.notes.is_empty()).collect();
        if self.shown.by_folder {
            found.sort_by_key(|found| (folder_of(found.path), found.path));
        }
        found
    }

    /// The place of a note, of the first one of a file.
    pub fn place_of(&self, node: &Node) -> Option<Location> {
        let (path, index) = match node {
            Node::Note(path, index) => (path, *index),
            Node::File(path) => (path, 0),
            Node::Folder(_) => return None,
        };
        let note = self.notes_in(path).get(index)?;
        Some(Location {
            path: path.clone(),
            range: Range::at(note.at),
        })
    }

    /// The nodes under `parent`, or the first level: what is wrong with the patterns, how much was found, the folders or
    /// the files. `name` is the one of the project, for the files that are in no folder.
    pub fn nodes(&self, statuses: &Statuses, parent: Option<&Node>, name: &str) -> Vec<TreeNode> {
        match parent {
            None => {
                let found = self.found(statuses);
                let mut nodes = self.said(&found);
                if self.shown.by_folder {
                    let mut folders: Vec<(&str, usize)> = Vec::new();
                    for file in &found {
                        let folder = folder_of(file.path);
                        match folders.last_mut().filter(|(last, _)| *last == folder) {
                            Some((_, count)) => *count += file.notes.len(),
                            None => folders.push((folder, file.notes.len())),
                        }
                    }
                    nodes.extend(folders.into_iter().map(|(folder, count)| TreeNode {
                        detail: Some(count.to_string()),
                        icon: Some(Icon::Directory),
                        expandable: true,
                        expanded: true,
                        ..TreeNode::new(
                            Node::Folder(folder.to_owned()).id(),
                            if folder.is_empty() { name } else { folder },
                        )
                    }));
                } else {
                    nodes.extend(found.iter().map(|file| file_node(file, file.path)));
                }
                nodes
            }
            Some(Node::Folder(folder)) => {
                let found = self.found(statuses).into_iter();
                let there = found.filter(|file| folder_of(file.path) == folder);
                let nodes = there.map(|file| file_node(&file, name_of(file.path)));
                nodes.collect()
            }
            Some(Node::File(path)) => {
                let found = self.found(statuses).into_iter();
                let there = found.filter(|file| file.path == path);
                let nodes = there.flat_map(|file| {
                    let path = file.path;
                    let notes = file.notes.into_iter();
                    notes.map(move |(index, note)| self.note_node(path, index, note))
                });
                nodes.collect()
            }
            Some(Node::Note(..)) => Vec::new(),
        }
    }

    /// The rows before the files.
    fn said(&self, found: &[Found]) -> Vec<TreeNode> {
        let wrong = self.patterns.wrong().iter().enumerate();
        let mut said: Vec<TreeNode> = wrong
            .map(|(index, pattern)| {
                let says = t!("editor.todo.wrong_pattern", pattern = pattern);
                TreeNode {
                    icon: Some(Icon::Severity(Severity::Error)),
                    ..TreeNode::new(format!("wrong-{index}"), &*says)
                }
            })
            .collect();
        let count: usize = found.iter().map(|file| file.notes.len()).sum();
        let is_looking = !self.is_whole && self.shown.tab != Tab::File;
        let summary = match (count, found.len()) {
            (0, _) if is_looking => t!("editor.todo.looking"),
            (0, _) => t!("editor.todo.nothing"),
            (1, _) => t!("editor.todo.found_one"),
            (count, 1) => t!("editor.todo.found_in_one", count = count),
            (count, files) => t!("editor.todo.found", count = count, files = files),
        };
        let scope = (self.shown.tab == Tab::Scope).then(|| self.shown.scope_name());
        let is_cut = self.is_cut && self.shown.tab != Tab::File;
        let cut = is_cut.then(|| t!("editor.todo.cut").into_owned());
        let details = [scope, self.shown.filter.clone(), cut];
        let details: Vec<String> = details.into_iter().flatten().collect();
        said.push(TreeNode {
            busy: is_looking,
            detail: (!details.is_empty()).then(|| details.join(", ")),
            ..TreeNode::new("summary", &*summary)
        });
        said
    }

    fn note_node(&self, path: &str, index: usize, note: &Note) -> TreeNode {
        let sign = self.patterns.get(note.pattern).map(|pattern| pattern.sign);
        let severity = match sign.unwrap_or_default() {
            Sign::Note => Severity::Information,
            Sign::Important => Severity::Warning,
            Sign::Question => Severity::Hint,
        };
        let id = Node::Note(path.to_owned(), index).id();
        TreeNode {
            detail: Some(format!("{}:{}", note.at.line + 1, note.at.character + 1)),
            icon: Some(Icon::Severity(severity)),
            label: Label::Data(note.text.clone()),
            ..TreeNode::new(id, "")
        }
    }
}

fn file_node(file: &Found, label: &str) -> TreeNode {
    TreeNode {
        detail: Some(file.notes.len().to_string()),
        icon: Some(Icon::File(file.path.to_owned())),
        expandable: true,
        expanded: true,
        path: Some(file.path.to_owned()),
        ..TreeNode::new(Node::File(file.path.to_owned()).id(), label)
    }
}

/// The folder a file is in; empty at the top of the project.
fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// A row of the tree by its id. A note has its number in the file: an edit above it leaves it selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Folder(String),
    File(String),
    Note(String, usize),
}

impl Node {
    pub fn id(&self) -> String {
        match self {
            Self::Folder(path) => format!("folder-{path}"),
            Self::File(path) => format!("file-{path}"),
            Self::Note(path, index) => format!("note-{index}/{path}"),
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        if let Some(path) = id.strip_prefix("folder-") {
            return Some(Self::Folder(path.to_owned()));
        }
        if let Some(path) = id.strip_prefix("file-") {
            return Some(Self::File(path.to_owned()));
        }
        let (index, path) = id.strip_prefix("note-")?.split_once('/')?;
        Some(Self::Note(path.to_owned(), index.parse().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row as text: the label, the detail after `|`.
    fn rows(nodes: &[TreeNode]) -> Vec<String> {
        let row = |node: &TreeNode| {
            let Label::Data(label) = &node.label else {
                panic!("{node:?}")
            };
            match &node.detail {
                Some(detail) => format!("{label} | {detail}"),
                None => label.clone(),
            }
        };
        nodes.iter().map(row).collect()
    }

    fn put(notes: &mut Notes, path: &str, text: &str) -> bool {
        let found = notes_of("typescript", text, &notes.patterns.clone());
        notes.put(path, found)
    }

    /// The notes of three files, all of them looked at.
    fn notes() -> Notes {
        let mut notes = Notes::default();
        put(
            &mut notes,
            "src/b.ts",
            "// TODO one\nlet é = 1; // FIXME two\n",
        );
        put(&mut notes, "src/a/c.ts", "// TODO three\n//  goes on\n");
        put(&mut notes, "z.ts", "\n// fixme four");
        let files = ["src/b.ts", "src/a/c.ts", "z.ts"].map(str::to_owned);
        notes.whole(&files.into(), false);
        notes
    }

    fn top(notes: &Notes) -> Vec<String> {
        rows(&notes.nodes(&Statuses::default(), None, "shop"))
    }

    fn under(notes: &Notes, parent: Node) -> Vec<String> {
        rows(&notes.nodes(&Statuses::default(), Some(&parent), "shop"))
    }

    /// N40, NV-98: the tree has how many notes there are, the files with them, and in a file the notes with their places.
    #[test]
    fn n40_nv98_the_tree_of_the_files() {
        let notes = notes();
        assert_eq!(
            top(&notes),
            [
                "Found 4 TODO items in 3 files",
                "src/a/c.ts | 1",
                "src/b.ts | 2",
                "z.ts | 1"
            ]
        );
        let file = Node::File("src/b.ts".into());
        assert_eq!(
            under(&notes, file.clone()),
            ["TODO one | 1:4", "FIXME two | 2:15"]
        );
        let other = Node::File("src/a/c.ts".into());
        assert_eq!(under(&notes, other), ["TODO three goes on | 1:4"]);
        let there = notes.nodes(&Statuses::default(), Some(&file), "shop");
        let second = there[1].id.clone();
        let node = Node::of(&second).unwrap();
        assert_eq!(node, Node::Note("src/b.ts".into(), 1));
        assert_eq!(
            notes.place_of(&node).unwrap().range.start,
            Position::new(1, 14)
        );
        assert_eq!(
            notes.place_of(&file).unwrap().range.start,
            Position::new(0, 3)
        );
    }

    /// N40, NV-98: by folders, a folder has its files; the ones at the top have the name of the project.
    #[test]
    fn n40_nv98_the_tree_by_folders() {
        let mut notes = notes();
        put(&mut notes, "src/a.ts", "// TODO five");
        notes.shown.by_folder = true;
        assert_eq!(
            top(&notes)[1..],
            ["shop | 1", "src | 3", "src/a | 1"].map(str::to_owned)
        );
        let folder = |path: &str| under(&notes, Node::Folder(path.into()));
        assert_eq!(folder("src"), ["a.ts | 1", "b.ts | 2"]);
        assert_eq!(folder("src/a"), ["c.ts | 1"]);
        assert_eq!(folder(""), ["z.ts | 1"]);
    }

    /// N40, NV-98, NV-99: a filter leaves the notes of its patterns, and a note keeps its number in the file.
    #[test]
    fn n40_nv98_a_filter_leaves_its_notes() {
        let mut notes = notes();
        notes.shown.filter = Some(r"\bfixme\b.*".into());
        assert_eq!(
            top(&notes),
            [
                r"Found 2 TODO items in 2 files | \bfixme\b.*",
                "src/b.ts | 1",
                "z.ts | 1"
            ]
        );
        let there = notes.nodes(
            &Statuses::default(),
            Some(&Node::File("src/b.ts".into())),
            "shop",
        );
        assert_eq!(
            Node::of(&there[0].id),
            Some(Node::Note("src/b.ts".into(), 1))
        );
    }

    /// N40, NV-98: the tab of the file in front, and the scopes: the files of a list, the directory of the file.
    #[test]
    fn n40_nv98_the_tabs_and_the_scopes() {
        let mut notes = notes();
        notes.shown.tab = Tab::File;
        assert_eq!(top(&notes), ["No TODO items found"]);
        assert!(notes.told(Some("out/x.ts"), Vec::new()));
        assert!(!notes.told(Some("out/x.ts"), Vec::new()));
        let own = notes_of("typescript", "// TODO x", &Patterns::default());
        notes.put_front("another.ts", own.clone());
        assert_eq!(top(&notes), ["No TODO items found"]);
        notes.put_front("out/x.ts", own);
        assert_eq!(top(&notes), ["Found 1 TODO item in 1 file", "out/x.ts | 1"]);
        assert_eq!(
            under(&notes, Node::File("out/x.ts".into())),
            ["TODO x | 1:4"]
        );
        let other = Node::Note("src/b.ts".into(), 0);
        assert_eq!(notes.place_of(&other), None, "a note of another file");
        assert!(notes.told(Some("y.ts"), Vec::new()));
        assert_eq!(top(&notes), ["No TODO items found"], "not read yet");
        notes.told(Some("out/x.ts"), Vec::new());

        notes.shown.tab = Tab::Scope;
        assert_eq!(top(&notes), ["No TODO items found | Open Files"]);
        assert!(notes.told(Some("out/x.ts"), vec!["z.ts".into()]));
        assert_eq!(top(&notes)[1..], ["z.ts | 1".to_owned()]);
        notes.shown.scope = Scope::Directory;
        assert!(notes.told(Some("src/a/d.ts"), Vec::new()));
        assert_eq!(top(&notes)[1..], ["src/a/c.ts | 1".to_owned()]);
        assert!(notes.told(Some("sr/x.ts"), Vec::new()));
        assert_eq!(top(&notes).len(), 1, "`src` only begins with this name");
        assert!(notes.told(Some("y.ts"), Vec::new()));
        assert_eq!(top(&notes).len(), 4);
        notes.shown.tab = Tab::Changes;
        assert_eq!(top(&notes), ["No TODO items found"]);
    }

    /// N40: the files are looked at when the window asks, then the ones that changed; many of them are the whole project.
    #[test]
    fn n40_what_is_looked_at() {
        let mut notes = Notes::default();
        notes.changed("a.ts");
        notes.all_changed();
        assert!(!notes.begins());
        notes.asked();
        assert!(notes.begins());
        assert!(!notes.begins(), "one thread is enough");
        assert_eq!(notes.take_wanted(), Some(Wanted::All));
        notes.changed("a.ts");
        notes.changed("b.ts");
        let two = ["a.ts", "b.ts"].map(str::to_owned);
        assert_eq!(notes.take_wanted(), Some(Wanted::Files(two.into())));
        assert_eq!(notes.take_wanted(), None);
        assert!(!notes.begins());
        for file in 0..=MANY {
            notes.changed(&file.to_string());
        }
        assert!(notes.begins());
        assert_eq!(notes.take_wanted(), Some(Wanted::All));
        notes.asked();
        assert_eq!(notes.take_wanted(), None, "the notes are there");
    }

    /// N40: a file without notes leaves the list, a directory takes its files along; the same notes are no news.
    #[test]
    fn n40_the_files_come_and_go() {
        let mut notes = notes();
        assert!(!put(&mut notes, "z.ts", "\n// fixme four"));
        assert!(put(&mut notes, "z.ts", "\n\n// fixme four"));
        assert!(put(&mut notes, "z.ts", "four"));
        assert!(!notes.knows("z.ts"));
        assert!(!put(&mut notes, "z.ts", "four"));
        assert!(!notes.gone("sr"));
        assert!(notes.gone("src/a"));
        assert_eq!(
            top(&notes),
            ["Found 2 TODO items in 1 file", "src/b.ts | 2"]
        );
        notes.whole(&BTreeSet::new(), true);
        assert_eq!(
            top(&notes),
            ["No TODO items found | only the first 10 000 lines"]
        );
    }

    /// N40, NV-99: a pattern that is no expression is told in the window.
    #[test]
    fn n40_nv99_a_wrong_pattern_is_told() {
        let patterns = Patterns::of(&["(".to_owned()], &[], true);
        let notes = Notes {
            patterns: Arc::new(patterns),
            ..Notes::default()
        };
        assert_eq!(top(&notes), ["Not a pattern: (", "Looking for TODO items…"]);
    }

    /// N40, NV-99: the icon of a note is the one of its pattern.
    #[test]
    fn n40_nv99_a_note_has_the_icon_of_its_pattern() {
        let patterns = ["one", "two ;; important", "three ;; question"].map(str::to_owned);
        let mut notes = Notes {
            patterns: Arc::new(Patterns::of(&patterns, &[], true)),
            ..Notes::default()
        };
        put(&mut notes, "a.ts", "// one\n// two\n// three\n");
        let file = Node::File("a.ts".into());
        let there = notes.nodes(&Statuses::default(), Some(&file), "shop");
        let icons: Vec<_> = there.into_iter().map(|node| node.icon).collect();
        let expected = [Severity::Information, Severity::Warning, Severity::Hint];
        assert_eq!(icons, expected.map(|it| Some(Icon::Severity(it))));
    }
}

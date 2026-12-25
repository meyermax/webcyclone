//! Refactoring Preview (N17, docs/decisions/0187): the plan of a refactoring as a tree in the window Find — the code apart
//! from the comments and the strings, their files, the lines. What the person takes the tick from is left as it is; Do
//! Refactor does the rest, and a new search puts the preview away.

use std::sync::PoisonError;

use rust_i18n::t;
use webcyclone_core::api::{
    icons::Icon,
    languages::Location,
    positions::{self, Lines},
    text::Span,
    tool_windows::{CheckChange, TreeNode},
};

use super::{
    conflicts::Conflict,
    paths::Move,
    plan::{Change, Document, Group, Plan},
};
use crate::{
    editor::language::windows::{FIND_WINDOW, Shared},
    find_window::found::trimmed,
    window::State,
};

/// The ids of the nodes.
const SUMMARY: &str = "preview";
const GROUP: &str = "preview-group:";
const FILE: &str = "preview-file:";
const PLACE: &str = "preview-place:";
const CONFLICTS: &str = "preview-conflicts";
const CONFLICT: &str = "preview-conflict:";

/// A refactoring that waits for Do Refactor.
#[derive(Clone, Debug)]
pub struct Pending {
    /// What gets another name, and which.
    pub from: String,
    pub to: String,
    /// The file or the directory that moves with it.
    pub change: Option<Move>,
    pub plan: Plan,
    /// What is in the way (N46).
    pub conflicts: Vec<Conflict>,
}

impl Pending {
    /// The move of a file with the changes that follow it.
    pub fn of_a_move(change: Move, plan: Plan) -> Self {
        Self {
            from: change.from.clone(),
            to: change.to.clone(),
            change: Some(change),
            plan,
            conflicts: Vec::new(),
        }
    }
}

/// The places that a node stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Group(Group),
    File(Group, usize),
    Place(usize, usize),
    /// All of the conflicts, and one of them: nothing to tick.
    Conflicts,
    Conflict(usize),
}

impl Node {
    fn read(id: &str) -> Option<Self> {
        let numbers = |rest: &str| {
            let (first, second) = rest.split_once(':')?;
            Some((first.parse().ok()?, second.parse().ok()?))
        };
        if id == CONFLICTS {
            return Some(Self::Conflicts);
        }
        if let Some(rest) = id.strip_prefix(CONFLICT) {
            return rest.parse().ok().map(Self::Conflict);
        }
        if let Some(rest) = id.strip_prefix(GROUP) {
            return group_of(rest).map(Self::Group);
        }
        if let Some(rest) = id.strip_prefix(FILE) {
            let (group, document) = rest.split_once(':')?;
            return Some(Self::File(group_of(group)?, document.parse().ok()?));
        }
        let (document, change) = numbers(id.strip_prefix(PLACE)?)?;
        Some(Self::Place(document, change))
    }

    fn id(self) -> String {
        match self {
            Self::Group(group) => format!("{GROUP}{}", name_of(group)),
            Self::File(group, document) => format!("{FILE}{}:{document}", name_of(group)),
            Self::Place(document, change) => format!("{PLACE}{document}:{change}"),
            Self::Conflicts => CONFLICTS.to_owned(),
            Self::Conflict(at) => format!("{CONFLICT}{at}"),
        }
    }

    fn has(self, document: usize, number: usize, change: &Change) -> bool {
        match self {
            Self::Group(group) => change.group == group,
            Self::File(group, of) => of == document && change.group == group,
            Self::Place(of, place) => (of, place) == (document, number),
            Self::Conflicts | Self::Conflict(_) => false,
        }
    }
}

fn name_of(group: Group) -> &'static str {
    match group {
        Group::Code => "code",
        Group::Dynamic => "dynamic",
        Group::Mentions => "mentions",
        Group::Texts => "texts",
    }
}

fn group_of(name: &str) -> Option<Group> {
    [Group::Code, Group::Dynamic, Group::Mentions, Group::Texts]
        .into_iter()
        .find(|group| name_of(*group) == name)
}

impl Pending {
    fn changes(&self, node: Node) -> impl Iterator<Item = &Change> {
        let documents = self.plan.documents.iter().enumerate();
        documents.flat_map(move |(at, document)| {
            let changes = document.changes.iter().enumerate();
            let inside = changes.filter(move |(number, change)| node.has(at, *number, change));
            inside.map(|(_, change)| change)
        })
    }

    /// Checks or clears everything the node stands for.
    fn check(&mut self, node: Node, checked: bool) {
        for (at, document) in self.plan.documents.iter_mut().enumerate() {
            for (number, change) in document.changes.iter_mut().enumerate() {
                if node.has(at, number, change) {
                    change.is_left_out = !checked;
                }
            }
        }
    }

    /// A node that has others below it: how many places, and the tick when one of them at least is not left out.
    fn above(&self, node: Node, label: &str, icon: Option<Icon>) -> TreeNode {
        TreeNode {
            detail: Some(self.changes(node).count().to_string()),
            icon,
            expandable: true,
            expanded: true,
            check: Some(self.changes(node).any(|change| !change.is_left_out)),
            ..TreeNode::new(node.id(), label)
        }
    }

    fn all_conflicts(&self) -> Option<TreeNode> {
        let title = t!("editor.refactor.conflicts.title");
        (!self.conflicts.is_empty()).then(|| TreeNode {
            detail: Some(self.conflicts.len().to_string()),
            expandable: true,
            expanded: true,
            ..TreeNode::new(CONFLICTS, title.as_ref())
        })
    }

    fn children(&self, parent: Option<&str>) -> Vec<TreeNode> {
        let documents = self.plan.documents.iter().enumerate();
        match parent.map(Node::read) {
            None => {
                let (places, files) = self.plan.count();
                let summary = t!(
                    "editor.refactor.preview.summary",
                    from = self.from,
                    to = self.to,
                    places = places,
                    files = files
                );
                let groups = [
                    (Group::Code, t!("editor.refactor.preview.code")),
                    (Group::Dynamic, t!("editor.refactor.preview.dynamic")),
                    (Group::Mentions, t!("editor.refactor.preview.mentions")),
                    (Group::Texts, t!("editor.refactor.preview.texts")),
                ];
                let groups = groups
                    .into_iter()
                    .map(|(group, label)| (Node::Group(group), label));
                let shown = groups.filter(|(node, _)| self.changes(*node).next().is_some());
                std::iter::once(TreeNode::new(SUMMARY, summary.as_ref()))
                    .chain(self.all_conflicts())
                    .chain(shown.map(|(node, label)| self.above(node, &label, None)))
                    .collect()
            }
            Some(Some(Node::Conflicts)) => {
                let conflicts = self.conflicts.iter().enumerate();
                let nodes = conflicts.map(|(at, conflict)| TreeNode {
                    detail: Some(conflict.place()),
                    ..TreeNode::new(Node::Conflict(at).id(), conflict.what.as_str())
                });
                nodes.collect()
            }
            Some(Some(Node::Group(group))) => documents
                .map(|(at, document)| (Node::File(group, at), document))
                .filter(|(node, _)| self.changes(*node).next().is_some())
                .map(|(node, document)| {
                    self.above(
                        node,
                        &document.name,
                        Some(Icon::File(document.name.clone())),
                    )
                })
                .collect(),
            Some(Some(Node::File(group, at))) => {
                let document = self.plan.documents.get(at);
                document.map_or_else(Vec::new, |document| places(document, at, group))
            }
            Some(_) => Vec::new(),
        }
    }

    fn location(&self, node: Node) -> Option<Location> {
        let (document, change) = match node {
            Node::Place(document, change) => (document, change),
            Node::Conflict(at) => {
                let conflict = self.conflicts.get(at)?;
                return Some(Location {
                    path: conflict.path.clone(),
                    range: conflict.range,
                });
            }
            _ => return None,
        };
        let document = self.plan.documents.get(document)?;
        let range = document.changes.get(change)?.range.clone();
        Some(Location {
            path: document.name.clone(),
            range: Lines::new(&document.text).range(&document.text, range),
        })
    }
}

/// The lines of a file, the place marked and what comes there after it.
fn places(document: &Document, at: usize, group: Group) -> Vec<TreeNode> {
    let text: &str = &document.text;
    let lines = Lines::new(text);
    let changes = document.changes.iter().enumerate();
    let nodes = changes.filter(|(_, change)| change.group == group);
    let nodes = nodes.map(|(number, change)| {
        let range = lines.range(text, change.range.clone());
        let line = lines.line(text, range.start.line as usize);
        let line = &text[line.unwrap_or_default()];
        let (label, shift) = trimmed(line);
        let end = match range.end.line == range.start.line {
            true => range.end.character,
            false => positions::utf16_len(line),
        };
        let start = range.start;
        TreeNode {
            matches: vec![Span {
                start: start.character.saturating_sub(shift),
                end: end.saturating_sub(shift),
            }],
            detail: Some(format!(
                "→ {}   {}:{}",
                change.new,
                start.line + 1,
                start.character + 1
            )),
            check: Some(!change.is_left_out),
            ..TreeNode::new(Node::Place(at, number).id(), label)
        }
    });
    nodes.collect()
}

impl Shared {
    fn pending(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        let refactoring = self.find.refactoring.lock();
        refactoring.unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows a refactoring in the window Find in place of what it has.
    pub(in crate::editor) fn show_preview(&self, pending: Pending) {
        *self.pending() = Some(pending);
        let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
        let _ = self.tool_windows.show(FIND_WINDOW.into(), true);
    }

    /// Keeps a refactoring that is done at once, without showing it.
    pub(in crate::editor) fn hold(&self, pending: Pending) {
        *self.pending() = Some(pending);
    }

    /// Takes the refactoring out of the window: to do it, or to forget it.
    pub(in crate::editor) fn take_preview(&self) -> Option<Pending> {
        let pending = self.pending().take();
        if pending.is_some() {
            let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
            // The searches are there again.
            self.find.select();
        }
        pending
    }

    pub(in crate::editor) fn has_preview(&self) -> bool {
        self.pending().is_some()
    }

    /// What the window Find shows below a node, while it has a preview.
    pub(in crate::editor) fn preview_children(
        &self,
        parent: Option<&str>,
    ) -> Option<Vec<TreeNode>> {
        let pending = self.pending();
        pending.as_ref().map(|pending| pending.children(parent))
    }

    /// A tick of the preview. All of the tree is asked again: the ticks above and below it follow.
    pub(in crate::editor) fn check_preview(&self, change: &CheckChange) {
        let is_checked = match (self.pending().as_mut(), Node::read(&change.element)) {
            (Some(pending), Some(node)) => {
                pending.check(node, change.checked);
                true
            }
            _ => false,
        };
        if is_checked {
            let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
        }
    }

    /// The place of a line of the preview.
    pub(crate) fn preview_place(&self, node: &str) -> Option<Location> {
        self.pending().as_ref()?.location(Node::read(node)?)
    }
}

/// Whether the window Find has a preview: the buttons Do Refactor and Cancel work.
pub fn is_shown(s: &State) -> bool {
    let link = s.editor.link.as_ref();
    let shared = link.and_then(|link| link.windows.shared());
    shared.is_some_and(|shared| shared.has_preview())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Pending {
        let mut plan = Plan::default();
        let main = "import './user';\n  // user.ts\n";
        plan.add(
            "main.ts".into(),
            main.into(),
            vec![
                Change::code(8..14, "./client"),
                Change {
                    group: Group::Mentions,
                    ..Change::code(22..29, "client.ts")
                },
            ],
        );
        plan.add(
            "b.ts".into(),
            "'./user'".into(),
            vec![Change::code(1..7, "./client")],
        );
        let change = Move {
            from: "user.ts".into(),
            to: "client.ts".into(),
            is_directory: false,
        };
        Pending::of_a_move(change, plan)
    }

    fn shown(pending: &Pending, parent: Option<&str>) -> Vec<String> {
        let nodes = pending.children(parent).into_iter();
        let shown = nodes.map(|node| {
            let tick = match node.check {
                Some(true) => "x",
                Some(false) => "-",
                None => " ",
            };
            format!("{tick} {} {}", node.id, node.detail.unwrap_or_default())
        });
        shown.collect()
    }

    /// N17: the code is apart from the comments, each with its files and their lines.
    #[test]
    fn n17_the_preview_is_a_tree_of_groups_files_and_lines() {
        let pending = pending();
        assert_eq!(
            shown(&pending, None),
            [
                "  preview ",
                "x preview-group:code 2",
                "x preview-group:mentions 1"
            ]
        );
        assert_eq!(
            shown(&pending, Some("preview-group:code")),
            ["x preview-file:code:0 1", "x preview-file:code:1 1"]
        );
        assert_eq!(
            shown(&pending, Some("preview-group:mentions")),
            ["x preview-file:mentions:0 1"]
        );
        let line = &pending.children(Some("preview-file:mentions:0"))[0];
        assert_eq!(line.id, "preview-place:0:1");
        assert_eq!(line.detail.as_deref(), Some("→ client.ts   2:6"));
        assert_eq!(
            line.matches,
            [Span { start: 3, end: 10 }],
            "without the indent"
        );
        let place = pending.location(Node::Place(0, 1)).unwrap();
        assert_eq!(
            (place.path.as_str(), place.range.start.line),
            ("main.ts", 1)
        );
    }

    /// N17: a tick stands for what is below it, and what has none is not counted.
    #[test]
    fn n17_a_tick_leaves_out_what_is_below_it() {
        let mut pending = pending();
        let read = |id: &str| Node::read(id).unwrap();
        pending.check(read("preview-file:code:0"), false);
        assert_eq!(
            shown(&pending, Some("preview-group:code")),
            ["- preview-file:code:0 1", "x preview-file:code:1 1"]
        );
        assert_eq!(pending.plan.count(), (2, 2), "the comment stays");
        pending.check(read("preview-place:1:0"), false);
        assert_eq!(shown(&pending, None)[1], "- preview-group:code 2");
        pending.check(read("preview-group:code"), true);
        assert_eq!(pending.plan.count(), (3, 2));
        assert!(Node::read("usage:1").is_none() && Node::read("preview").is_none());
    }
}

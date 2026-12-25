//! A value that opens where it stands (R10, R21, docs/decisions/0203): over the code, in the console. The rows are the ones of
//! a tree, what is in a value is asked for when the person opens it.

use std::collections::{BTreeSet, HashMap};

use rune::{Cursor, El, TextStyle, Tx, row, text};
use webcyclone_core::api::{texts::Label, themes::ColorRole, tool_windows::TreeNode};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use crate::{icons, window::State};

pub const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
const ROW: f32 = 22.;
const INDENT: f32 = 16.;
const ARROW: f32 = 16.;

pub fn row_key(node: &str) -> String {
    let node = node.replace('%', "%25").replace('/', "%2F");
    format!("debugger-value-{node}")
}

/// A value with what of it is open.
#[derive(Clone, Debug)]
pub struct Opened {
    pub root: TreeNode,
    parts: HashMap<String, Vec<TreeNode>>,
    open: BTreeSet<String>,
}

impl Opened {
    pub fn new(root: TreeNode, is_open: bool) -> Self {
        let open = (is_open && root.expandable).then(|| root.id.clone());
        Self {
            open: open.into_iter().collect(),
            root,
            parts: HashMap::new(),
        }
    }

    pub fn is_open(&self, node: &str) -> bool {
        self.open.contains(node)
    }

    /// Opens a node, or closes it. Whether what is in it has to be asked for.
    pub fn toggle(&mut self, node: &str) -> bool {
        if self.open.remove(node) {
            return false;
        }
        self.open.insert(node.to_owned());
        !self.parts.contains_key(node)
    }

    /// What is in a node came.
    pub fn put(&mut self, of: String, nodes: Vec<TreeNode>) {
        self.parts.insert(of, nodes);
    }

    /// The rows from top to bottom, with how deep each is.
    pub fn rows(&self) -> Vec<(usize, &TreeNode)> {
        let mut rows = Vec::new();
        let mut waiting = vec![(0, &self.root)];
        while let Some((depth, node)) = waiting.pop() {
            rows.push((depth, node));
            if self.is_open(&node.id)
                && let Some(parts) = self.parts.get(&node.id)
            {
                waiting.extend(parts.iter().rev().map(|part| (depth + 1, part)));
            }
        }
        rows
    }
}

fn name_of(node: &TreeNode) -> &str {
    match &node.label {
        Label::Data(name) => name,
        // The names of the values are data.
        Label::Message(_) => "",
    }
}

/// `total = 42`; a value without a name is only what it is.
pub fn words_of(node: &TreeNode) -> String {
    let value = node.detail.as_deref().unwrap_or_default();
    match name_of(node) {
        "" => value.to_owned(),
        name => format!("{name} = {value}"),
    }
}

/// A row of a value; a press opens what is in it.
pub fn line(
    node: &TreeNode,
    depth: usize,
    is_open: bool,
    is_selected: bool,
    look: &Look,
    press: impl Fn(&mut State, &str) + 'static,
) -> El {
    let arrow = row().w(ARROW).h_full().shrink_by(0.).center_y();
    let arrow = match node.expandable {
        true => arrow.child(icons::chevron(is_open).element(look.dark, ARROW, None)),
        false => arrow,
    };
    let words = |words: &str, color| text(words.to_owned()).font(TEXT).color(color).nowrap();
    let name = Some(name_of(node)).filter(|name| !name.is_empty());
    let name = name.map(|name| words(name, look.color(ColorRole::Graph4)));
    let is = name.is_some().then(|| words(" = ", look.muted()));
    let value = node.detail.as_deref().unwrap_or_default();
    let id = node.id.clone();
    let line = row()
        .key(row_key(&node.id))
        .role("treeitem")
        .label(words_of(node))
        .says_selected(is_selected)
        .w_full()
        .h(ROW)
        .shrink_by(0.)
        .pl(INDENT * depth as f32)
        .pr(8.)
        .center_y()
        .radius(3.)
        .preserve_focus_on_press(true)
        .child(arrow)
        .children(name)
        .children(is)
        .child(words(value, look.popup_text()).truncate());
    let line = match is_selected {
        true => line.fill(look.selected_row()),
        false => line,
    };
    match node.expandable {
        true => line
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, _: &mut Tx| press(s, &id)),
        false => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, expandable: bool) -> TreeNode {
        TreeNode {
            id: id.into(),
            label: Label::Data(id.into()),
            matches: Vec::new(),
            detail: Some("1".into()),
            icon: None,
            expandable,
            expanded: false,
            busy: false,
            path: None,
            check: None,
        }
    }

    /// R10: the rows are the open nodes with their parts, each deeper than the one it is in; a node is asked about once.
    #[test]
    fn r10_the_rows_of_a_value() {
        let mut opened = Opened::new(node("q", true), true);
        let rows = |opened: &Opened| -> Vec<(usize, String)> {
            let rows = opened.rows().into_iter();
            rows.map(|(depth, node)| (depth, node.id.clone())).collect()
        };
        let row = |depth, id: &str| (depth, id.to_owned());
        assert_eq!(rows(&opened), [row(0, "q")]);
        opened.put("q".into(), vec![node("q/a", true), node("q/b", false)]);
        assert_eq!(rows(&opened), [row(0, "q"), row(1, "q/a"), row(1, "q/b")]);
        assert!(opened.toggle("q/a"));
        opened.put("q/a".into(), vec![node("q/a/c", false)]);
        let open = [row(0, "q"), row(1, "q/a"), row(2, "q/a/c"), row(1, "q/b")];
        assert_eq!(rows(&opened), open);
        assert!(!opened.toggle("q/a"), "it is closed");
        assert!(!opened.toggle("q/a"), "what is in it is known");
        assert!(!Opened::new(node("q", false), true).is_open("q"));
        assert_eq!(words_of(&node("total", false)), "total = 1");
        assert_eq!(words_of(&node("", false)), "1");
        assert_eq!(row_key("q/a%2F"), "debugger-value-q%2Fa%252F");
    }
}

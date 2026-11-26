// Changed by The WebCyclone Authors, see third_party/README.md.
use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

use gpui::{HighlightStyle, SharedString};
use gpui_base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit as BaseInputEdit, InputHighlighter,
    InputHighlighterFactory,
};
use ropey::Rope;
use tree_sitter::{InputEdit, Point};

use super::{
    LanguageRegistry, SyntaxHighlighter,
    background_parse::{BackgroundParse, LARGE_DOCUMENT_BYTES, drop_in_background},
};

pub(crate) fn input_highlighter_factory() -> InputHighlighterFactory {
    Rc::new(|language| {
        LanguageRegistry::singleton().has_parser(language).then(|| {
            Box::new(TreeSitterInputHighlighter::new(language)) as Box<dyn InputHighlighter>
        })
    })
}

/// Read the syntax highlighter of an editor: its language, its text and its trees. `None` until the
/// first render creates it, and when there is no parser for the language.
///
/// The text is always the text of the editor. A tree is behind it while a parse runs in the
/// background: then it has only been moved by the edits, and
/// [`has_changes`](tree_sitter::Node::has_changes) of its root node is true.
pub fn read_syntax_highlighter<R>(
    editor: &EditorState,
    read: impl FnOnce(&SyntaxHighlighter) -> R,
) -> Option<R> {
    editor.read_highlighter(|highlighter| read_input_highlighter(highlighter, read))?
}

/// The same for a highlighter at hand.
pub(crate) fn read_input_highlighter<R>(
    highlighter: &dyn InputHighlighter,
    read: impl FnOnce(&SyntaxHighlighter) -> R,
) -> Option<R> {
    let highlighter = highlighter
        .as_any()?
        .downcast_ref::<TreeSitterInputHighlighter>()?;
    Some(read(&highlighter.inner.borrow()))
}

const SYNC_PARSE_TIMEOUT: Duration = Duration::from_millis(2);

struct TreeSitterInputHighlighter {
    inner: Rc<RefCell<SyntaxHighlighter>>,
    background: BackgroundParse,
}

impl TreeSitterInputHighlighter {
    fn new(language: &str) -> Self {
        let inner = Rc::new(RefCell::new(SyntaxHighlighter::new(language)));
        Self {
            background: BackgroundParse::new(inner.clone()),
            inner,
        }
    }

    /// Take `edits` that lead to `text`: move the trees by them and parse in the background. A text
    /// that is shown for the first time and is not large may be parsed at once, so it does not appear
    /// without colours; nobody types at that moment.
    fn edit(
        &mut self,
        edits: &[InputEdit],
        text: &Rope,
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        let mut highlighter = self.inner.borrow_mut();
        let old_len = highlighter.text().len();
        // The nodes of a text that is gone say nothing about the new one.
        if edits
            .iter()
            .any(|edit| edit.start_byte == 0 && edit.old_end_byte >= old_len && old_len > 0)
        {
            self.background.cancel();
            let replaced = highlighter.forget_trees();
            drop_in_background(replaced, cx.background_executor());
        }
        if highlighter.tree().is_none() {
            if text.len() <= LARGE_DOCUMENT_BYTES {
                self.background.cancel();
                // Without a tree the edits have nothing to move: the text is new.
                if highlighter.update_edits(&[], text, Some(SYNC_PARSE_TIMEOUT)) {
                    return;
                }
            }
            highlighter.edit_tree(None, text);
        } else {
            for edit in edits {
                highlighter.edit_tree(Some(*edit), text);
            }
        }
        drop(highlighter);
        self.background.edited(edits, folding, window, cx);
    }
}

impl SyntaxHighlighter {
    pub(crate) fn update_input(
        &mut self,
        edit: Option<BaseInputEdit>,
        text: &Rope,
        timeout: Option<Duration>,
    ) -> bool {
        self.update(edit.map(to_tree_sitter_edit), text, timeout)
    }
}

impl InputHighlighter for TreeSitterInputHighlighter {
    fn language(&self) -> SharedString {
        self.inner.borrow().language().clone()
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn update(
        &mut self,
        edit: Option<BaseInputEdit>,
        text: &Rope,
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        let edit = edit.map(to_tree_sitter_edit);
        self.edit(edit.as_slice(), text, folding, window, cx);
    }

    fn update_batch(
        &mut self,
        edits: &[(BaseInputEdit, Rope)],
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        let Some((_, text)) = edits.last() else {
            return;
        };
        let edits: Vec<InputEdit> = edits
            .iter()
            .map(|(edit, _)| to_tree_sitter_edit(*edit))
            .collect();
        self.edit(&edits, text, folding, window, cx);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.inner.borrow().styles(range, resolver)
    }
    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.inner
            .borrow()
            .tree()
            .map(extract_fold_ranges)
            .unwrap_or_default()
    }

    fn fold_ranges_for_edit(&self, range: Range<usize>, _: &Rope) -> Vec<FoldRange> {
        self.inner
            .borrow()
            .tree()
            .map(|tree| extract_fold_ranges_in_range(tree, range))
            .unwrap_or_default()
    }
}

fn to_tree_sitter_edit(edit: BaseInputEdit) -> InputEdit {
    InputEdit {
        start_byte: edit.start_byte,
        old_end_byte: edit.old_end_byte,
        new_end_byte: edit.new_end_byte,
        start_position: Point::new(edit.start_position.row, edit.start_position.column),
        old_end_position: Point::new(edit.old_end_position.row, edit.old_end_position.column),
        new_end_position: Point::new(edit.new_end_position.row, edit.new_end_position.column),
    }
}

pub(super) fn extract_fold_ranges(tree: &tree_sitter::Tree) -> Vec<FoldRange> {
    extract_fold_ranges_in_range(tree, 0..usize::MAX)
}

fn extract_fold_ranges_in_range(
    tree: &tree_sitter::Tree,
    byte_range: Range<usize>,
) -> Vec<FoldRange> {
    // Only the children that meet `bytes`: a node may have tens of thousands of them.
    fn collect(parent: tree_sitter::Node, bytes: &Range<usize>, ranges: &mut Vec<FoldRange>) {
        let mut cursor = parent.walk();
        let mut is_child = cursor.goto_first_child_for_byte(bytes.start).is_some();
        while is_child {
            let node = cursor.node();
            if node.start_byte() >= bytes.end {
                return;
            }
            let start = node.start_position().row;
            let end = node.end_position().row;
            if node.is_named() && end.saturating_sub(start) >= 2 {
                ranges.push(FoldRange::new(start, end));
                collect(node, bytes, ranges);
            }
            is_child = cursor.goto_next_sibling();
        }
    }

    let mut ranges = Vec::new();
    collect(tree.root_node(), &byte_range, &mut ranges);
    ranges.sort_by_key(|range| range.start_line);
    ranges.dedup_by_key(|range| range.start_line);
    ranges
}

//! Project tool window: the file tree of the opened directory.

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    dock::{BasePanel, Panel, PanelEvent},
    list::ListItem,
    tree::{TreeItem, TreeState, tree},
};
use gpui_kit::*;

use crate::fs_tree::{self, FsNode, Scan};

/// Emitted when the user picks a file in the tree.
#[derive(Debug, Clone)]
pub struct OpenFile(pub PathBuf);

/// Emitted once the background scan of the project directory finished.
#[derive(Debug, Clone)]
pub enum ScanFinished {
    Loaded { entries: usize, truncated: bool },
    Failed(String),
}

pub struct ProjectPanel {
    focus: FocusHandle,
    tree: Entity<TreeState>,
    root_name: SharedString,
}

impl ProjectPanel {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let root_name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());

        // The scan touches the disk, so it runs off the main thread (AR-4).
        cx.spawn(async move |this, cx| {
            let scan = cx
                .background_spawn(async move { fs_tree::scan(&root, fs_tree::DEFAULT_MAX_ENTRIES) })
                .await;
            this.update(cx, |this, cx| this.apply_scan(scan, cx)).ok();
        })
        .detach();

        Self {
            focus: cx.focus_handle(),
            tree,
            root_name: root_name.into(),
        }
    }

    fn apply_scan(&mut self, scan: std::io::Result<Scan>, cx: &mut Context<Self>) {
        match scan {
            Ok(scan) => {
                let entries = count_entries(&scan.root);
                let items: Vec<TreeItem> = scan.root.children.iter().map(to_tree_item).collect();
                self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
                cx.emit(ScanFinished::Loaded {
                    entries,
                    truncated: scan.truncated,
                });
            }
            Err(error) => cx.emit(ScanFinished::Failed(error.to_string())),
        }
        cx.notify();
    }
}

fn to_tree_item(node: &FsNode) -> TreeItem {
    // The item id is the full path: stable, unique, and enough to open the file.
    TreeItem::new(node.path.to_string_lossy().into_owned(), node.name.clone())
        .children(node.children.iter().map(to_tree_item))
}

fn count_entries(node: &FsNode) -> usize {
    node.children
        .iter()
        .map(|child| 1 + count_entries(child))
        .sum()
}

impl EventEmitter<PanelEvent> for ProjectPanel {}
impl EventEmitter<OpenFile> for ProjectPanel {}
impl EventEmitter<ScanFinished> for ProjectPanel {}

impl Focusable for ProjectPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ProjectPanel {
    fn panel_name(&self) -> &'static str {
        "ProjectPanel"
    }

    fn closable(&self, _: &App) -> bool {
        false
    }
}

impl Panel for ProjectPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Project"
    }
}

impl Render for ProjectPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = cx.weak_entity();
        div()
            .id("project-panel")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .child(div().px_2().py_1().text_xs().child(self.root_name.clone()))
            .child(div().flex_1().min_h_0().child(tree(
                &self.tree,
                move |ix, entry, selected, _, _| {
                    let item = ListItem::new(ix)
                        .selected(selected)
                        .pl(px(8. + 14. * entry.depth() as f32))
                        .child(entry.item().label.clone());
                    if entry.is_folder() {
                        return item;
                    }
                    let panel = panel.clone();
                    let path = PathBuf::from(Path::new(entry.item().id.as_ref()));
                    item.on_click(move |_, _, cx| {
                        panel
                            .update(cx, |_, cx| cx.emit(OpenFile(path.clone())))
                            .ok();
                    })
                },
            )))
    }
}

//! The places around the editors as the user left them, and putting them back in the next run (REL-3,
//! docs/decisions/0041): which place is shown, how big it is, which tool window is in front of it; the tool
//! windows the project has had, whose `open-at-start` does not count any more (docs/decisions/0090); and how the
//! trees of the tool windows were expanded and what was selected in them (docs/decisions/0140); which tab of their
//! content the windows with tabs in their titles showed (docs/decisions/0150).

use gpui_kit::{App, Context, Window};
use webcyclone_core::api::tool_windows::Dock;

use super::{KNOWN_WINDOWS, MainWindow, fitting_size, placement};
use crate::tool_windows::KeptTree;

/// A place around the editors that has tool windows.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceState {
    pub location: Dock,
    /// Whether the place is shown.
    pub is_open: bool,
    /// Its width, or its height at the bottom, in pixels.
    pub size: f32,
    /// The id of the tool window in front of it.
    pub front: Option<String>,
}

/// How the tree of a tool window was left.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeState {
    /// The id of the tool window.
    pub window: String,
    pub tree: KeptTree,
}

/// Which tab of its content a tool window showed (UI-25), when it was not the first one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTabState {
    /// The id of the tool window.
    pub window: String,
    /// The id of the tab.
    pub tab: String,
}

const LOCATIONS: [Dock; 3] = [Dock::Left, Dock::Right, Dock::Bottom];

impl MainWindow {
    /// The places that have tool windows now, on the left, on the right and at the bottom; a place that has none
    /// as it was when it had them last (docs/decisions/0090).
    pub fn place_states(&self, cx: &App) -> Vec<PlaceState> {
        let places = LOCATIONS.into_iter().filter_map(|location| {
            let placement = placement(location);
            let dock = self.places.of(placement).read(cx);
            if !dock.has_dock(placement) {
                let left = self.left_places.iter();
                return left
                    .into_iter()
                    .find(|left| left.location == location)
                    .cloned();
            }
            let front = self.front_panel(placement, cx).and_then(|front| {
                let mut shown = self.tool_windows.iter();
                let shown = shown.find(|shown| shown.panel_id() == front)?;
                Some(shown.panel.read(cx).tool_window().id.clone())
            });
            Some(PlaceState {
                location,
                is_open: dock.is_dock_open(placement),
                size: dock.dock_size(placement).unwrap_or_default().into(),
                front,
            })
        });
        places.collect()
    }

    /// How the trees of the tool windows are now, in the order of the windows; a tree as it starts is left out.
    pub fn tree_states(&self, cx: &App) -> Vec<TreeState> {
        let trees = self.tool_windows.iter().filter_map(|shown| {
            let panel = shown.panel.read(cx);
            let tree = panel.kept_tree()?;
            let window = panel.tool_window().id.clone();
            Some(TreeState { window, tree })
        });
        trees.collect()
    }

    /// Puts the trees of the tool windows back as they were left, as far as their windows are there.
    pub fn restore_trees(&mut self, trees: &[TreeState], cx: &mut Context<Self>) {
        for state in trees {
            if let Some(shown) = self.find_tool_window(&state.window, cx) {
                let panel = shown.panel.clone();
                panel.update(cx, |panel, cx| panel.restore_tree(&state.tree, cx));
            }
        }
    }

    /// The tabs of the content the tool windows show, in the order of the windows; a window that shows its first tab, or
    /// that has no tabs, is left out (UI-25).
    pub fn content_tab_states(&self, cx: &App) -> Vec<ContentTabState> {
        let tabs = self.tool_windows.iter().filter_map(|shown| {
            let panel = shown.panel.read(cx);
            let tab = panel.kept_tab(cx)?;
            let window = panel.tool_window().id.clone();
            Some(ContentTabState { window, tab })
        });
        tabs.collect()
    }

    /// Shows the tabs of the content as they were left, as far as their windows are there; a window whose view is not
    /// made yet shows the tab when it is (UI-25).
    pub fn restore_content_tabs(
        &mut self,
        tabs: &[ContentTabState],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for state in tabs {
            if let Some(shown) = self.find_tool_window(&state.window, cx) {
                let panel = shown.panel.clone();
                panel.update(cx, |panel, cx| panel.select_tab(&state.tab, window, cx));
            }
        }
    }

    /// The ids of the tool windows the project has had, the one seen last at the end: their `open-at-start` does
    /// not count any more (docs/decisions/0090).
    pub fn known_tool_windows(&self) -> Vec<String> {
        self.known_windows.clone()
    }

    /// Puts the places back as `places` says, as far as the tool windows of the plugins are there: a tool
    /// window that is gone, or that is in another place now, is not brought to the front. A place that has no
    /// tool windows yet keeps what `places` says of it for the windows that come into it later — the ones of
    /// third-party plugins are registered after this (docs/decisions/0090). A size that does not leave the editors
    /// their room is made smaller; one that is not a size is not taken. `known` are the tool windows the project
    /// had in that run: they are not new to it.
    pub fn restore_places(
        &mut self,
        places: &[PlaceState],
        known: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = std::mem::take(&mut self.known_windows);
        let earlier = known.iter().filter(|id| !now.contains(id)).cloned();
        let mut all: Vec<String> = earlier.collect();
        all.extend(now);
        all.drain(..all.len().saturating_sub(KNOWN_WINDOWS));
        self.known_windows = all;
        for state in places {
            let placement = placement(state.location);
            if !self.places.of(placement).read(cx).has_dock(placement) {
                self.leave_place(state.clone());
                continue;
            }
            let front = state.front.as_deref().and_then(|id| {
                let shown = self.find_tool_window(id, cx)?;
                (shown.placement == placement).then(|| shown.panel_id())
            });
            let size = fitting_size(state.size, placement, window);
            self.places.of(placement).update(cx, |dock, cx| {
                if let Some(front) = front {
                    dock.select_panel(front, window, cx);
                }
                if let Some(size) = size {
                    dock.set_dock_size(placement, size, window, cx);
                }
                if dock.is_dock_open(placement) != state.is_open {
                    dock.toggle_dock(placement, window, cx);
                }
            });
            self.leave_hidden_dock(placement, window, cx);
        }
        cx.notify();
    }
}

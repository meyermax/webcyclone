//! What the core asks of the tool window Find: its nodes, what an Enter opens, which files changed. Called on the threads
//! of the core and by the window; the searches are behind a lock that nobody holds while something is read.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use webcyclone_core::{
    api::{
        documents::Documents as _,
        languages::Location,
        tool_windows::{ToolWindows, TreeNode},
    },
    documents::DocumentService,
};

use super::{
    found::{self, Found},
    searches::{Searches, node_of},
};
use crate::editor::language::windows::FIND_WINDOW;

pub struct Service {
    searches: Mutex<Searches>,
    documents: DocumentService,
    tool_windows: Arc<dyn ToolWindows>,
}

impl Service {
    pub fn new(documents: DocumentService, tool_windows: Arc<dyn ToolWindows>) -> Self {
        Self {
            searches: Mutex::default(),
            documents,
            tool_windows,
        }
    }

    /// The searches, to look at or to change; [`Self::redraw`] shows the change.
    pub fn searches(&self) -> MutexGuard<'_, Searches> {
        self.searches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows what a search found, in its tab, with the focus in the window and the first place selected. The number of
    /// the tab.
    pub fn show(&self, found: Found) -> u64 {
        self.show_in_a_tab(found, false)
    }

    /// The same; `reuses`: in the place of another search ([`Searches::replace`]).
    pub fn show_in_a_tab(&self, found: Found, reuses: bool) -> u64 {
        let tab = match reuses {
            true => self.searches().replace(found),
            false => self.searches().add(found),
        };
        self.redraw();
        let _ = self.tool_windows.show(FIND_WINDOW.into(), true);
        self.select();
        tab
    }

    /// More of the search of a tab; what is selected stays. Whether the tab is still there.
    pub fn update(&self, tab: u64, found: Found) -> bool {
        let mut searches = self.searches();
        let is_first = searches
            .get(tab)
            .is_some_and(|search| search.found.places.is_empty());
        let is_there = searches.update(tab, found);
        let is_front = searches.front().is_some_and(|front| front.id == tab);
        drop(searches);
        if is_front {
            self.redraw();
            if is_first {
                self.select();
            }
        }
        is_there
    }

    /// What a search found that was made again in its tab. Whether the tab is still there.
    pub fn again(&self, tab: u64, found: Found) -> bool {
        let mut searches = self.searches();
        let Some(search) = searches.get_mut(tab) else {
            return false;
        };
        search.found = Arc::new(found);
        search.lines.clear();
        drop(searches);
        self.redraw();
        true
    }

    /// The window asks for its nodes again.
    pub fn redraw(&self) {
        let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
    }

    /// Selects the node of the tab in front: the one that was selected in it, or its first place.
    pub fn select(&self) {
        let node = self.searches().to_select();
        if let Some(node) = node {
            let _ = self.tool_windows.select(FIND_WINDOW.into(), node);
        }
    }

    /// The nodes below `parent`, of the tab in front.
    pub async fn children(&self, parent: Option<String>) -> Vec<TreeNode> {
        let Some(parent) = parent else {
            let front = self.searches().front().cloned();
            let nodes = front.map(|search| (search.id, search.found.files()));
            return nodes.map_or_else(Vec::new, |(tab, nodes)| of_tab(tab, nodes));
        };
        let Some((tab, path)) =
            node_of(&parent).and_then(|(tab, node)| Some((tab, found::path_of(node)?)))
        else {
            return Vec::new();
        };
        let Some((found, shown)) = self.searches().get(tab).map(|search| {
            let shown = search.lines.get(path).cloned();
            (search.found.clone(), shown)
        }) else {
            return Vec::new();
        };
        if found.has_lines() {
            return of_tab(tab, found.places_in(path, ""));
        }
        if let Some(shown) = shown.filter(|_| found.is_outdated) {
            return shown;
        }
        let text = self.documents.read(path.to_owned()).await;
        let nodes = of_tab(tab, found.places_in(path, &text.unwrap_or_default()));
        if !found.is_outdated
            && let Some(search) = self.searches().get_mut(tab)
            && Arc::ptr_eq(&search.found, &found)
        {
            search.lines.insert(path.to_owned(), nodes.clone());
        }
        nodes
    }

    /// The place of a node, of a file its first one.
    pub fn place_of(&self, id: &str) -> Option<Location> {
        let (tab, node) = node_of(id)?;
        let searches = self.searches();
        let (_, place) = searches.get(tab)?.found.place_of(node)?;
        Some(place.clone())
    }

    /// The place an Enter on a node opens. On a file it is its first one, which is selected: the file stays open in the
    /// tree, though the tree collapsed it.
    pub fn opened(&self, id: &str) -> Option<Location> {
        let (tab, node) = node_of(id)?;
        let searches = self.searches();
        let search = searches.get(tab)?;
        let (number, place) = search.found.place_of(node)?;
        let (place, first) = (place.clone(), search.id_of(number));
        drop(searches);
        if found::path_of(node).is_some() {
            let _ = self.tool_windows.select(FIND_WINDOW.into(), first);
        }
        Some(place)
    }

    /// The place after the one of the node `selected`, or before it, in the order of the window; it is selected. Without a
    /// place there, the first one or the last one.
    pub fn next(&self, selected: Option<&str>, forward: bool) -> Option<Location> {
        let mut searches = self.searches();
        searches.keep_selected(selected.map(str::to_owned));
        let search = searches.front()?;
        let node = search.selected().and_then(node_of).map(|(_, node)| node);
        let number = search.found.next(node, forward)?;
        let place = search.found.places.get(number)?.location.clone();
        let node = search.id_of(number);
        searches.keep_selected(Some(node.clone()));
        drop(searches);
        let _ = self.tool_windows.select(FIND_WINDOW.into(), node);
        Some(place)
    }

    /// Files changed, in the editor or on the disk: a search that found something in them says that it is outdated and
    /// keeps the lines it showed (NAV-3; finding 7 of the review of stage 2).
    pub fn changed<'a>(&self, paths: impl Iterator<Item = &'a str> + Clone) {
        let mut searches = self.searches();
        let mut is_seen = false;
        let front = searches.front().map(|search| search.id);
        for search in searches.all_mut() {
            let found = &search.found;
            if !found.is_outdated && paths.clone().any(|path| found.is_in(path)) {
                Arc::make_mut(&mut search.found).is_outdated = true;
                is_seen |= Some(search.id) == front;
            }
        }
        drop(searches);
        if is_seen {
            self.redraw();
        }
    }
}

/// The nodes of a search with the number of its tab in their ids.
fn of_tab(tab: u64, mut nodes: Vec<TreeNode>) -> Vec<TreeNode> {
    for node in &mut nodes {
        node.id = format!("{tab}/{}", node.id);
    }
    nodes
}

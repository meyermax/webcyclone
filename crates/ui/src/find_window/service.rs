//! What the core asks of the tool window Find: its nodes, what an Enter opens, which files changed. Called on the threads
//! of the core and by the window; the searches are behind a lock that nobody holds while something is read.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    api::{
        documents::Documents as _,
        languages::Location,
        positions,
        tool_windows::{ToolWindows, TreeNode},
    },
    documents::{DocumentService, disk},
};

use super::{
    found::Found,
    searches::{Lines, Replacement, Searches, node_of},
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

    /// What takes the place of the matches of a tab (N33).
    pub fn replaces_with(&self, tab: u64, replacement: Option<Replacement>) {
        if let Some(search) = self.searches().get_mut(tab) {
            search.replacement = replacement;
        }
    }

    /// More of the search of a tab; what is selected stays. Whether the tab is still there.
    pub fn update(&self, tab: u64, found: Found) -> bool {
        let mut searches = self.searches();
        let is_first = searches
            .get(tab)
            .is_some_and(|search| search.found().places.is_empty());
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
        search.begins_again(found);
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
        let (tab, row) = match parent.as_deref().map(node_of) {
            Some(Some((tab, row))) => (Some(tab), Some(row)),
            Some(None) => return Vec::new(),
            None => (self.searches().front().map(|search| search.id), None),
        };
        let Some(tab) = tab else {
            return Vec::new();
        };
        let Some((tree, summary)) = self
            .searches()
            .get(tab)
            .map(|search| (search.tree().clone(), search.summary()))
        else {
            return Vec::new();
        };
        let mut nodes = Vec::new();
        if row.is_none() {
            nodes.push(summary);
        }
        nodes.extend(tree.groups_in(row));
        nodes.extend(self.rows_of(tab, tree.places_in(row)).await);
        for node in &mut nodes {
            node.id = format!("{tab}/{}", node.id);
        }
        nodes
    }

    /// The rows of places with their lines, which are read from the files when the search did not give them.
    async fn rows_of(&self, tab: u64, places: &[usize]) -> Vec<TreeNode> {
        let Some(found) = self.searches().get(tab).map(|it| it.found().clone()) else {
            return Vec::new();
        };
        let mut rows = Vec::with_capacity(places.len());
        // The places of a file come one after another.
        let mut last: Option<(&str, Lines)> = None;
        for number in places {
            let Some(place) = found.places.get(*number) else {
                continue;
            };
            if let Some(line) = &place.line {
                rows.push(found.row_of(*number, line));
                continue;
            }
            let path = place.location.path.as_str();
            let lines = match last.take() {
                Some((of, lines)) if of == path => lines,
                _ => self.lines_of(tab, &found, path).await,
            };
            if let Some(line) = lines.get(number) {
                rows.push(found.row_of(*number, line));
            }
            last = Some((path, lines));
        }
        rows
    }

    /// The lines of the places of a file.
    async fn lines_of(&self, tab: u64, found: &Arc<Found>, path: &str) -> Lines {
        let shown = self
            .searches()
            .get(tab)
            .and_then(|search| search.lines(path).cloned());
        if let Some(shown) = shown {
            return shown;
        }
        let text = self.documents.read(path.to_owned()).await;
        let text = text.unwrap_or_default();
        let starts = positions::Lines::new(&text);
        let places = found.places.iter().enumerate();
        let places = places.filter(|(_, place)| place.location.path == path);
        let lines = places.map(|(number, place)| (number, place.line_in(&text, &starts)));
        let lines = Lines::new(lines.collect());
        if let Some(search) = self.searches().get_mut(tab)
            && Arc::ptr_eq(search.found(), found)
        {
            search.keep_lines(path, lines.clone());
        }
        lines
    }

    /// The place of a node, of a group its first one; of the summary none.
    pub fn place_of(&self, id: &str) -> Option<Location> {
        let (tab, row) = node_of(id)?;
        let searches = self.searches();
        let search = searches.get(tab)?;
        let number = *search.tree().places_of(row).first()?;
        Some(search.found().places.get(number)?.location.clone())
    }

    /// The place an Enter on a node opens. On a group it is its first one, which is selected: the group stays open in the
    /// tree, though the tree collapsed it.
    pub fn opened(&self, id: &str) -> Option<Location> {
        let (tab, row) = node_of(id)?;
        let searches = self.searches();
        let search = searches.get(tab)?;
        let number = *search.tree().places_of(row).first()?;
        let place = search.found().places.get(number)?.location.clone();
        let first = search.id_of(number);
        let is_group = search.tree().is_group(row);
        drop(searches);
        if is_group {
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
        let row = search.selected().and_then(node_of).map(|(_, row)| row);
        let number = search.tree().next(row, forward)?;
        let place = search.found().places.get(number)?.location.clone();
        let node = search.id_of(number);
        searches.keep_selected(Some(node.clone()));
        drop(searches);
        let _ = self.tool_windows.select(FIND_WINDOW.into(), node);
        Some(place)
    }

    /// Whether nothing is done with the places of a node (N33).
    pub fn is_excluded(&self, id: &str) -> bool {
        let Some((tab, row)) = node_of(id) else {
            return false;
        };
        let searches = self.searches();
        searches
            .get(tab)
            .is_some_and(|search| search.is_excluded(row))
    }

    /// Nothing is done with the places of a node any more, or something is again.
    pub fn exclude(&self, id: &str, excluded: bool) {
        let Some((tab, row)) = node_of(id) else {
            return;
        };
        if let Some(search) = self.searches().get_mut(tab) {
            search.exclude(row, excluded);
        }
        self.redraw();
    }

    /// The places of a node are not shown any more, and the next one is selected.
    pub fn remove(&self, id: &str) {
        let Some((tab, row)) = node_of(id) else {
            return;
        };
        let places = self
            .searches()
            .get(tab)
            .map(|it| it.places_of(row).to_vec());
        self.remove_places(tab, &places.unwrap_or_default());
    }

    /// The places of a tab are not shown any more, and the next one is selected. Whether there is one.
    pub fn remove_places(&self, tab: u64, places: &[usize]) -> bool {
        let mut searches = self.searches();
        let Some(search) = searches.get_mut(tab) else {
            return false;
        };
        let next = search.remove(places).map(|next| search.id_of(next));
        let is_front = searches.front().is_some_and(|search| search.id == tab);
        drop(searches);
        self.redraw();
        let is_left = next.is_some();
        if let Some(next) = next.filter(|_| is_front) {
            let _ = self.tool_windows.select(FIND_WINDOW.into(), next);
        }
        is_left
    }

    /// Files changed, in the editor or on the disk: a search that found something in them says that it is outdated and
    /// keeps the lines it showed (NAV-3; finding 7 of the review of stage 2). What was replaced from the window is no news.
    pub async fn changed(&self, paths: Vec<String>) {
        let own: Vec<&String> = {
            let searches = self.searches();
            let tabs = searches.tabs();
            let is_own = |path: &&String| tabs.iter().any(|search| search.has_rewritten(path));
            paths.iter().filter(is_own).collect()
        };
        let mut hashes = HashMap::with_capacity(own.len());
        for path in own {
            if let Ok(text) = self.documents.read(path.clone()).await {
                hashes.insert(path.as_str(), disk::hash(text.as_bytes()));
            }
        }
        let mut searches = self.searches();
        let mut is_seen = false;
        let front = searches.front().map(|search| search.id);
        for search in searches.all_mut() {
            for path in &paths {
                let is_news = search.changed(path, hashes.get(path.as_str()).copied());
                is_seen |= is_news && Some(search.id) == front;
            }
        }
        drop(searches);
        if is_seen {
            self.redraw();
        }
    }
}

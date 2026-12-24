//! The searches of the tool window Find, each in its own tab (N6): which there are, which one is shown, and what stays
//! when a tab closes or a search is made again. Without the window and without the threads: [`super::service`] keeps
//! them for the core.

use std::{collections::HashMap, sync::Arc};

use webcyclone_core::api::{languages::Location, tool_windows::TreeNode};

use super::found::{Found, What};

/// So many tabs that are not pinned stay: each keeps its places in memory.
pub const KEPT: usize = 20;

/// A search in its tab.
#[derive(Clone, Debug)]
pub struct Search {
    /// Of the tab, and the beginning of the ids of its nodes: two searches in one file have the same places.
    pub id: u64,
    pub found: Arc<Found>,
    pub is_pinned: bool,
    /// The node that was selected when another tab came to the front.
    selected: Option<String>,
    /// The lines of the usages of each file as the window showed them: once the usages are outdated, the texts of the
    /// files are not the ones the places are in.
    pub lines: HashMap<String, Vec<TreeNode>>,
}

/// The tabs in their order, and the one that is shown.
#[derive(Debug, Default)]
pub struct Searches {
    tabs: Vec<Search>,
    front: usize,
    last: u64,
    /// The names whose usages were looked for, the last one first, with where the caret was: they stay when the tabs
    /// close.
    recent: Vec<(String, Location)>,
}

impl Searches {
    pub fn tabs(&self) -> &[Search] {
        &self.tabs
    }

    pub fn front(&self) -> Option<&Search> {
        self.tabs.get(self.front)
    }

    pub fn get(&self, id: u64) -> Option<&Search> {
        self.tabs.iter().find(|search| search.id == id)
    }

    pub fn all_mut(&mut self) -> &mut [Search] {
        &mut self.tabs
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Search> {
        self.tabs.iter_mut().find(|search| search.id == id)
    }

    /// The names of Recent Find Usages.
    pub fn recent(&self) -> &[(String, Location)] {
        &self.recent
    }

    fn remember(&mut self, what: &What) {
        if let What::Usages { name, at: Some(at) } = what {
            let is_it = |(of, from): &(String, Location)| of == name && from.path == at.path;
            self.recent.retain(|recent| !is_it(recent));
            self.recent.insert(0, (name.clone(), at.clone()));
            self.recent.truncate(KEPT);
        }
    }

    /// Shows what a new search found, in front: in the tab of the same search, if there is one that is not pinned, else
    /// in a new one after the others. The number of its tab.
    pub fn add(&mut self, found: Found) -> u64 {
        self.remember(&found.what);
        let mut tabs = self.tabs.iter();
        let same =
            tabs.position(|search| !search.is_pinned && found.is_the_search_of(&search.found));
        if let Some(at) = same {
            self.front = at;
            let search = &mut self.tabs[at];
            search.found = Arc::new(found);
            search.selected = None;
            search.lines.clear();
            return search.id;
        }
        self.last += 1;
        self.tabs.push(Search {
            id: self.last,
            found: Arc::new(found),
            is_pinned: false,
            selected: None,
            lines: HashMap::new(),
        });
        self.front = self.tabs.len() - 1;
        let others = self.tabs.iter().filter(|search| !search.is_pinned).count();
        if others > KEPT
            && let Some(oldest) = self.tabs.iter().find(|search| !search.is_pinned)
        {
            self.close(oldest.id);
        }
        self.last
    }

    /// The same in the place of another search (N36): of the one in front, or of the last one, that is not pinned. The tab
    /// has another number: what still comes for the search of before is not for this one.
    pub fn replace(&mut self, found: Found) -> u64 {
        let is_free = |search: &Search| !search.is_pinned;
        let at = match self.front().is_some_and(is_free) {
            true => Some(self.front),
            false => self.tabs.iter().rposition(is_free),
        };
        let last = self.last;
        let tab = self.add(found);
        // The same search may have had a tab: then nothing makes room. The new one is after the others.
        if let Some(at) = at.filter(|at| tab > last && *at < self.front) {
            self.tabs.swap_remove(at);
            self.front = at;
        }
        tab
    }

    /// More of a search. Whether its tab is still there.
    pub fn update(&mut self, id: u64, mut found: Found) -> bool {
        let Some(search) = self.get_mut(id) else {
            return false;
        };
        found.is_outdated = search.found.is_outdated;
        search.found = Arc::new(found);
        true
    }

    /// The node that is selected in the tab in front: it is selected again when the tab comes back. The tool window may
    /// still have the one of another tab.
    pub fn keep_selected(&mut self, node: Option<String>) {
        if let Some(search) = self.tabs.get_mut(self.front)
            && let Some(node) = node
            && node_of(&node).is_some_and(|(of, _)| of == search.id)
        {
            search.selected = Some(node);
        }
    }

    /// Another tab comes to the front.
    pub fn show(&mut self, id: u64) {
        if let Some(at) = self.tabs.iter().position(|search| search.id == id) {
            self.front = at;
        }
    }

    /// The tab `by` tabs on comes to the front, around the ends.
    pub fn step(&mut self, by: isize) {
        if !self.tabs.is_empty() {
            let at = self.front as isize + by;
            self.front = at.rem_euclid(self.tabs.len() as isize) as usize;
        }
    }

    /// The node to select in the tab in front: the one of before, or the first place.
    pub fn to_select(&self) -> Option<String> {
        let search = self.front()?;
        let first = || Some(search.id_of(search.found.first(None)?));
        search.selected.clone().or_else(first)
    }

    /// Closes a tab; the one after it comes to the front if it was there, or the last one.
    pub fn close(&mut self, id: u64) {
        let Some(at) = self.tabs.iter().position(|search| search.id == id) else {
            return;
        };
        self.tabs.remove(at);
        if self.front > at || self.front == self.tabs.len() {
            self.front = self.front.saturating_sub(1);
        }
    }

    /// Closes the tabs beside this one; the pinned ones stay, as in the editors.
    pub fn close_others(&mut self, id: u64) {
        let front = self.front().map(|search| search.id);
        self.tabs
            .retain(|search| search.id == id || search.is_pinned);
        let is_front = |search: &Search| Some(search.id) == front;
        let at = self.tabs.iter().position(is_front);
        let at = at.or_else(|| self.tabs.iter().position(|search| search.id == id));
        self.front = at.unwrap_or(0);
    }

    pub fn close_all(&mut self) {
        self.tabs.retain(|search| search.is_pinned);
        self.front = self.front.min(self.tabs.len().saturating_sub(1));
    }
}

impl Search {
    /// The id of the node of a place of this search.
    pub fn id_of(&self, place: usize) -> String {
        format!("{}/{}", self.id, super::found::id_of(place))
    }

    /// The node that was selected last.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Whether it is a search in the files or of usages: they are made again in different ways.
    pub fn what(&self) -> &What {
        &self.found.what
    }
}

/// The number of the search of a node and the node in it.
pub fn node_of(id: &str) -> Option<(u64, &str)> {
    let (search, node) = id.split_once('/')?;
    Some((search.parse().ok()?, node))
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn found(name: &str) -> Found {
        let place = Location {
            path: "a.ts".into(),
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
        };
        Found::of_usages(name.into(), None, vec![place])
    }

    fn names(searches: &Searches) -> Vec<String> {
        let front = searches.front().map(|search| search.id);
        let tabs = searches.tabs().iter();
        tabs.map(|search| {
            let What::Usages { name, .. } = search.what() else {
                panic!("usages");
            };
            match Some(search.id) == front {
                true => format!("{name}*"),
                false => name.clone(),
            }
        })
        .collect()
    }

    /// N6: each search has a tab of its own, in front; the same search again stays in its tab, unless that is pinned.
    #[test]
    fn n6_each_search_has_its_own_tab() {
        let mut searches = Searches::default();
        let first = searches.add(found("a"));
        let second = searches.add(found("b"));
        assert_eq!(names(&searches), ["a", "b*"]);
        assert_eq!(searches.add(found("a")), first, "the same search");
        assert_eq!(names(&searches), ["a*", "b"]);
        searches.get_mut(first).unwrap().is_pinned = true;
        assert_ne!(searches.add(found("a")), first, "the pinned one stays");
        assert_eq!(names(&searches), ["a", "b", "a*"]);
        searches.show(second);
        assert_eq!(names(&searches), ["a", "b*", "a"]);
        assert_eq!(searches.to_select(), Some(format!("{second}/usage:0")));
    }

    /// N36: a search takes the place of the one in front, or of the last one when that is pinned; pinned ones stay, and the
    /// same search stays in its tab.
    #[test]
    fn n36_a_search_takes_the_place_of_another_one() {
        let mut searches = Searches::default();
        let first = searches.replace(found("a"));
        assert_eq!(names(&searches), ["a*"]);
        searches.add(found("b"));
        searches.show(first);
        let new = searches.replace(found("c"));
        assert_eq!(names(&searches), ["c*", "b"]);
        assert!(searches.get(first).is_none());
        assert_eq!(searches.replace(found("c")), new);
        assert_eq!(names(&searches), ["c*", "b"]);
        searches.add(found("b"));
        assert_eq!(searches.replace(found("c")), new, "the other one stays");
        assert_eq!(names(&searches), ["c*", "b"]);
        searches.get_mut(new).unwrap().is_pinned = true;
        searches.replace(found("d"));
        assert_eq!(names(&searches), ["c", "d*"]);
        searches
            .tabs
            .iter_mut()
            .for_each(|tab| tab.is_pinned = true);
        searches.replace(found("e"));
        assert_eq!(names(&searches), ["c", "d", "e*"]);
        searches.replace(found("c"));
        assert_eq!(names(&searches), ["c", "d", "c*"]);
    }

    /// N6: another tab gives back the node that was selected in it.
    #[test]
    fn n6_a_tab_keeps_its_selected_node() {
        let mut searches = Searches::default();
        let first = searches.add(found("a"));
        let second = searches.add(found("b"));
        let node = format!("{second}/file:a.ts");
        searches.keep_selected(Some(node.clone()));
        searches.show(first);
        // The tool window did not select anything in the new tab yet.
        searches.keep_selected(Some(node.clone()));
        assert_eq!(searches.to_select(), Some(format!("{first}/usage:0")));
        searches.show(second);
        assert_eq!(searches.to_select(), Some(node));
    }

    /// N6: the next tab after the last one is the first one, and back.
    #[test]
    fn n6_the_tabs_go_around() {
        let mut searches = Searches::default();
        searches.step(1);
        assert!(searches.front().is_none());
        for name in ["a", "b", "c"] {
            searches.add(found(name));
        }
        searches.step(1);
        assert_eq!(names(&searches), ["a*", "b", "c"]);
        searches.step(-1);
        assert_eq!(names(&searches), ["a", "b", "c*"]);
    }

    /// N6: Recent Find Usages has the names once, the last one first, also when their tabs are closed.
    #[test]
    fn n6_the_names_of_before_stay() {
        let at = |path: &str| Location {
            path: path.into(),
            range: Range::new(Position::new(3, 0), Position::new(3, 0)),
        };
        let mut searches = Searches::default();
        for (name, path) in [("a", "1.ts"), ("b", "1.ts"), ("a", "2.ts"), ("a", "1.ts")] {
            searches.add(Found::of_usages(name.into(), Some(at(path)), Vec::new()));
        }
        searches.close_all();
        let recent = searches.recent().iter();
        let recent: Vec<_> = recent
            .map(|(name, at)| (name.as_str(), &*at.path))
            .collect();
        assert_eq!(recent, [("a", "1.ts"), ("a", "2.ts"), ("b", "1.ts")]);
    }

    /// N6: a tab that closes gives its place to the next one, or to the last one; the pinned ones stay when the others
    /// or all close.
    #[test]
    fn n6_what_is_in_front_after_a_tab_closed() {
        let mut searches = Searches::default();
        let ids = ["a", "b", "c", "d"].map(|name| searches.add(found(name)));
        searches.close(ids[3]);
        assert_eq!(names(&searches), ["a", "b", "c*"]);
        searches.show(ids[1]);
        searches.close(ids[1]);
        assert_eq!(names(&searches), ["a", "c*"]);
        searches.close(ids[0]);
        assert_eq!(names(&searches), ["c*"], "one before the front");

        let mut searches = Searches::default();
        let ids = ["a", "b", "c", "d"].map(|name| searches.add(found(name)));
        searches.get_mut(ids[0]).unwrap().is_pinned = true;
        searches.close_others(ids[1]);
        assert_eq!(names(&searches), ["a", "b*"], "the pinned one stays");
        searches.close_all();
        assert_eq!(names(&searches), ["a*"]);
        searches.close(ids[0]);
        assert!(searches.front().is_none());
    }

    /// N6: the tabs do not grow without an end: the oldest one that is not pinned goes.
    #[test]
    fn n6_the_oldest_tab_goes() {
        let mut searches = Searches::default();
        let first = searches.add(found("pinned"));
        searches.get_mut(first).unwrap().is_pinned = true;
        for number in 0..=KEPT {
            searches.add(found(&number.to_string()));
        }
        let names = names(&searches);
        assert_eq!(names.len(), KEPT + 1);
        assert_eq!(names[..2], ["pinned", "1"]);
        assert_eq!(names.last().unwrap(), &format!("{KEPT}*"));
    }
}

//! The searches of the tool window Find, each in its own tab (N6): which there are, which one is shown, and what stays
//! when a tab closes or a search is made again. Without the window and without the threads: [`super::service`] keeps
//! them for the core.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
};

use webcyclone_core::api::{languages::Location, tool_windows::TreeNode};

use super::{
    facts::{OfFile, Use},
    found::{Counts, Found, Line, Place, SUMMARY, What},
    groups::{self, Modules},
    shows::{Shows, Switch},
    tree::{self, Tree},
};
use crate::find_in_files::within::Tests;

/// So many tabs that are not pinned stay: each keeps its places in memory.
pub const KEPT: usize = 20;

/// What takes the place of the matches of a search of Replace in Files (N33).
#[derive(Clone, Debug, PartialEq)]
pub struct Replacement {
    pub new: String,
    pub keeps_case: bool,
}

/// A search in its tab.
#[derive(Clone, Debug)]
pub struct Search {
    /// Of the tab, and the beginning of the ids of its nodes: two searches in one file have the same places.
    pub id: u64,
    found: Arc<Found>,
    pub is_pinned: bool,
    pub replacement: Option<Replacement>,
    /// The node that was selected when another tab came to the front.
    selected: Option<String>,
    /// What the search found, as the person changed it. The numbers of the places stay while more of them come.
    left: Left,
    /// How the places are shown, and what had to be learned for that (N32).
    shows: Shows,
    /// Which of the files are tests.
    tests: Arc<Tests>,
    known: Known,
    /// How often the search was made again: what is learned about the places of before is not for these ones.
    pub round: u64,
    /// The rows, until something changes them.
    rows: OnceLock<Arc<Rows>>,
}

/// The rows of a search.
#[derive(Debug)]
pub struct Rows {
    pub tree: Tree,
    /// The places in the row of another one, which is on the same line.
    pub merged: HashMap<usize, Vec<usize>>,
    /// How many places the switches leave out.
    hidden: usize,
}

impl Rows {
    /// The places of rows with the ones that are in the same rows.
    fn with_the_merged(&self, places: &[usize]) -> Vec<usize> {
        let all = places.iter().flat_map(|place| {
            let others = self.merged.get(place).into_iter().flatten();
            std::iter::once(place).chain(others)
        });
        all.copied().collect()
    }
}

/// What is known of the files with places: read once for a search.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// What the texts say, by the paths.
    pub files: HashMap<String, Arc<OfFile>>,
    /// The packages around the directories.
    pub modules: HashMap<String, Modules>,
}

/// What has to be learned before the rows are right.
#[derive(Debug, Default, PartialEq)]
pub struct Unknown {
    pub files: Vec<String>,
    pub directories: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct Left {
    /// The places that nothing is done with (N33).
    excluded: HashSet<usize>,
    /// The places that are not shown any more.
    removed: HashSet<usize>,
    /// The files with places that changed since the search.
    changed: HashSet<String>,
    /// The hashes of the texts that a replacement from the window left in the files: such a change is no news.
    own: HashMap<String, u64>,
    /// The lines of the usages of each file as the window showed them: once the file changed, its text is not the one the
    /// places are in.
    lines: HashMap<String, Lines>,
}

/// The lines of places, by the numbers of the places.
pub type Lines = Arc<HashMap<usize, Line>>;

/// The tabs in their order, and the one that is shown.
#[derive(Debug, Default)]
pub struct Searches {
    tabs: Vec<Search>,
    front: usize,
    last: u64,
    /// The names whose usages were looked for, the last one first, with where the caret was: they stay when the tabs
    /// close.
    recent: Vec<(String, Location)>,
    shows: Shows,
    tests: Arc<Tests>,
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

    pub fn shows(&self) -> Shows {
        self.shows
    }

    /// All the tabs show their places so from now on. Whether that is another way.
    pub fn show_so(&mut self, shows: Shows) -> bool {
        if self.shows == shows {
            return false;
        }
        self.shows = shows;
        for search in &mut self.tabs {
            search.shows = shows;
            search.rows.take();
        }
        true
    }

    /// Which files are tests, once the person marked other directories so (U36). Whether what is shown changes.
    pub fn tests_are(&mut self, tests: &Arc<Tests>) -> bool {
        if Arc::ptr_eq(&self.tests, tests) {
            return false;
        }
        self.tests = tests.clone();
        for search in &mut self.tabs {
            search.tests = tests.clone();
            search.rows.take();
        }
        !self.tabs.is_empty()
    }

    fn remember(&mut self, what: &What) {
        if let What::Usages {
            name, at: Some(at), ..
        } = what
        {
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
            search.begins_again(found);
            search.selected = None;
            return search.id;
        }
        self.last += 1;
        self.tabs.push(Search {
            id: self.last,
            found: Arc::new(found),
            is_pinned: false,
            replacement: None,
            selected: None,
            left: Left::default(),
            shows: self.shows,
            tests: self.tests.clone(),
            known: Known::default(),
            round: 0,
            rows: OnceLock::new(),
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
    pub fn update(&mut self, id: u64, found: Found) -> bool {
        let Some(search) = self.get_mut(id) else {
            return false;
        };
        search.found = Arc::new(found);
        search.rows.take();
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
        let first = || Some(search.id_of(*search.tree().places().first()?));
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
    pub fn found(&self) -> &Arc<Found> {
        &self.found
    }

    /// What was found now: nothing of what the person did with the places of before is left.
    pub fn begins_again(&mut self, found: Found) {
        self.found = Arc::new(found);
        self.left = Left::default();
        self.known = Known::default();
        self.round += 1;
        self.rows.take();
    }

    /// The rows of the places that are shown.
    pub fn rows(&self) -> &Arc<Rows> {
        self.rows.get_or_init(|| Arc::new(self.made_rows()))
    }

    pub fn tree(&self) -> &Tree {
        &self.rows().tree
    }

    fn made_rows(&self) -> Rows {
        let mut merged: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut firsts = HashMap::new();
        let mut hidden = 0;
        let mut keys = Vec::with_capacity(self.found.places.len());
        for (number, place) in self.found.places.iter().enumerate() {
            if self.left.removed.contains(&number) {
                continue;
            }
            if self.is_left_out(number, place) {
                hidden += 1;
                continue;
            }
            let path = place.location.path.as_str();
            let file = self.known.files.get(path);
            let fact = file.and_then(|file| file.places.get(&number));
            if self.shows.has(Switch::MergeLines) {
                let by_type = self.shows.has(Switch::UsageType);
                let used = fact.filter(|_| by_type).map(|fact| fact.used);
                let line = (path, place.location.range.start.line, used);
                let first = *firsts.entry(line).or_insert(number);
                if first != number {
                    merged.entry(first).or_default().push(number);
                    continue;
                }
            }
            let modules = self.known.modules.get(groups::directory_of(path));
            let groups = groups::keys(self.shows, &self.tests, path, modules, fact);
            keys.push((number, groups));
        }
        Rows {
            tree: Tree::new(keys.into_iter()),
            merged,
            hidden,
        }
    }

    /// Whether the switches leave a place out. One of which nothing is known yet is there.
    fn is_left_out(&self, number: usize, place: &Place) -> bool {
        if !self.shows.leaves_some_out() {
            return false;
        }
        let Some(file) = self.known.files.get(&place.location.path) else {
            return false;
        };
        let is_off = |switch| !self.shows.has(switch);
        if file.is_generated && is_off(Switch::Generated) {
            return true;
        }
        let switch = match file.places.get(&number).map(|fact| fact.used) {
            Some(Use::Import) => Switch::Imports,
            Some(Use::Write) => Switch::Writes,
            Some(Use::New | Use::Call | Use::Element | Use::Read) => Switch::Reads,
            Some(Use::String | Use::Comment) => Switch::Texts,
            // A text that was looked for is there, unless it is in one of the others.
            Some(Use::Code | Use::Text) | None => return false,
        };
        is_off(switch)
    }

    /// The files and the directories that the rows need and that nobody has read for them.
    pub fn unknown(&self) -> Unknown {
        let mut unknown = Unknown::default();
        let mut seen = HashSet::new();
        let (code, modules) = (self.shows.needs_the_code(), self.shows.has(Switch::Module));
        if !code && !modules {
            return unknown;
        }
        for (number, place) in self.found.places.iter().enumerate() {
            let path = place.location.path.as_str();
            let directory = groups::directory_of(path);
            if modules && !self.known.modules.contains_key(directory) && seen.insert((1, directory))
            {
                unknown.directories.push(directory.to_owned());
            }
            let file = self.known.files.get(path);
            // More places of a file may have come since it was read.
            let is_known = file.is_some_and(|file| file.places.contains_key(&number));
            if code && !is_known && seen.insert((0, path)) {
                unknown.files.push(path.to_owned());
            }
        }
        unknown
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    pub fn learn(&mut self, known: Known) {
        self.known.files.extend(known.files);
        self.known.modules.extend(known.modules);
        self.rows.take();
    }

    /// The row with the summary.
    pub fn summary(&self) -> TreeNode {
        let rows = self.rows();
        let shown = rows.with_the_merged(rows.tree.places());
        let excluded = shown.iter().filter(|it| self.left.excluded.contains(it));
        let counts = Counts {
            excluded: excluded.count(),
            hidden: rows.hidden,
        };
        self.found.summary(&shown, counts, self.is_outdated())
    }

    /// The places that a row stands for; the one of the summary stands for all of them.
    pub fn places_of(&self, row: &str) -> &[usize] {
        match row {
            SUMMARY => self.tree().places(),
            row => self.tree().places_of(row),
        }
    }

    /// Whether nothing is done with the places of the row.
    pub fn is_excluded(&self, row: &str) -> bool {
        let excluded = &self.left.excluded;
        if excluded.is_empty() || row == SUMMARY {
            return false;
        }
        let places = self.places_of(row);
        !places.is_empty() && places.iter().all(|place| excluded.contains(place))
    }

    /// Nothing is done with the places of a row any more, or something is again.
    pub fn exclude(&mut self, row: &str, excluded: bool) {
        let places = self.rows().with_the_merged(self.places_of(row));
        match excluded {
            true => self.left.excluded.extend(places),
            false => places.iter().for_each(|place| {
                self.left.excluded.remove(place);
            }),
        }
    }

    /// The places are not shown any more. The place to select instead: the one after them, or the one before.
    pub fn remove(&mut self, places: &[usize]) -> Option<usize> {
        let gone = self.rows().with_the_merged(places);
        let gone: HashSet<usize> = gone.into_iter().collect();
        let order = self.tree().places();
        let last = order.iter().rposition(|place| gone.contains(place))?;
        let next = order[last..].iter().find(|place| !gone.contains(place));
        let before = order[..last].iter().rev();
        let next = next.or_else(|| before.clone().find(|place| !gone.contains(place)));
        let next = next.copied();
        self.left.removed.extend(gone);
        self.rows.take();
        next
    }

    /// The places of a row that something is done with, or all such ones, in the order of the rows.
    pub fn included(&self, row: Option<&str>) -> Vec<usize> {
        let places = match row {
            Some(row) => self.places_of(row),
            None => self.tree().places(),
        };
        let excluded = &self.left.excluded;
        let places = places.iter().filter(|place| !excluded.contains(place));
        places.copied().collect()
    }

    /// The files with places that are not as the search saw them.
    pub fn changed_files(&self) -> &HashSet<String> {
        &self.left.changed
    }

    /// A replacement from the window left a text in a file; the hash is the one of the text. The places of the file are
    /// where `moved` says. The file is as the search saw it but for that, unless it `was_outdated` before.
    pub fn rewritten(
        &mut self,
        path: &str,
        hash: u64,
        was_outdated: bool,
        moved: impl Fn(&Location) -> Location,
    ) {
        let found = Arc::make_mut(&mut self.found);
        for place in &mut found.places {
            if place.location.path == path {
                place.location = moved(&place.location);
            }
        }
        self.left.own.insert(path.to_owned(), hash);
        if !was_outdated {
            self.left.changed.remove(path);
        }
    }

    /// Whether files with places are not as the search saw them.
    pub fn is_outdated(&self) -> bool {
        !self.left.changed.is_empty()
    }

    /// The text of a file is another one now; `hash` is the one of the text, when somebody read it. Whether that is news.
    pub fn changed(&mut self, path: &str, hash: Option<u64>) -> bool {
        let own = self.left.own.get(path);
        let is_own = own.is_some_and(|own| Some(*own) == hash);
        let is_news = !is_own && !self.left.changed.contains(path) && self.found.is_in(path);
        if is_news {
            self.left.changed.insert(path.to_owned());
        }
        is_news
    }

    /// Whether a replacement from the window changed the file.
    pub fn has_rewritten(&self, path: &str) -> bool {
        self.left.own.contains_key(path)
    }

    /// The lines of the places of a file as the window showed them.
    pub fn lines(&self, path: &str) -> Option<&Lines> {
        self.left.lines.get(path)
    }

    /// The window shows these lines, out of the text of the file; not when that is not the one that was searched.
    pub fn keep_lines(&mut self, path: &str, lines: Lines) {
        if !self.left.changed.contains(path) {
            self.left.lines.insert(path.to_owned(), lines);
        }
    }

    /// The id of the node of a place of this search.
    pub fn id_of(&self, place: usize) -> String {
        format!("{}/{}", self.id, tree::id_of(place))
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

    fn says(search: &Search) -> String {
        format!("{:?}", search.summary().label)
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

    /// N33: a text that the window wrote itself does not make the search outdated, the one of somebody else does.
    #[test]
    fn n33_what_the_window_wrote_is_no_news() {
        let mut searches = Searches::default();
        let id = searches.add(found("a"));
        let search = searches.get_mut(id).unwrap();
        search.rewritten("a.ts", 7, false, Clone::clone);
        assert!(!search.changed("a.ts", Some(7)) && !search.is_outdated());
        assert!(search.changed("a.ts", Some(8)) && search.is_outdated());
    }

    /// N32: more places of a file may come after it was read: it is read again for them.
    #[test]
    fn n32_a_file_with_new_places_is_read_again() {
        let mut searches = Searches::default();
        searches.show_so(Shows::default().with(Switch::UsageType, true));
        let id = searches.add(found("a"));
        let search = searches.get_mut(id).unwrap();
        assert_eq!(search.unknown().files, ["a.ts"]);
        let before = search.found().clone();
        let facts = crate::find_window::facts::of_file(
            "a.ts",
            "a; a;",
            before.places.iter().enumerate(),
            true,
        );
        search.learn(Known {
            files: HashMap::from([("a.ts".to_owned(), Arc::new(facts))]),
            ..Known::default()
        });
        assert!(search.unknown().files.is_empty());
        let mut more = found("a");
        more.places.push(more.places[0].clone());
        searches.update(id, more);
        assert_eq!(searches.get(id).unwrap().unknown().files, ["a.ts"]);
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

    fn of_lines(places: &[(&str, u32)]) -> Search {
        let place = |(path, line): &(&str, u32)| Location {
            path: (*path).into(),
            range: Range::new(Position::new(*line, 0), Position::new(*line, 1)),
        };
        let found = Found::of_usages("a".into(), None, places.iter().map(place).collect());
        let mut searches = Searches::default();
        searches.add(found);
        searches.tabs.remove(0)
    }

    /// N33: an excluded place is there and nothing is done with it; a file is excluded with its last place, and comes back
    /// as a whole.
    #[test]
    fn n33_places_are_excluded_and_come_back() {
        let mut search = of_lines(&[("a.ts", 1), ("a.ts", 2), ("b.ts", 1)]);
        search.exclude("usage:0", true);
        assert!(search.is_excluded("usage:0") && !search.is_excluded("file:a.ts"));
        assert_eq!(search.included(None), [1, 2]);
        search.exclude("usage:1", true);
        assert!(search.is_excluded("file:a.ts"));
        assert!(search.included(Some("file:a.ts")).is_empty());
        search.exclude(SUMMARY, true);
        assert!(!search.is_excluded(SUMMARY) && search.included(None).is_empty());
        search.exclude("file:a.ts", false);
        assert_eq!(search.included(None), [0, 1]);
        assert_eq!(search.tree().places().len(), 3);
        let found = Found::clone(&search.found);
        search.begins_again(found);
        assert_eq!(search.included(None).len(), 3, "the search was made again");
    }

    /// N33: removed places are gone, with the row of their file; the row after them is the next one, at the end the one
    /// before. What still comes keeps them away.
    #[test]
    fn n33_places_are_removed() {
        let mut searches = Searches::default();
        let search = of_lines(&[("a.ts", 1), ("a.ts", 2), ("b.ts", 1), ("c.ts", 1)]);
        let found = Found::clone(&search.found);
        let tab = searches.add(found.clone());
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.remove(&[2]), Some(3));
        assert_eq!(search.tree().groups_in(None).len(), 2);
        assert!(searches.update(tab, found));
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.tree().places(), [0, 1, 3]);
        assert_eq!(search.remove(&[3]), Some(1));
        assert_eq!(search.remove(&[0, 1]), None);
        assert_eq!(search.remove(&[7]), None);
        assert!(search.tree().places().is_empty());
    }

    /// N33: the text that a replacement of the window left is no news, another one is; the places that are left moved with
    /// their lines.
    #[test]
    fn n33_the_own_change_does_not_make_the_places_outdated() {
        let mut search = of_lines(&[("a.ts", 1), ("b.ts", 1)]);
        // The files say that they changed before the answer of the replacement comes.
        assert!(search.changed("a.ts", None));
        search.rewritten("a.ts", 7, false, |place| Location {
            range: Range::new(Position::new(5, 0), place.range.end),
            ..place.clone()
        });
        assert!(!search.is_outdated());
        assert_eq!(search.found.places[0].location.range.start.line, 5);
        assert_eq!(search.found.places[1].location.range.start.line, 1);
        assert!(!search.changed("a.ts", Some(7)) && !search.is_outdated());
        assert!(!search.changed("c.ts", Some(7)), "nothing was found there");
        assert!(search.changed("a.ts", Some(8)) && search.is_outdated());
        assert!(!search.changed("a.ts", Some(8)), "it is known");
        search.rewritten("a.ts", 9, true, Location::clone);
        assert!(search.is_outdated(), "it changed before the replacement");
    }

    fn fact(used: Use) -> super::super::facts::Fact {
        super::super::facts::Fact {
            used,
            scopes: Vec::new(),
        }
    }

    /// N32: the usages of a line share a row, which stands for all of them; what the switches leave out is counted and
    /// comes back.
    #[test]
    fn n32_lines_are_merged_and_usages_left_out() {
        let at = |line, start| Location {
            path: "a.ts".into(),
            range: Range::new(Position::new(line, start), Position::new(line, start + 4)),
        };
        let places = vec![at(0, 0), at(0, 9), at(3, 0), at(5, 0)];
        let mut searches = Searches::default();
        let tab = searches.add(Found::of_usages("user".into(), None, places));
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.tree().places(), [0, 2, 3]);
        assert_eq!(search.unknown(), Unknown::default());
        search.exclude("usage:0", true);
        assert!(search.is_excluded("usage:0"));
        assert!(says(search).contains("4 usages"));
        assert!(says(search).contains("2 excluded"));

        let shows = Shows::default().with(Switch::Writes, false);
        assert!(searches.show_so(shows) && !searches.show_so(shows));
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.unknown().files, ["a.ts"]);
        assert_eq!(search.tree().places(), [0, 2, 3], "nothing is known yet");
        let used = [Use::Write, Use::Read, Use::Read, Use::Write];
        let facts = used.into_iter().enumerate();
        let file = OfFile {
            is_generated: false,
            places: facts.map(|(number, used)| (number, fact(used))).collect(),
        };
        search.learn(Known {
            files: HashMap::from([("a.ts".to_owned(), Arc::new(file))]),
            modules: HashMap::new(),
        });
        assert_eq!(search.unknown(), Unknown::default());
        assert_eq!(search.tree().places(), [1, 2]);
        assert!(says(search).contains("2 hidden"));

        // By their kinds the read and the write of a line are two rows.
        searches.show_so(Shows::default().with(Switch::UsageType, true));
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.tree().places(), [0, 3, 1, 2]);
        assert_eq!(search.remove(&[3, 1]), Some(2));
        assert_eq!(search.tree().places(), [0, 2]);
    }

    /// N32: a file that a tool made is left out whole, with the usages of which nothing is known.
    #[test]
    fn n32_generated_files_are_left_out() {
        let mut searches = Searches::default();
        let tab = searches.add(found("user"));
        assert!(searches.show_so(Shows::default().with(Switch::Generated, false)));
        let search = searches.get_mut(tab).unwrap();
        let learn = |search: &mut Search, is_generated| {
            let file = OfFile {
                is_generated,
                places: HashMap::new(),
            };
            search.learn(Known {
                files: HashMap::from([("a.ts".to_owned(), Arc::new(file))]),
                modules: HashMap::new(),
            });
        };
        learn(search, false);
        assert_eq!(search.tree().places(), [0]);
        learn(search, true);
        assert_eq!(search.tree().places(), [0; 0]);
        assert!(says(search).contains("1 hidden"));
    }

    /// N32: a row that is removed takes the other usages of its line with it.
    #[test]
    fn n32_a_merged_row_goes_whole() {
        let at = |line, start| Location {
            path: "a.ts".into(),
            range: Range::new(Position::new(line, start), Position::new(line, start + 1)),
        };
        let mut searches = Searches::default();
        let places = vec![at(0, 0), at(0, 5), at(1, 0)];
        let tab = searches.add(Found::of_usages("a".into(), None, places));
        let search = searches.get_mut(tab).unwrap();
        assert_eq!(search.remove(&[0]), Some(2));
        assert_eq!(search.tree().places(), [2]);
        searches.show_so(Shows::default().with(Switch::MergeLines, false));
        assert_eq!(searches.get(tab).unwrap().tree().places(), [2]);
    }
}

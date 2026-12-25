//! The bookmarks of a project (N39, NV-92, NV-93, NV-94, docs/decisions/0185): lines of files, whole files and folders
//! (N54, NV-95) in lists, each with a description and a sign if the person gave them. Nothing here draws or asks anybody.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use webcyclone_core::api::{positions, text::TextEdit};

/// How many bookmarks a project has at most.
pub const LIMIT: usize = 2000;
/// How many lists, and how many characters a description, the name of a list and the text of a line have at most.
pub const LISTS_LIMIT: usize = 100;
const LENGTH: usize = 200;
/// How many of the lines that an edit replaced at once are looked through for the one of a bookmark.
const MOST_LINES: u32 = 10_000;

/// The beginning of a text without the spaces around it.
fn short(text: &str) -> String {
    text.trim().chars().take(LENGTH).collect()
}

/// The signs a bookmark can have.
pub fn is_a_sign(sign: char) -> bool {
    sign.is_ascii_digit() || sign.is_ascii_uppercase()
}

/// What a bookmark is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Of {
    #[default]
    Line,
    /// A file as a whole (NV-95): it has no line, and nothing in the editors shows it.
    File,
    Directory,
}

/// A line of a file, a file or a folder the person marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: u64,
    pub of: Of,
    /// As the documents name it.
    pub path: String,
    /// From zero; zero without a line.
    pub line: u32,
    /// Empty: the person wrote none.
    pub description: String,
    /// A digit or a letter that goes to it; no other bookmark has it.
    pub sign: Option<char>,
    /// The beginning of the line without the spaces around it, once it was read: it finds the line among several ones that
    /// an edit replaced at once. It is never kept.
    pub text: Option<String>,
    /// The first and the last line of what an edit put around it, until the text is learnt again.
    pub(super) touched: Option<(u32, u32)>,
}

impl Bookmark {
    pub fn new(path: &str, line: u32) -> Self {
        Self {
            id: 0,
            of: Of::Line,
            path: path.to_owned(),
            line,
            description: String::new(),
            sign: None,
            text: None,
            touched: None,
        }
    }

    /// The one of a file or of a folder.
    pub fn whole(path: &str, of: Of) -> Self {
        Self {
            of,
            ..Self::new(path, 0)
        }
    }

    pub fn is_of_a_line(&self) -> bool {
        self.of == Of::Line
    }

    fn is_at(&self, path: &str, line: u32) -> bool {
        self.is_of_a_line() && self.line == line && self.path == path
    }

    fn is_the_whole(&self, path: &str) -> bool {
        !self.is_of_a_line() && self.path == path
    }

    /// Whether both mark the same.
    fn is_like(&self, other: &Self) -> bool {
        match other.of {
            Of::Line => self.is_at(&other.path, other.line),
            Of::File | Of::Directory => self.is_the_whole(&other.path),
        }
    }
}

/// A list of bookmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub id: u64,
    /// Empty: the first list, which has the name of the project.
    pub name: String,
    pub bookmarks: Vec<Bookmark>,
}

/// The lists of a project. There is always one: new bookmarks go to the default one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmarks {
    lists: Vec<List>,
    default: u64,
    next_id: u64,
    /// The window has the files of a list as nodes of their own.
    pub(super) by_file: bool,
    /// Grows with each change of what is kept.
    version: u64,
    /// Grows with each text of a line that is learnt.
    learnt: u64,
    /// The bookmarks before a file came anew from the disk, while that may be a part of a switch of the branch
    /// ([`Self::from_the_disk`]).
    before: Option<Before>,
}

/// How long the files of another branch may take to come before the branch has its new name.
const SWITCHING: Duration = Duration::from_secs(60);

/// The bookmarks of the files that came anew from the disk, as they were before, with their lists.
#[derive(Clone, Debug)]
struct Before {
    since: Instant,
    bookmarks: Vec<(u64, Bookmark)>,
}

impl PartialEq for Before {
    /// What was before says nothing of what is there now.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Before {}

impl Default for Bookmarks {
    fn default() -> Self {
        Self {
            lists: vec![List {
                id: 1,
                name: String::new(),
                bookmarks: Vec::new(),
            }],
            default: 1,
            next_id: 2,
            by_file: false,
            version: 0,
            learnt: 0,
            before: None,
        }
    }
}

impl Bookmarks {
    /// The lists of the last run; nothing without a list. Ids are given anew.
    pub(super) fn of(lists: Vec<List>, default: usize, by_file: bool) -> Option<Self> {
        let default = default.min(lists.len().checked_sub(1)?);
        let mut bookmarks = Self {
            lists,
            by_file,
            ..Self::default()
        };
        let mut next = 1..;
        let mut signs = Vec::new();
        // The lists first: the tree of the window finds the ones it had folded.
        for list in &mut bookmarks.lists {
            list.id = next.next().unwrap_or_default();
        }
        for list in &mut bookmarks.lists {
            for bookmark in &mut list.bookmarks {
                bookmark.id = next.next().unwrap_or_default();
                // A sign is the one of the first that has it.
                bookmark.sign = bookmark.sign.filter(|sign| {
                    let is_new = is_a_sign(*sign) && !signs.contains(sign);
                    signs.push(*sign);
                    is_new
                });
            }
        }
        bookmarks.default = bookmarks.lists[default].id;
        bookmarks.next_id = next.next().unwrap_or_default();
        Some(bookmarks)
    }

    /// The bookmarks of the last run come; what the person marked in this one before that stays in the default list.
    /// Whether there was any.
    pub(super) fn put_back(&mut self, kept: Self) -> bool {
        let own = std::mem::replace(self, kept);
        self.version = own.version + 1;
        self.learnt = own.learnt + 1;
        let mut has_any = false;
        for bookmark in own.lists.into_iter().flat_map(|list| list.bookmarks) {
            if !self.all().any(|there| there.is_like(&bookmark))
                && let Some(id) = self.add(bookmark.clone())
            {
                has_any = true;
                let sign = bookmark.sign.filter(|sign| self.signed(*sign).is_none());
                let new = self.all_mut().find(|bookmark| bookmark.id == id);
                *new.expect("the new one") = Bookmark {
                    id,
                    sign,
                    ..bookmark
                };
            }
        }
        has_any
    }

    pub fn lists(&self) -> &[List] {
        &self.lists
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Another number when a window that shows the bookmarks has to show them anew.
    pub fn shown(&self) -> (u64, u64) {
        (self.version, self.learnt)
    }

    pub fn list(&self, id: u64) -> Option<&List> {
        self.lists.iter().find(|list| list.id == id)
    }

    /// The list a bookmark is in.
    pub fn list_of(&self, bookmark: u64) -> Option<&List> {
        let has_it = |list: &&List| list.bookmarks.iter().any(|it| it.id == bookmark);
        self.lists.iter().find(has_it)
    }

    pub fn is_default(&self, list: u64) -> bool {
        self.default == list
    }

    pub fn is_by_file(&self) -> bool {
        self.by_file
    }

    /// Every bookmark, in the order of the lists.
    pub fn all(&self) -> impl Iterator<Item = &Bookmark> {
        self.lists.iter().flat_map(|list| &list.bookmarks)
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Bookmark> {
        self.lists.iter_mut().flat_map(|list| &mut list.bookmarks)
    }

    pub fn get(&self, id: u64) -> Option<&Bookmark> {
        self.all().find(|bookmark| bookmark.id == id)
    }

    /// The bookmarks of the lines of a file, in their order.
    pub fn in_file(&self, path: &str) -> Vec<&Bookmark> {
        let there = self.all();
        let there = there.filter(|bookmark| bookmark.is_of_a_line() && bookmark.path == path);
        let mut there: Vec<&Bookmark> = there.collect();
        there.sort_by_key(|bookmark| bookmark.line);
        there
    }

    pub fn at(&self, path: &str, line: u32) -> Option<&Bookmark> {
        self.all().find(|bookmark| bookmark.is_at(path, line))
    }

    /// The bookmark of a file or of a folder.
    pub fn whole(&self, path: &str) -> Option<&Bookmark> {
        self.all().find(|bookmark| bookmark.is_the_whole(path))
    }

    pub fn signed(&self, sign: char) -> Option<&Bookmark> {
        self.all().find(|bookmark| bookmark.sign == Some(sign))
    }

    /// F3: a line gets a bookmark, or loses the one it has.
    pub fn toggle(&mut self, path: &str, line: u32) {
        match self.at(path, line).map(|bookmark| bookmark.id) {
            Some(id) => self.remove(id),
            None => {
                self.add(Bookmark::new(path, line));
            }
        }
    }

    /// NV-95: a file or a folder gets a bookmark, or loses the one it has. The ones of the lines stay.
    pub fn toggle_whole(&mut self, path: &str, of: Of) {
        match self.whole(path).map(|bookmark| bookmark.id) {
            Some(id) => self.remove(id),
            None => {
                self.add(Bookmark::whole(path, of));
            }
        }
    }

    /// NV-95: a new list with these files, as many of them as there is room for.
    pub fn add_files(&mut self, name: &str, paths: &[String]) {
        let Some(id) = self.add_list(name) else {
            return;
        };
        let room = LIMIT.saturating_sub(self.all().count());
        let marked = paths.iter().take(room).map(|path| Bookmark {
            id: self.new_id(),
            ..Bookmark::whole(path, Of::File)
        });
        let marked = marked.collect();
        if let Some(list) = self.lists.iter_mut().find(|list| list.id == id) {
            list.bookmarks = marked;
        }
    }

    /// A line gets the sign, with a bookmark if it has none; the bookmark that had the sign stays without it. A line that
    /// has this sign already loses its bookmark.
    pub fn sign(&mut self, path: &str, line: u32, sign: char) {
        if !is_a_sign(sign) {
            return;
        }
        let there = self
            .at(path, line)
            .map(|bookmark| (bookmark.id, bookmark.sign));
        if let Some((id, Some(own))) = there
            && own == sign
        {
            return self.remove(id);
        }
        let id = there.map(|(id, _)| id);
        let Some(id) = id.or_else(|| self.add(Bookmark::new(path, line))) else {
            return;
        };
        for bookmark in self.all_mut() {
            if bookmark.id == id {
                bookmark.sign = Some(sign);
            } else if bookmark.sign == Some(sign) {
                bookmark.sign = None;
            }
        }
        self.version += 1;
    }

    /// A bookmark at the end of the default list; `None`: there are too many.
    fn add(&mut self, bookmark: Bookmark) -> Option<u64> {
        if self.all().count() >= LIMIT {
            return None;
        }
        let id = self.new_id();
        let default = self.default;
        let list = self.lists.iter_mut().find(|list| list.id == default)?;
        list.bookmarks.push(Bookmark { id, ..bookmark });
        self.version += 1;
        Some(id)
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Takes bookmarks out.
    fn keep(&mut self, stays: impl Fn(&Bookmark) -> bool) {
        let before = self.all().count();
        for list in &mut self.lists {
            list.bookmarks.retain(&stays);
        }
        self.version += u64::from(self.all().count() != before);
    }

    pub fn remove(&mut self, id: u64) {
        self.keep(|bookmark| bookmark.id != id);
    }

    pub fn remove_file(&mut self, list: u64, path: &str) {
        if let Some(list) = self.lists.iter_mut().find(|it| it.id == list) {
            // The bookmark of the file itself has a row of its own.
            let is_there = |it: &Bookmark| it.is_of_a_line() && it.path == path;
            list.bookmarks.retain(|bookmark| !is_there(bookmark));
            self.version += 1;
        }
    }

    pub fn describe(&mut self, id: u64, description: &str) {
        let found = self.all_mut().find(|bookmark| bookmark.id == id);
        let described = found.map(|bookmark| bookmark.description = short(description));
        if described.is_some() {
            self.version += 1;
        }
    }

    /// The line of the next bookmark of the file after a line, or of the one before it; around the ends.
    pub fn step(&self, path: &str, line: u32, is_forward: bool) -> Option<u32> {
        let lines: Vec<u32> = self.in_file(path).iter().map(|it| it.line).collect();
        let found = match is_forward {
            true => lines.iter().find(|&&at| at > line).or(lines.first()),
            false => lines.iter().rev().find(|&&at| at < line).or(lines.last()),
        };
        found.copied()
    }

    /// The edits of a document move its bookmarks with their lines; a line that is deleted whole takes its bookmark with
    /// it. The lines that an edit replaced are found by their text when it is learnt again.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        let mut is_changed = false;
        for list in &mut self.lists {
            list.bookmarks.retain_mut(|bookmark| {
                if !bookmark.is_of_a_line() || bookmark.path != path {
                    return true;
                }
                for edit in edits {
                    if let Some((first, last)) = around(bookmark.line, edit) {
                        let (from, to) = bookmark.touched.unwrap_or((first, last));
                        bookmark.touched = Some((from.min(first), to.max(last)));
                    }
                    let line = moved(bookmark.line, edit);
                    is_changed |= line != Some(bookmark.line);
                    match line {
                        Some(line) => bookmark.line = line,
                        None => return false,
                    }
                }
                true
            });
        }
        self.version += u64::from(is_changed);
    }

    /// A file without a tab has what the person typed in its code beside a list: its bookmarks go with their lines, as
    /// they do with the edits of a tab.
    pub fn written(&mut self, path: &str, edit: &TextEdit, text: &str) {
        self.edited(path, std::slice::from_ref(edit));
        let lines: Vec<&str> = text.split('\n').collect();
        self.learn(path, |line| {
            lines.get(line as usize).copied().unwrap_or_default()
        });
    }

    /// Two bookmarks whose lines became one are one: the first of them, or the one with a sign.
    fn drop_doubles(&mut self, path: &str) {
        let there = self.in_file(path);
        let mut doubles = Vec::new();
        for pair in there.windows(2).filter(|pair| pair[0].line == pair[1].line) {
            let of_the_second = pair[0].sign.is_none() && pair[1].sign.is_some();
            doubles.push(pair[usize::from(!of_the_second)].id);
        }
        if !doubles.is_empty() {
            self.keep(|bookmark| !doubles.contains(&bookmark.id));
        }
    }

    /// The lines of the bookmarks of a document, as they are now. A bookmark whose line went to another place among the
    /// ones that an edit replaced goes there.
    pub fn learn<'a>(&mut self, path: &str, text_of: impl Fn(u32) -> &'a str) {
        let (mut is_new, mut is_moved) = (false, false);
        let of_the_file =
            |bookmark: &&mut Bookmark| bookmark.is_of_a_line() && bookmark.path == path;
        for bookmark in self.all_mut().filter(of_the_file) {
            let touched = bookmark.touched.take();
            let mut text = short(text_of(bookmark.line));
            if let (Some((first, last)), Some(own)) = (touched, &bookmark.text)
                && *own != text
                && !own.is_empty()
            {
                let lines = first..=last.min(first.saturating_add(MOST_LINES));
                let same = lines.filter(|line| short(text_of(*line)) == *own);
                if let Some(same) = same.min_by_key(|line| line.abs_diff(bookmark.line)) {
                    bookmark.line = same;
                    text.clone_from(own);
                    is_moved = true;
                }
            }
            is_new |= bookmark.text.as_ref() != Some(&text);
            bookmark.text = Some(text);
        }
        self.learnt += u64::from(is_new);
        self.version += u64::from(is_moved);
        self.drop_doubles(path);
    }

    /// The files with bookmarks whose lines nobody has read yet.
    pub fn unread(&self) -> BTreeSet<String> {
        let lines = self.all().filter(|bookmark| bookmark.is_of_a_line());
        let unread = lines.filter(|bookmark| bookmark.text.is_none());
        unread.map(|bookmark| bookmark.path.clone()).collect()
    }

    /// The files whose names `new_name` changes have their new ones.
    pub fn renamed(&mut self, new_name: impl Fn(&str) -> Option<String>) {
        let mut is_changed = false;
        for bookmark in self.all_mut() {
            if let Some(new) = new_name(&bookmark.path) {
                bookmark.path = new;
                is_changed = true;
            }
        }
        self.version += u64::from(is_changed);
    }

    /// The person deleted these files.
    pub fn deleted(&mut self, is_gone: impl Fn(&str) -> bool) {
        self.keep(|bookmark| !is_gone(&bookmark.path));
    }

    /// A file is about to come anew from the disk. When the person switches the branch, its files come first and move the
    /// bookmarks, and only then the branch has its new name: the bookmarks of the old one are kept as they were before.
    pub fn from_the_disk(&mut self, path: &str, now: Instant) {
        let is_old = |before: &mut Before| now.duration_since(before.since) > SWITCHING;
        self.before.take_if(is_old);
        let before = self.before.get_or_insert_with(|| Before {
            since: now,
            bookmarks: Vec::new(),
        });
        if before.bookmarks.iter().any(|(_, it)| it.path == path) {
            return;
        }
        for list in &self.lists {
            let there = list.bookmarks.iter();
            let there = there.filter(|it| it.is_of_a_line() && it.path == path);
            before
                .bookmarks
                .extend(there.map(|it| (list.id, it.clone())));
        }
    }

    /// The bookmarks as they were before the files of another branch came ([`Self::from_the_disk`]): their lines are the old
    /// ones, and the ones whose lines the other branch has not are there again.
    pub fn before_the_switch(&self, now: Instant) -> Self {
        let mut own = self.clone();
        let before = own.before.take();
        let before = before.filter(|before| now.duration_since(before.since) <= SWITCHING);
        for (list, bookmark) in before.into_iter().flat_map(|before| before.bookmarks) {
            if let Some(there) = own.all_mut().find(|it| it.id == bookmark.id) {
                there.line = bookmark.line;
            } else if let Some(list) = own.lists.iter_mut().find(|it| it.id == list) {
                list.bookmarks.push(bookmark);
            }
        }
        own
    }

    /// NV-96: the bookmarks of another branch take the place of these.
    pub fn switched_to(&mut self, others: Self) {
        let own = std::mem::replace(self, others);
        self.version = own.version + 1;
        self.learnt = own.learnt + 1;
    }

    /// The branch has its new name: what was before the switch is of no use any more.
    pub fn is_switched(&mut self) {
        self.before = None;
    }

    /// A new list at the end; nothing for an empty name.
    pub fn add_list(&mut self, name: &str) -> Option<u64> {
        let name = short(name);
        if name.is_empty() || self.lists.len() >= LISTS_LIMIT {
            return None;
        }
        let id = self.new_id();
        self.lists.push(List {
            id,
            name,
            bookmarks: Vec::new(),
        });
        self.version += 1;
        Some(id)
    }

    pub fn rename_list(&mut self, id: u64, name: &str) {
        let name = short(name);
        let list = self.lists.iter_mut().find(|list| list.id == id);
        if let Some(list) = list.filter(|_| !name.is_empty()) {
            list.name = name;
            self.version += 1;
        }
    }

    /// Takes a list out with its bookmarks. The last one stays, empty.
    pub fn remove_list(&mut self, id: u64) {
        match self.lists.len() {
            1 => self.lists[0].bookmarks.clear(),
            _ => self.lists.retain(|list| list.id != id),
        }
        if !self.lists.iter().any(|list| list.id == self.default) {
            self.default = self.lists[0].id;
        }
        self.version += 1;
    }

    pub fn set_default(&mut self, id: u64) {
        if self.lists.iter().any(|list| list.id == id) {
            self.default = id;
            self.version += 1;
        }
    }

    /// A bookmark goes to the end of another list.
    pub fn move_to(&mut self, id: u64, list: u64) {
        let Some(bookmark) = self.get(id).cloned() else {
            return;
        };
        if self.lists.iter().any(|it| it.id == list) {
            self.remove(id);
            let list = self.lists.iter_mut().find(|it| it.id == list);
            list.expect("the list").bookmarks.push(bookmark);
        }
    }

    /// A bookmark, or a list, changes places with its neighbour.
    pub fn move_by(&mut self, id: u64, is_down: bool) {
        fn swap<T>(items: &mut [T], at: Option<usize>, is_down: bool) -> bool {
            let other = at.and_then(|at| match is_down {
                true => Some(at + 1).filter(|&other| other < items.len()),
                false => at.checked_sub(1),
            });
            let pair = at.zip(other);
            if let Some((at, other)) = pair {
                items.swap(at, other);
            }
            pair.is_some()
        }
        let at = self.lists.iter().position(|list| list.id == id);
        let mut is_moved = swap(&mut self.lists, at, is_down);
        for list in &mut self.lists {
            let at = list.bookmarks.iter().position(|it| it.id == id);
            is_moved |= swap(&mut list.bookmarks, at, is_down);
        }
        self.version += u64::from(is_moved);
    }

    /// Puts the bookmarks of each list in the order of their files and lines.
    pub fn sort(&mut self) {
        for list in &mut self.lists {
            // A file goes before its lines.
            let place = |it: &Bookmark| (it.path.clone(), it.is_of_a_line(), it.line);
            list.bookmarks.sort_by_cached_key(place);
        }
        self.version += 1;
    }

    pub fn group_by_file(&mut self) {
        self.by_file = !self.by_file;
        self.version += 1;
    }
}

/// Where a line is after an edit; `None`: it was deleted whole.
fn moved(line: u32, edit: &TextEdit) -> Option<u32> {
    let (mut start, mut end) = (edit.range.start, edit.range.end);
    let added = positions::position(&edit.new_text, edit.new_text.len()).line;
    // Whole lines go: the edit is told from the end of what both the first of them and the one after the last begin with.
    if edit.new_text.is_empty() && start.line < end.line && start.character == end.character {
        (start.character, end.character) = (0, 0);
    }
    // Above the line: what is typed at its start, an Enter too, pushes it on.
    if end.line < line || (end.line == line && end.character == 0) {
        return Some(line + start.line + added - end.line);
    }
    // Below it, at its end, or within it.
    let begins_later = start.line > line || (start.line == line && start.character > 0);
    if begins_later || start.line == end.line {
        return Some(line);
    }
    match edit.new_text.is_empty() && end.line > line {
        true => None,
        // Among the lines that are replaced.
        false => Some(start.line + (line - start.line).min(added)),
    }
}

/// The lines, first and last, that an edit put in the place of several ones with this one among them, or that it made of
/// this one.
fn around(line: u32, edit: &TextEdit) -> Option<(u32, u32)> {
    let (start, end) = (edit.range.start.line, edit.range.end.line);
    let added = positions::position(&edit.new_text, edit.new_text.len()).line;
    let is_there = (start..=end).contains(&line) && (start != end || added > 0);
    is_there.then_some((start, start + added))
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn edit(start: (u32, u32), end: (u32, u32), text: &str) -> TextEdit {
        let range = Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1));
        TextEdit::new(range, text)
    }

    fn places(bookmarks: &Bookmarks) -> Vec<(&str, u32, Option<char>)> {
        let all = bookmarks.all();
        all.map(|it| (it.path.as_str(), it.line, it.sign)).collect()
    }

    /// N39, NV-92: the same command puts a bookmark on a line and takes it off; the ones of a file are gone through in
    /// the order of the lines, around the ends.
    #[test]
    fn n39_nv92_a_line_has_a_bookmark_or_none() {
        let mut bookmarks = Bookmarks::default();
        assert_eq!(bookmarks.step("a.ts", 3, true), None);
        for line in [9, 2, 5] {
            bookmarks.toggle("a.ts", line);
        }
        bookmarks.toggle("b.ts", 7);
        bookmarks.toggle("a.ts", 5);
        assert_eq!(
            places(&bookmarks),
            [("a.ts", 9, None), ("a.ts", 2, None), ("b.ts", 7, None)]
        );
        assert_eq!(bookmarks.step("a.ts", 2, true), Some(9));
        assert_eq!(bookmarks.step("a.ts", 9, true), Some(2));
        assert_eq!(bookmarks.step("a.ts", 9, false), Some(2));
        assert_eq!(bookmarks.step("a.ts", 2, false), Some(9));
    }

    /// N39, NV-93: one bookmark has a sign; given to another line it moves there, given to the same line it takes the
    /// bookmark off.
    #[test]
    fn n39_nv93_a_sign_is_the_one_of_one_bookmark() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.sign("a.ts", 1, '3');
        bookmarks.toggle("a.ts", 6);
        bookmarks.sign("a.ts", 6, 'Q');
        assert_eq!(
            places(&bookmarks),
            [("a.ts", 1, Some('3')), ("a.ts", 6, Some('Q'))]
        );
        assert_eq!(bookmarks.signed('Q').unwrap().line, 6);
        bookmarks.sign("a.ts", 6, '3');
        assert_eq!(
            places(&bookmarks),
            [("a.ts", 1, None), ("a.ts", 6, Some('3'))]
        );
        assert!(bookmarks.signed('Q').is_none());
        bookmarks.sign("a.ts", 6, '3');
        bookmarks.sign("a.ts", 7, 'q');
        assert_eq!(places(&bookmarks), [("a.ts", 1, None)]);
    }

    /// N39, NV-92: a bookmark goes with its line: past the lines that come and go above it, down when Enter is pressed
    /// at its start, not when it is pressed at its end; it goes away with the whole line.
    #[test]
    fn n39_nv92_a_bookmark_follows_the_edits() {
        let after = |edits: &[TextEdit]| {
            let mut bookmarks = Bookmarks::default();
            bookmarks.toggle("a.ts", 5);
            let version = bookmarks.version();
            bookmarks.edited("b.ts", edits);
            assert_eq!(bookmarks.all().next().unwrap().line, 5);
            bookmarks.edited("a.ts", edits);
            let line = bookmarks.all().next().map(|bookmark| bookmark.line);
            let is_kept_anew = bookmarks.version() != version;
            assert!(is_kept_anew || line == Some(5), "{edits:?}");
            line
        };
        assert_eq!(after(&[edit((2, 3), (2, 3), "x\ny\n")]), Some(7));
        assert_eq!(after(&[edit((2, 0), (4, 0), "")]), Some(3));
        assert_eq!(after(&[edit((5, 0), (5, 0), "\n")]), Some(6));
        assert_eq!(after(&[edit((5, 4), (5, 4), "\n")]), Some(5));
        assert_eq!(after(&[edit((5, 0), (5, 9), "new")]), Some(5));
        assert_eq!(after(&[edit((5, 0), (5, 0), "typed ")]), Some(5));
        assert_eq!(after(&[edit((8, 0), (9, 0), "")]), Some(5));
        // The line above is joined with it.
        assert_eq!(after(&[edit((4, 7), (5, 2), "")]), Some(4));
        assert_eq!(after(&[edit((5, 0), (6, 0), "")]), None);
        assert_eq!(after(&[edit((3, 2), (8, 0), "")]), None);
        assert_eq!(
            after(&[edit((0, 0), (0, 0), "\n"), edit((1, 0), (2, 0), "")]),
            Some(5)
        );
    }

    /// N39, NV-92: an indented line that is deleted takes its bookmark, though the edit is told from its first word to the
    /// one of the next line.
    #[test]
    fn n39_nv92_an_indented_line_goes_with_its_bookmark() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 4);
        bookmarks.toggle("a.ts", 5);
        bookmarks.edited("a.ts", &[edit((4, 2), (5, 2), "")]);
        assert_eq!(places(&bookmarks), [("a.ts", 4, None)]);
    }

    /// N39, NV-92: a line that went to another place in one edit — Move Line, a line put above it, Reformat Code — keeps
    /// its bookmark by what stands in it, the nearest of several; another text stays where the edit left it.
    #[test]
    fn n39_nv92_a_moved_line_keeps_its_bookmark() {
        let after = |edits: &TextEdit, now: &[&'static str]| {
            let mut bookmarks = Bookmarks::default();
            bookmarks.toggle("a.ts", 5);
            bookmarks.learn("a.ts", |line| if line == 5 { "  one" } else { "" });
            bookmarks.edited("a.ts", std::slice::from_ref(edits));
            let now = now.to_vec();
            bookmarks.learn("a.ts", |line| {
                let at = (line as usize).checked_sub(5);
                at.and_then(|at| now.get(at)).copied().unwrap_or_default()
            });
            let first = bookmarks.all().next().unwrap();
            (first.line, first.text.clone().unwrap())
        };
        let at = |line: u32, text: &str| (line, text.to_owned());
        let swapped = edit((5, 2), (6, 4), "two\n  on");
        assert_eq!(after(&swapped, &["  two", "  one"]), at(6, "one"));
        let above = edit((5, 2), (5, 2), "new\n  ");
        assert_eq!(after(&above, &["  new", "  one"]), at(6, "one"));
        let twice = edit((5, 2), (6, 4), "x\none\none");
        assert_eq!(after(&twice, &["x", "one", "one"]), at(6, "one"));
        let other = edit((5, 2), (6, 4), "x\ny");
        assert_eq!(after(&other, &["  x", "y"]), at(5, "x"));
        // Within the line there is nothing to look for.
        let typed = edit((5, 2), (5, 5), "two");
        assert_eq!(after(&typed, &["  two", "  one"]), at(5, "two"));

        // The second of two such lines is the nearer one.
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 5);
        bookmarks.learn("a.ts", |_| "one");
        bookmarks.edited("a.ts", &[edit((3, 2), (6, 4), "one\nx\ny\none")]);
        bookmarks.learn("a.ts", |line| match line {
            3 | 6 => "one",
            _ => "another",
        });
        assert_eq!(places(&bookmarks), [("a.ts", 6, None)]);
    }

    /// N39, NV-92: two marked lines that became one have one bookmark, the one with the sign.
    #[test]
    fn n39_nv92_joined_lines_have_one_bookmark() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 4);
        bookmarks.sign("a.ts", 5, '1');
        bookmarks.edited("a.ts", &[edit((4, 7), (5, 2), " ")]);
        bookmarks.learn("a.ts", |_| "joined");
        assert_eq!(places(&bookmarks), [("a.ts", 4, Some('1'))]);
    }

    /// N39: the bookmarks of the last run come, and the ones the person set before that stay.
    #[test]
    fn n39_the_bookmarks_of_the_last_run_come() {
        let mut kept = Bookmarks::default();
        kept.sign("a.ts", 1, '1');
        let mut bookmarks = Bookmarks::default();
        assert!(!bookmarks.put_back(kept.clone()));
        assert_eq!(places(&bookmarks), [("a.ts", 1, Some('1'))]);
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 1);
        bookmarks.sign("b.ts", 2, '1');
        bookmarks.sign("b.ts", 3, '2');
        let version = bookmarks.version();
        assert!(bookmarks.put_back(kept));
        assert_eq!(
            places(&bookmarks),
            [
                ("a.ts", 1, Some('1')),
                ("b.ts", 2, None),
                ("b.ts", 3, Some('2'))
            ]
        );
        assert!(bookmarks.version() > version);
        let ids: BTreeSet<u64> = bookmarks.all().map(|bookmark| bookmark.id).collect();
        assert_eq!(ids.len(), 3);
    }

    /// N39, NV-92: the bookmarks follow a file that is renamed and go with one that is deleted.
    #[test]
    fn n39_nv92_the_bookmarks_follow_their_file() {
        let mut bookmarks = Bookmarks::default();
        for path in ["src/a.ts", "src/b.ts", "c.ts"] {
            bookmarks.toggle(path, 1);
        }
        let version = bookmarks.version();
        bookmarks.renamed(|path| path.strip_prefix("src/").map(|name| format!("lib/{name}")));
        bookmarks.deleted(|path| path == "lib/b.ts");
        assert_eq!(
            places(&bookmarks),
            [("lib/a.ts", 1, None), ("c.ts", 1, None)]
        );
        assert_eq!(bookmarks.version(), version + 2);
        bookmarks.deleted(|path| path == "gone.ts");
        assert_eq!(bookmarks.version(), version + 2, "nothing to keep anew");
    }

    /// N39, NV-94: the lists: new ones, the default one, a bookmark that goes to another one, the order; the last list
    /// is never gone.
    #[test]
    fn n39_nv94_the_lists() {
        let mut bookmarks = Bookmarks::default();
        let first = bookmarks.lists()[0].id;
        assert_eq!(bookmarks.add_list("  "), None);
        let second = bookmarks.add_list(" Later ").unwrap();
        for (path, line) in [("b.ts", 3), ("a.ts", 9), ("a.ts", 1)] {
            bookmarks.toggle(path, line);
        }
        let of = |bookmarks: &Bookmarks, list: usize| -> Vec<(String, u32)> {
            let there = bookmarks.lists()[list].bookmarks.iter();
            there.map(|it| (it.path.clone(), it.line)).collect()
        };
        let at = |path: &str, line: u32| (path.to_owned(), line);
        bookmarks.set_default(second);
        assert!(bookmarks.is_default(second) && !bookmarks.is_default(first));
        bookmarks.toggle("c.ts", 0);
        assert_eq!(of(&bookmarks, 1), [at("c.ts", 0)]);
        let moving = bookmarks.at("a.ts", 9).unwrap().id;
        bookmarks.move_to(moving, second);
        assert_eq!(of(&bookmarks, 0), [at("b.ts", 3), at("a.ts", 1)]);
        assert_eq!(of(&bookmarks, 1), [at("c.ts", 0), at("a.ts", 9)]);
        bookmarks.move_by(moving, true);
        assert_eq!(of(&bookmarks, 1), [at("c.ts", 0), at("a.ts", 9)]);
        bookmarks.move_by(moving, false);
        assert_eq!(of(&bookmarks, 1), [at("a.ts", 9), at("c.ts", 0)]);
        bookmarks.sort();
        assert_eq!(of(&bookmarks, 0), [at("a.ts", 1), at("b.ts", 3)]);
        bookmarks.rename_list(second, "Soon");
        bookmarks.move_by(second, false);
        assert_eq!(bookmarks.lists()[0].name, "Soon");
        bookmarks.remove_list(second);
        assert!(bookmarks.is_default(first));
        bookmarks.toggle("b.ts", 8);
        bookmarks.remove_file(first, "b.ts");
        assert_eq!(of(&bookmarks, 0), [at("a.ts", 1)]);
        bookmarks.remove_list(first);
        assert_eq!((bookmarks.lists().len(), bookmarks.all().count()), (1, 0));
    }

    /// N39, NV-94: a description is one line of the tree: the beginning of what was typed.
    #[test]
    fn n39_nv94_a_description_is_short() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 1);
        let id = bookmarks.at("a.ts", 1).unwrap().id;
        bookmarks.describe(id, &format!("  {}", "é".repeat(LENGTH + 1)));
        assert_eq!(bookmarks.get(id).unwrap().description, "é".repeat(LENGTH));
    }

    /// N54, NV-95: a file and a folder have a bookmark of their own: the lines of the file, their edits and the steps
    /// between them know nothing of it; it goes with the name of the file, and away with the file.
    #[test]
    fn n54_nv95_a_file_and_a_folder_have_bookmarks() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle_whole("src", Of::Directory);
        bookmarks.toggle("src/a.ts", 0);
        bookmarks.toggle_whole("src/a.ts", Of::File);
        bookmarks.toggle("src/a.ts", 4);
        let kinds = |bookmarks: &Bookmarks| -> Vec<(String, Of, u32)> {
            let all = bookmarks.all();
            all.map(|it| (it.path.clone(), it.of, it.line)).collect()
        };
        let at = |path: &str, of, line| (path.to_owned(), of, line);
        assert_eq!(
            kinds(&bookmarks),
            [
                at("src", Of::Directory, 0),
                at("src/a.ts", Of::Line, 0),
                at("src/a.ts", Of::File, 0),
                at("src/a.ts", Of::Line, 4)
            ]
        );
        let lines: Vec<u32> = bookmarks
            .in_file("src/a.ts")
            .iter()
            .map(|it| it.line)
            .collect();
        assert_eq!(lines, [0, 4]);
        assert_eq!(bookmarks.at("src/a.ts", 0).unwrap().of, Of::Line);
        assert_eq!(bookmarks.whole("src/a.ts").unwrap().of, Of::File);
        assert!(bookmarks.at("src", 0).is_none() && bookmarks.whole("b.ts").is_none());
        bookmarks.learn("src/a.ts", |_| "text");
        assert_eq!(bookmarks.whole("src/a.ts").unwrap().text, None);
        assert_eq!(bookmarks.unread().len(), 0, "nobody reads a file for them");
        // The first line goes with its bookmark, the file stays marked.
        bookmarks.edited("src/a.ts", &[edit((0, 0), (1, 0), "")]);
        assert_eq!(
            kinds(&bookmarks),
            [
                at("src", Of::Directory, 0),
                at("src/a.ts", Of::File, 0),
                at("src/a.ts", Of::Line, 3)
            ]
        );
        bookmarks.renamed(|path| path.strip_prefix("src").map(|rest| format!("lib{rest}")));
        bookmarks.sort();
        assert_eq!(
            kinds(&bookmarks),
            [
                at("lib", Of::Directory, 0),
                at("lib/a.ts", Of::File, 0),
                at("lib/a.ts", Of::Line, 3)
            ]
        );
        let list = bookmarks.lists()[0].id;
        bookmarks.remove_file(list, "lib/a.ts");
        assert!(bookmarks.whole("lib/a.ts").is_some(), "only its lines go");
        bookmarks.toggle_whole("lib/a.ts", Of::File);
        bookmarks.deleted(|path| path == "lib");
        assert_eq!(kinds(&bookmarks), []);
    }

    /// N54, NV-95: what was marked before the bookmarks of the last run came stays, once.
    #[test]
    fn n54_nv95_the_bookmarks_of_files_come_back() {
        let mut kept = Bookmarks::default();
        kept.toggle_whole("a.ts", Of::File);
        kept.toggle("a.ts", 0);
        let mut bookmarks = Bookmarks::default();
        for path in ["a.ts", "b.ts"] {
            bookmarks.toggle_whole(path, Of::File);
        }
        bookmarks.toggle("b.ts", 0);
        assert!(bookmarks.put_back(kept));
        let all: Vec<_> = bookmarks
            .all()
            .map(|it| (it.path.as_str(), it.of))
            .collect();
        assert_eq!(
            all,
            [
                ("a.ts", Of::File),
                ("a.ts", Of::Line),
                ("b.ts", Of::File),
                ("b.ts", Of::Line)
            ]
        );
    }

    /// N54, NV-95: the open tabs are a list of files; there are never more bookmarks than there may be.
    #[test]
    fn n54_nv95_a_list_of_files() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("a.ts", 1);
        bookmarks.add_files("  ", &["a.ts".into()]);
        assert_eq!(bookmarks.lists().len(), 1, "a list has a name");
        bookmarks.add_files("Review", &["a.ts".into(), "b.ts".into()]);
        let list = &bookmarks.lists()[1];
        assert_eq!(list.name, "Review");
        let files: Vec<_> = list.bookmarks.iter().map(|it| (&*it.path, it.of)).collect();
        assert_eq!(files, [("a.ts", Of::File), ("b.ts", Of::File)]);
        assert_ne!(list.bookmarks[0].id, list.bookmarks[1].id);
        let many: Vec<String> = (0..LIMIT).map(|at| format!("{at}.ts")).collect();
        bookmarks.add_files("Many", &many);
        assert_eq!(bookmarks.all().count(), LIMIT);
        assert_eq!(bookmarks.lists()[2].bookmarks.len(), LIMIT - 3);
    }

    /// N54, NV-96: the files of another branch come before its name does: the bookmarks of the old branch are the ones
    /// from before that, without what the person did not touch. After a while a file from the disk is only that.
    #[test]
    fn n54_nv96_the_lines_before_the_switch() {
        let mut bookmarks = Bookmarks::default();
        for line in [2, 5] {
            bookmarks.toggle("a.ts", line);
        }
        bookmarks.toggle("b.ts", 1);
        let start = Instant::now();
        bookmarks.from_the_disk("a.ts", start);
        bookmarks.edited("a.ts", &[edit((1, 0), (3, 0), "")]);
        assert_eq!(places(&bookmarks), [("a.ts", 3, None), ("b.ts", 1, None)]);
        // The same file comes once more: the first time counts.
        bookmarks.from_the_disk("a.ts", start + SWITCHING / 2);
        bookmarks.edited("a.ts", &[edit((0, 0), (0, 0), "\n")]);
        let before = bookmarks.before_the_switch(start + SWITCHING);
        let mut lines = places(&before);
        lines.sort_unstable();
        assert_eq!(
            lines,
            [("a.ts", 2, None), ("a.ts", 5, None), ("b.ts", 1, None)]
        );
        assert_eq!(places(&bookmarks), [("a.ts", 4, None), ("b.ts", 1, None)]);

        let late = start + SWITCHING + Duration::from_secs(1);
        assert_eq!(
            places(&bookmarks.before_the_switch(late)),
            places(&bookmarks)
        );
        // Another file later: what was remembered long ago is not of this switch.
        bookmarks.from_the_disk("b.ts", late);
        bookmarks.edited("b.ts", &[edit((0, 0), (0, 0), "\n")]);
        let before = bookmarks.before_the_switch(late);
        assert_eq!(places(&before), [("a.ts", 4, None), ("b.ts", 1, None)]);
        bookmarks.is_switched();
        let before = bookmarks.before_the_switch(late);
        assert_eq!(places(&before), [("a.ts", 4, None), ("b.ts", 2, None)]);
    }
}

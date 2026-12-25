//! The commits of the log, read with `gix` on a thread of the plugin (GIT-6, AR-4).
//!
//! The order is the one of `git log --topo-order`: `gix` gives it itself (`Sorting::TopoOrder`, the probe of
//! step 1 compared them row by row on 50 thousand commits), so `bek.rs` of the donor is not taken (question 1
//! of docs/decisions/0050). With a commit-graph the first thousand rows come in under a millisecond; without
//! one `gix` walks the whole history before the first row. The rows go to the view by parts, the first one
//! small, so that the list shows at once; the reader looks at the flag of the reading between commits and
//! stops when nobody waits for it.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use gix::{bstr::ByteSlice as _, revision::walk::Info};

use super::{
    ChangeKind, Commit, Fed, Feed, Filter, Label, LabelKind, ObjectId, Part, References, RootOf,
    TextFilter, details::changed_files, graph::Layout, select,
};
use crate::{
    repository::{Read, ReadError},
    signatures::is_signed,
};

/// The rows of the first part: what fills the window at once.
pub const FIRST_PART: usize = 100;
/// The rows of every next part.
pub const PART: usize = 2_000;
/// A filter that leaves commits out gives what it found after so many commits of the walk, a part not full yet: what is
/// found shows while the walk goes on (UI-26), not after it.
pub const FOUND_EVERY: usize = 1_000;
/// What `gix` keeps of the objects it read: the probe measured the log without a commit-graph 4 times faster
/// with it (docs/plans/stage-3/report-step-1-git.md, 1.3).
const OBJECT_CACHE: usize = 32 * 1024 * 1024;

const LOCAL: &str = "refs/heads/";
const REMOTE: &str = "refs/remotes/";
const TAG: &str = "refs/tags/";

/// The references with the commits they name, and the labels of the commits.
pub fn refs(repository: &gix::Repository) -> Read<References> {
    let mut refs = References::default();
    let head = repository.head().map_err(ReadError::of)?;
    let current = head.referent_name().map(|name| name.as_bstr().to_string());
    refs.head = head.id().map(|id| id.detach());
    let platform = repository.references().map_err(ReadError::of)?;
    for reference in platform.all().map_err(ReadError::of)? {
        let Ok(mut reference) = reference else {
            continue; // a broken reference is no label
        };
        let full = reference.name().as_bstr().to_string();
        let (kind, short) = if let Some(short) = full.strip_prefix(LOCAL) {
            let kind = match Some(&full) == current.as_ref() {
                true => LabelKind::Current,
                false => LabelKind::Local,
            };
            (kind, short.to_owned())
        } else if let Some(short) = full.strip_prefix(REMOTE) {
            // `origin/HEAD` names another branch of the remote.
            if short.ends_with("/HEAD") {
                continue;
            }
            (LabelKind::Remote, short.to_owned())
        } else if let Some(short) = full.strip_prefix(TAG) {
            (LabelKind::Tag, short.to_owned())
        } else {
            continue; // the stash, notes and the like are not in the log
        };
        let Ok(id) = reference.peel_to_id() else {
            continue;
        };
        let id = id.detach();
        // A tag of a tree or a blob is not on the log.
        let is_commit = repository
            .find_header(id)
            .is_ok_and(|header| header.kind() == gix::object::Kind::Commit);
        if !is_commit {
            continue;
        }
        refs.names.push((full, id));
        refs.labels
            .entry(id)
            .or_default()
            .push(Label { kind, name: short });
    }
    if current.is_none()
        && let Some(head) = refs.head
    {
        refs.labels.entry(head).or_default().push(Label {
            kind: LabelKind::Head,
            name: "HEAD".into(),
        });
    }
    for labels in refs.labels.values_mut() {
        labels.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    }
    Ok(refs)
}

/// A repository that a reading goes through, and its number among the ones of the project (G51).
pub struct Root {
    pub number: u8,
    pub repository: gix::Repository,
}

/// The references of the repositories of `roots` together (G51), the one the window works with first; `all` are the ones
/// of the project by their numbers, none of them for the only one. A repository that cannot be read has nothing, unless it
/// is the first one.
pub fn refs_of(roots: &[Root], all: Vec<RootOf>) -> Read<(References, Vec<References>)> {
    let mut each = Vec::new();
    for (at, root) in roots.iter().enumerate() {
        each.push(match refs(&root.repository) {
            Ok(refs) => refs,
            Err(error) if at == 0 => return Err(error),
            Err(_) => References::default(),
        });
    }
    if all.is_empty() {
        return Ok((each.first().cloned().unwrap_or_default(), each));
    }
    let mut together = References {
        head: each.first().and_then(|refs| refs.head),
        roots: all,
        ..References::default()
    };
    for (root, refs) in roots.iter().zip(&each) {
        if let Some(of) = together.roots.get_mut(usize::from(root.number)) {
            let mut labels = refs.labels.values().flatten();
            let current = labels.find(|label| label.kind == LabelKind::Current);
            of.current = current.map(|label| label.name.clone());
            of.head = refs.head;
        }
        together.names.extend(refs.names.iter().cloned());
        for (id, labels) in &refs.labels {
            let known = together.labels.entry(*id).or_default();
            // Two clones of one repository have the same commits.
            let new = labels.iter().filter(|label| !known.contains(label));
            let new: Vec<Label> = new.cloned().collect();
            known.extend(new);
        }
    }
    Ok((together, each))
}

/// Reads the log of `filter` into `feed` by parts until it ends or `stop` is set. Gives [`Fed::Start`] first. `now` is
/// the time of the reading in seconds since 1970-01-01 UTC: the last days of the filter of the date count from it.
pub fn read(
    repository: gix::Repository,
    filter: &Filter,
    zone: jiff::tz::TimeZone,
    now: i64,
    feed: &Feed,
    stop: &AtomicBool,
) -> Read<Vec<String>> {
    let roots = vec![Root {
        number: 0,
        repository,
    }];
    read_roots(roots, Vec::new(), filter, None, (zone, now), feed, stop)
}

/// The walk through the commits of one repository.
struct Trail<'a> {
    number: u8,
    repository: &'a gix::Repository,
    commits: Box<dyn Iterator<Item = Read<Info<'a>>> + 'a>,
    /// The commits of the current branch that come next (G45).
    of_the_branch: HashSet<ObjectId>,
    paths: Option<Paths<'a>>,
    /// The commit that is next, and when it was made: of several walks the one with the newest commit goes on.
    next: Option<(i64, Info<'a>)>,
}

impl<'a> Trail<'a> {
    /// `None`: the filter Branch names nothing of this repository.
    fn new(
        root: &'a Root,
        refs: &References,
        filter: &Filter,
        file: Option<&'a FileHistory>,
    ) -> Read<Option<Self>> {
        let repository = &root.repository;
        let tips = match file.and_then(|file| file.from) {
            Some(from) => vec![from],
            None => refs.tips(filter.branch.as_deref()),
        };
        if tips.is_empty() {
            return Ok(None);
        }
        let mut walk = repository
            .rev_walk(tips)
            .sorting(gix::revision::walk::Sorting::TopoOrder)
            .with_hidden(hidden(repository, refs, filter.branch.as_deref()));
        if filter.first_parent {
            walk = walk.first_parent_only();
        }
        let commits = walk.all().map_err(ReadError::of)?;
        Ok(Some(Self {
            number: root.number,
            repository,
            commits: Box::new(commits.map(|info| info.map_err(ReadError::of))),
            of_the_branch: refs.head.into_iter().collect(),
            paths: filter.path.as_deref().map(|path| match file {
                Some(file) => Paths::Followed(FileChanges::new(path, file)),
                None => Paths::Named(select::values(path).map(PathChanges::new).collect()),
            }),
            next: None,
        }))
    }

    /// The next commit is looked up, with its time unless the walk is `alone`.
    fn go_on(&mut self, alone: bool) -> Read<()> {
        self.next = match self.commits.next().transpose()? {
            Some(info) if alone => Some((0, info)),
            Some(info) => Some((made_at(&info)?, info)),
            None => None,
        };
        Ok(())
    }

    /// Whether the commit changed what the filter Paths names.
    fn takes(&mut self, id: ObjectId, tree: ObjectId, parents: &[ObjectId]) -> Read<bool> {
        match &mut self.paths {
            Some(Paths::Named(paths)) => {
                // Each of them is asked: it keeps what it finds for the parents.
                let mut is_changed = false;
                for path in paths {
                    is_changed |= path.changed(self.repository, id, tree, parents)?;
                }
                Ok(is_changed)
            }
            Some(Paths::Followed(file)) => file.changed(self.repository, id, tree, parents),
            None => Ok(true),
        }
    }
}

/// When a commit was made, in seconds since 1970-01-01 UTC.
fn made_at(info: &Info<'_>) -> Read<i64> {
    let commit = info.object().map_err(ReadError::of)?;
    let decoded = commit.decode().map_err(ReadError::of)?;
    let committer = decoded.committer().map_err(ReadError::of)?;
    Ok(committer.time().map_or(0, |time| time.seconds))
}

/// The walk whose next commit is the newest one; of equal ones the first.
fn newest(walks: &[Trail<'_>]) -> Option<usize> {
    let waiting = walks.iter().enumerate();
    let waiting = waiting.filter_map(|(at, walk)| Some((walk.next.as_ref()?.0, Reverse(at))));
    waiting.max().map(|(_, Reverse(at))| at)
}

/// The same for every repository of `roots`, the one the window works with first, as one list (G51): a commit stands
/// before the ones it was made after, whichever repository has them, and after its children. `all` are the repositories of
/// the project. With `file` it is the history of one file (G15): the path of the filter is followed through its renames.
pub(crate) fn read_roots(
    mut roots: Vec<Root>,
    all: Vec<RootOf>,
    filter: &Filter,
    file: Option<&FileHistory>,
    (zone, now): (jiff::tz::TimeZone, i64),
    feed: &Feed,
    stop: &AtomicBool,
) -> Read<Vec<String>> {
    let began = Instant::now();
    for root in &mut roots {
        root.repository.object_cache_size_if_unset(OBJECT_CACHE);
    }
    let (refs, each) = refs_of(&roots, all)?;
    let refs = Arc::new(refs);
    let tips = match file.and_then(|file| file.from) {
        Some(from) => vec![from],
        None => refs.tips(filter.branch.as_deref()),
    };
    let selection = match Selection::new(filter, now, &zone) {
        Ok(selection) => selection,
        Err(reason) => {
            feed.send(Fed::WrongPattern(reason));
            feed.send(Fed::Done {
                took: began.elapsed(),
            });
            return Ok(Vec::new());
        }
    };
    feed.send(Fed::Start { refs, tips, zone });
    let mut reader = Reader::new(file.is_some());
    let first = roots.first().map_or(0, |root| root.number);
    let mut walks = Vec::new();
    let mut mailmaps = Vec::new();
    for (root, refs) in roots.iter().zip(&each) {
        match Trail::new(root, refs, filter, file) {
            Ok(Some(walk)) => {
                walks.push(walk);
                mailmaps.push(root.repository.open_mailmap());
            }
            Ok(None) => {}
            Err(error) if root.number == first => return Err(error),
            Err(_) => {}
        }
    }
    // A repository inside of the project that cannot be read has no more commits; without the first one there is no log.
    let alone = walks.len() == 1;
    let go_on = |walk: &mut Trail<'_>| match walk.go_on(alone) {
        Err(error) if walk.number == first => Err(error),
        _ => Ok(()),
    };
    for walk in &mut walks {
        go_on(walk)?;
    }
    // The commits the walks went through.
    let mut walked = 0_usize;
    while let Some(at) = newest(&walks) {
        if stop.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let (walk, mailmap) = (&mut walks[at], &mailmaps[at]);
        let Some((_, info)) = walk.next.take() else {
            break;
        };
        go_on(walk)?;
        let mut parents: Vec<ObjectId> = info.parent_ids().map(|id| id.detach()).collect();
        if filter.first_parent {
            parents.truncate(1);
        }
        let is_current = walk.of_the_branch.remove(&info.id);
        if is_current {
            walk.of_the_branch.extend(&parents);
        }
        let commit = info.object().map_err(ReadError::of)?;
        let decoded = commit.decode().map_err(ReadError::of)?;
        // By the commit itself: the walk may give the first parent alone.
        let is_merge = decoded.parents.len() > 1;
        let author = decoded.author().map_err(ReadError::of)?;
        let name = match mailmap.try_resolve_ref(author).and_then(|found| found.name) {
            Some(name) => name.to_str_lossy().into_owned(),
            None => author.name.trim().to_str_lossy().into_owned(),
        };
        let time = author.time().map_or(0, |time| time.seconds);
        reader.saw(&name);
        let shown = !(filter.no_merges && is_merge)
            && selection.takes(&info.id, &name, time, decoded.message)
            && walk.takes(info.id, decoded.tree(), &parents)?;
        walked += 1;
        if !filter.has_graph()
            && walked.is_multiple_of(FOUND_EVERY)
            && let Some(part) = reader.rest()
        {
            feed.send(Fed::Part(part));
        }
        let id = (walk.number, info.id);
        if !shown {
            reader.leave_out(id, &parents);
            continue;
        }
        let subject = gix::objs::commit::MessageRef::from_bytes(decoded.message).summary();
        let subject = subject.to_str_lossy().into_owned().into_boxed_str();
        let marks = Marks {
            is_merge,
            is_current,
            is_signed: is_signed(&decoded),
        };
        if let Some(part) = reader.take(id, &parents, name, time, subject, marks) {
            feed.send(Fed::Part(part));
        }
    }
    if let Some(part) = reader.rest() {
        feed.send(Fed::Part(part));
    }
    feed.send(Fed::Done {
        took: began.elapsed(),
    });
    Ok(reader.all_authors())
}

/// What the walk of a comparison `<one>...<other>` does not go into: their merge bases and what is below them, the
/// commits both have (UI-24, decision 46 of docs/plans/stage-6b.md); and into the branches that are left out (G44).
fn hidden(repository: &gix::Repository, refs: &References, branch: Option<&str>) -> Vec<ObjectId> {
    let Some(branch) = branch else {
        return Vec::new();
    };
    let mut hidden = select::left_out(branch, refs);
    for part in select::parts(branch) {
        let select::Part::Either { one, other } = part else {
            continue;
        };
        let (one, other) = (refs.tips(Some(one)), refs.tips(Some(other)));
        if let (Some(one), Some(other)) = (one.first(), other.first())
            && let Ok(bases) = repository.merge_bases_many(*one, &[*other])
        {
            hidden.extend(bases.into_iter().map(|base| base.detach()));
        }
    }
    hidden
}

/// What the filters but the branch take (UI-26, docs/decisions/0151): an author, a text or the start of an id, a time.
struct Selection {
    author: Option<String>,
    text: Option<Text>,
    /// From (with it), to (without it): seconds since 1970-01-01 UTC.
    since: Option<i64>,
    until: Option<i64>,
}

/// The field "Text or hash" ready to match.
struct Text {
    /// The query in lower case when case does not matter.
    plain: Option<String>,
    regex: Option<regex::Regex>,
    match_case: bool,
    /// The start of an id, in lower case.
    hash: Option<String>,
}

impl Selection {
    /// `Err` with the words of `regex` when the query is not a regular expression.
    fn new(filter: &Filter, now: i64, zone: &jiff::tz::TimeZone) -> Result<Self, String> {
        let text = filter.text.as_ref().map(Text::new).transpose()?;
        let (since, until) = filter
            .date
            .map_or((None, None), |date| date.bounds(now, zone));
        Ok(Self {
            author: filter.author.clone(),
            text,
            since,
            until,
        })
    }

    fn takes(&self, id: &ObjectId, author: &str, time: i64, message: &gix::bstr::BStr) -> bool {
        if self
            .author
            .as_deref()
            .is_some_and(|wanted| select::values(wanted).all(|wanted| wanted != author))
        {
            return false;
        }
        if self.since.is_some_and(|since| time < since)
            || self.until.is_some_and(|until| time >= until)
        {
            return false;
        }
        self.text
            .as_ref()
            .is_none_or(|text| text.takes(id, message))
    }
}

impl Text {
    fn new(filter: &TextFilter) -> Result<Self, String> {
        let regex = match filter.regex {
            true => Some(
                regex::RegexBuilder::new(&filter.query)
                    .case_insensitive(!filter.match_case)
                    .multi_line(true)
                    .build()
                    .map_err(|error| error.to_string())?,
            ),
            false => None,
        };
        let plain = (!filter.regex).then(|| match filter.match_case {
            true => filter.query.clone(),
            false => filter.query.to_lowercase(),
        });
        Ok(Self {
            plain,
            regex,
            match_case: filter.match_case,
            hash: filter.hash_prefix(),
        })
    }

    /// The whole message, the subject with the body, has the text; or the id starts with it.
    fn takes(&self, id: &ObjectId, message: &gix::bstr::BStr) -> bool {
        if let Some(hash) = &self.hash
            && id.to_hex().to_string().starts_with(hash.as_str())
        {
            return true;
        }
        let message = message.to_str_lossy();
        if let Some(regex) = &self.regex {
            return regex.is_match(&message);
        }
        match (&self.plain, self.match_case) {
            (Some(plain), true) => message.contains(plain.as_str()),
            (Some(plain), false) => message.to_lowercase().contains(plain.as_str()),
            (None, _) => true,
        }
    }
}

/// How a reading looks at the path of its filter.
enum Paths<'a> {
    Named(Vec<PathChanges>),
    Followed(FileChanges<'a>),
}

/// What the history of one file starts at, and what it learns (G15, docs/decisions/0197).
#[derive(Default)]
pub(crate) struct FileHistory {
    /// The commit it starts at; without one the branch of the filter says it.
    pub(crate) from: Option<ObjectId>,
    /// The names the file had in the commits of its history.
    names: Mutex<HashMap<ObjectId, Arc<str>>>,
}

impl FileHistory {
    pub(crate) fn starting_at(from: Option<ObjectId>) -> Self {
        Self {
            from,
            ..Self::default()
        }
    }

    /// What the file was called in a commit of its history.
    pub(crate) fn name_in(&self, commit: &ObjectId) -> Option<Arc<str>> {
        let names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        names.get(commit).cloned()
    }
}

/// What a path names in the tree of a commit: the object and its mode, none when it is not there.
type Entry = Option<(ObjectId, gix::object::tree::EntryMode)>;

fn entry_at(repository: &gix::Repository, tree: ObjectId, path: &str) -> Read<Entry> {
    let tree = repository.find_tree(tree).map_err(ReadError::of)?;
    let entry = tree.lookup_entry_by_path(path).map_err(ReadError::of)?;
    Ok(entry.map(|entry| (entry.object_id(), entry.mode())))
}

/// Whether a commit changed a file (G15), as `git log --follow` has it: a merge that has the file of one of its parents
/// did not, and before a commit that renamed the file it is looked for under its earlier name. In the order of the walk a
/// child comes before its parents and tells them the name; of several children the first one does.
struct FileChanges<'a> {
    path: Arc<str>,
    history: &'a FileHistory,
    /// The name of the file in the commits that were named as parents, and what it names there when it was looked up.
    waiting: HashMap<ObjectId, (Arc<str>, Option<Entry>)>,
}

impl<'a> FileChanges<'a> {
    fn new(path: &str, history: &'a FileHistory) -> Self {
        Self {
            path: path.trim_matches('/').into(),
            history,
            waiting: HashMap::new(),
        }
    }

    fn changed(
        &mut self,
        repository: &gix::Repository,
        id: ObjectId,
        tree: ObjectId,
        parents: &[ObjectId],
    ) -> Read<bool> {
        let (name, known) = match self.waiting.remove(&id) {
            Some(waiting) => waiting,
            None => (self.path.clone(), None),
        };
        let own = match known {
            Some(entry) => entry,
            None => entry_at(repository, tree, &name)?,
        };
        let mut is_changed = !parents.is_empty() || own.is_some();
        for parent in parents {
            let commit = repository.find_commit(*parent).map_err(ReadError::of)?;
            let tree = commit.tree_id().map_err(ReadError::of)?.detach();
            let before = entry_at(repository, tree, &name)?;
            is_changed &= before != own;
            let named = match (before, own) {
                (None, Some(_)) => match renamed_from(repository, id, *parent, &name)? {
                    Some(old) => (old, None),
                    None => (name.clone(), Some(None)),
                },
                _ => (name.clone(), Some(before)),
            };
            self.waiting.entry(*parent).or_insert(named);
        }
        if is_changed {
            let names = self.history.names.lock();
            let mut names = names.unwrap_or_else(PoisonError::into_inner);
            names.insert(id, name);
        }
        Ok(is_changed)
    }
}

/// The name in the parent of a file that the commit renamed.
fn renamed_from(
    repository: &gix::Repository,
    commit: ObjectId,
    parent: ObjectId,
    name: &str,
) -> Read<Option<Arc<str>>> {
    let commit = repository.find_commit(commit).map_err(ReadError::of)?;
    let files = changed_files(repository, &commit, Some(parent))?.into_iter();
    let mut renamed = files.filter(|file| file.kind == ChangeKind::Renamed && file.path == name);
    Ok(renamed.next().and_then(|file| file.old_path).map(Arc::from))
}

/// Whether a commit changed a folder or a file (UI-26): `git log --full-history -- <path>` without parent rewriting
/// takes a commit when what the path names in its tree differs from what it names in the tree of a parent — a change,
/// an addition, a removal; so a merge that brings a change of one side is taken, and one that has the path of both
/// sides is not; a root commit when the path is there. The entries are kept from the commit that names a parent until
/// the row of the parent: in the order of the walk every child comes before its parents.
struct PathChanges {
    path: String,
    entries: HashMap<ObjectId, Entry>,
}

impl PathChanges {
    fn new(path: &str) -> Self {
        Self {
            path: path.trim_matches('/').to_owned(),
            entries: HashMap::new(),
        }
    }

    fn entry_in_tree(&self, repository: &gix::Repository, tree: ObjectId) -> Read<Entry> {
        if self.path.is_empty() {
            return Ok(Some((tree, gix::object::tree::EntryKind::Tree.into())));
        }
        entry_at(repository, tree, &self.path)
    }

    fn changed(
        &mut self,
        repository: &gix::Repository,
        id: ObjectId,
        tree: ObjectId,
        parents: &[ObjectId],
    ) -> Read<bool> {
        let own = match self.entries.remove(&id) {
            Some(entry) => entry,
            None => self.entry_in_tree(repository, tree)?,
        };
        if parents.is_empty() {
            return Ok(own.is_some());
        }
        let mut changed = false;
        for parent in parents {
            let entry = match self.entries.get(parent) {
                Some(entry) => *entry,
                None => {
                    let commit = repository.find_commit(*parent).map_err(ReadError::of)?;
                    let tree = commit.tree_id().map_err(ReadError::of)?.detach();
                    let entry = self.entry_in_tree(repository, tree)?;
                    self.entries.insert(*parent, entry);
                    entry
                }
            };
            if entry != own {
                changed = true;
            }
        }
        Ok(changed)
    }
}

/// What a row says of its commit beside the words.
#[derive(Clone, Copy, Default)]
struct Marks {
    is_merge: bool,
    is_current: bool,
    is_signed: bool,
}

/// A commit of the repository with this number: two clones of one repository have the same commits (G51).
type Key = (u8, ObjectId);

/// Makes the rows and the parts of the commits as they come.
struct Reader {
    /// The history of one file: a flat list without a graph.
    flat: bool,
    layout: Layout,
    /// The keys of the commits the layout knows and waits for: a commit is named by its key from the time a
    /// commit above it names it as a parent, until its own row; then nothing names it again.
    keys: HashMap<Key, u32>,
    next_key: u32,
    /// The authors by name, the number of each in the order they came.
    authors: HashMap<String, u32>,
    new_authors: Vec<String>,
    /// The authors of every commit the walk went through, shown or not: for the list of the filter.
    seen: HashSet<String>,
    rows: Vec<Commit>,
    size: usize,
}

impl Reader {
    fn new(flat: bool) -> Self {
        Self {
            flat,
            layout: Layout::default(),
            keys: HashMap::new(),
            next_key: 0,
            authors: HashMap::new(),
            new_authors: Vec::new(),
            seen: HashSet::new(),
            rows: Vec::new(),
            size: FIRST_PART,
        }
    }

    /// An author the walk went through.
    fn saw(&mut self, name: &str) {
        if !self.seen.contains(name) {
            self.seen.insert(name.to_owned());
        }
    }

    fn key(&mut self, id: Key) -> u32 {
        *self.keys.entry(id).or_insert_with(|| {
            self.next_key += 1;
            self.next_key
        })
    }

    /// Adds a commit that the filters took; a part when it is full.
    fn take(
        &mut self,
        id: Key,
        parents: &[ObjectId],
        name: String,
        time: i64,
        subject: Box<str>,
        marks: Marks,
    ) -> Option<Part> {
        if !self.flat {
            let key = self.keys.remove(&id).unwrap_or_else(|| {
                self.next_key += 1;
                self.next_key
            });
            let parents = parents.iter().map(|parent| self.key((id.0, *parent)));
            let parents: Vec<u32> = parents.collect();
            self.layout.push(key, &parents);
        }
        let count = self.authors.len() as u32;
        let author = *self.authors.entry(name).or_insert_with_key(|name| {
            self.new_authors.push(name.clone());
            count
        });
        self.rows.push(Commit {
            id: id.1,
            root: id.0,
            subject,
            author,
            time,
            merge: marks.is_merge,
            is_current: marks.is_current,
            signed: marks.is_signed,
        });
        if self.rows.len() < self.size {
            return None;
        }
        self.size = PART;
        self.rest()
    }

    /// A commit that the filters leave out: the lines go past it (G45).
    fn leave_out(&mut self, id: Key, parents: &[ObjectId]) {
        if self.flat {
            return;
        }
        // Nothing waits for it: a branch that is left out has no line.
        if let Some(key) = self.keys.remove(&id) {
            let parent = parents.first().map(|parent| self.key((id.0, *parent)));
            self.layout.skip(key, parent);
        }
    }

    /// The rows not given yet.
    fn rest(&mut self) -> Option<Part> {
        if self.rows.is_empty() {
            return None;
        }
        Some(Part {
            commits: std::mem::take(&mut self.rows),
            graph: (!self.flat).then(|| self.layout.take()),
            authors: std::mem::take(&mut self.new_authors),
        })
    }

    /// Every author the walk went through, sorted by name, for the list of the filter.
    fn all_authors(&self) -> Vec<String> {
        let mut authors: Vec<String> = self.seen.iter().cloned().collect();
        authors.sort_by_key(|name| name.to_lowercase());
        authors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::DateFilter;

    fn id(number: u32) -> ObjectId {
        let mut bytes = [0u8; 20];
        bytes[..4].copy_from_slice(&number.to_be_bytes());
        ObjectId::from_bytes_or_panic(&bytes)
    }

    /// GIT-6: the first part is small, the next ones big; every author is named once, in the part where it
    /// came first; the keys of the commits that the layout no longer waits for are forgotten.
    #[test]
    fn git6_the_rows_go_by_parts_with_their_graph() {
        let mut reader = Reader::new(false);
        let mut parts = Vec::new();
        let count = FIRST_PART + PART + 5;
        for index in 0..count {
            // A linear history: the parent of each is the next one.
            let parents: Vec<ObjectId> = match index + 1 < count {
                true => vec![id(index as u32 + 1)],
                false => vec![],
            };
            let this = id(index as u32);
            let author = format!("author {}", index % 3);
            reader.saw(&author);
            let marks = Marks::default();
            parts.extend(reader.take((0, this), &parents, author, index as i64, "s".into(), marks));
        }
        parts.extend(reader.rest());
        let sizes: Vec<usize> = parts.iter().map(|part| part.commits.len()).collect();
        assert_eq!(sizes, [FIRST_PART, PART, 5]);
        assert_eq!(parts[0].authors, ["author 0", "author 1", "author 2"]);
        assert!(parts[1].authors.is_empty());
        let rows: usize = parts
            .iter()
            .map(|part| part.graph.as_ref().unwrap().len())
            .sum();
        assert_eq!(rows, count);
        assert!(reader.keys.is_empty(), "{} keys kept", reader.keys.len());
        assert_eq!(reader.all_authors(), ["author 0", "author 1", "author 2"]);
    }

    /// Runs `commits` — an author, a time and a message each, the parent of each the next one — through the filter as
    /// [`read`] does: the subjects of the rows, and whether they have a graph.
    fn shown(filter: &Filter, now: i64, commits: &[(&str, i64, &str)]) -> (Vec<String>, bool) {
        let selection = Selection::new(filter, now, &jiff::tz::TimeZone::UTC).unwrap();
        let mut reader = Reader::new(false);
        let mut parts = Vec::new();
        for (index, (author, time, message)) in commits.iter().enumerate() {
            let this = id(index as u32);
            let parents = [id(index as u32 + 1)];
            reader.saw(author);
            if selection.takes(&this, author, *time, (*message).into()) {
                let subject = message.lines().next().unwrap_or_default().into();
                let marks = Marks::default();
                parts.extend(reader.take(
                    (0, this),
                    &parents,
                    (*author).into(),
                    *time,
                    subject,
                    marks,
                ));
            } else {
                reader.leave_out((0, this), &parents);
            }
        }
        parts.extend(reader.rest());
        let graph = parts.iter().all(|part| part.graph.is_some());
        let subjects = parts.iter().flat_map(|part| part.commits.iter());
        (
            subjects.map(|commit| commit.subject.to_string()).collect(),
            graph,
        )
    }

    /// GIT-6, G45: the commits of an author have the lines between them; the list of the filter has every author of the walk.
    #[test]
    fn git6_g45_the_commits_of_an_author_have_a_graph() {
        let filter = Filter {
            author: Some("Анна".into()),
            ..Filter::default()
        };
        let commits = [
            ("Анна", 0, "one"),
            ("Boris", 0, "two"),
            ("Анна", 0, "three"),
        ];
        assert_eq!(
            shown(&filter, 0, &commits),
            (vec!["one".into(), "three".into()], true)
        );
        let mut reader = Reader::new(false);
        for (name, _, _) in commits {
            reader.saw(name);
        }
        assert_eq!(reader.all_authors(), ["Boris", "Анна"]);
    }

    fn text(query: &str, regex: bool, match_case: bool) -> Filter {
        Filter {
            text: Some(TextFilter {
                query: query.into(),
                regex,
                match_case,
            }),
            ..Filter::default()
        }
    }

    /// UI-26: the text is looked for in the whole message, the body too, without case unless `Cc`; `.*` makes it a
    /// regular expression of the lines of the message; a wrong one says why. The graph is there (G45).
    #[test]
    fn ui26_the_text_is_in_the_subject_or_the_body() {
        let commits = [
            ("a", 0, "Исправить Вход\n\nThe body says LOGIN"),
            ("a", 0, "fix login"),
            ("a", 0, "Other\n\nnothing"),
        ];
        let subjects = |filter: &Filter| shown(filter, 0, &commits).0;
        assert_eq!(
            subjects(&text("login", false, false)),
            ["Исправить Вход", "fix login"]
        );
        assert_eq!(subjects(&text("login", false, true)), ["fix login"]);
        assert_eq!(subjects(&text("вход", false, false)), ["Исправить Вход"]);
        assert!(subjects(&text("вход", false, true)).is_empty());
        assert_eq!(
            subjects(&text("^the body", true, false)),
            ["Исправить Вход"]
        );
        assert!(subjects(&text("^the body", true, true)).is_empty());
        assert_eq!(
            subjects(&text("l.g", true, false)),
            ["Исправить Вход", "fix login"]
        );
        assert!(
            subjects(&text("l.g", false, false)).is_empty(),
            "a dot is a dot"
        );
        assert!(
            shown(&text("login", false, false), 0, &commits).1,
            "a graph"
        );
        let wrong = Selection::new(&text("(", true, false), 0, &jiff::tz::TimeZone::UTC);
        assert!(wrong.is_err_and(|reason| reason.contains("unclosed")));
    }

    /// UI-26: four hexadecimal digits or more are the start of an id too, in any case; fewer, or other letters, are
    /// text only.
    #[test]
    fn ui26_the_start_of_a_hash_finds_its_commit() {
        let filter = text("0000000", false, false);
        let selection = Selection::new(&filter, 0, &jiff::tz::TimeZone::UTC).unwrap();
        // `id(1)` is 00000001…
        assert!(selection.takes(&id(1), "a", 0, "nothing".into()));
        let upper =
            Selection::new(&text("00000001", false, false), 0, &jiff::tz::TimeZone::UTC).unwrap();
        assert!(upper.takes(&id(1), "a", 0, "nothing".into()));
        assert!(!upper.takes(&id(2), "a", 0, "nothing".into()));
        assert_eq!(
            text("ABCD", false, false)
                .text
                .unwrap()
                .hash_prefix()
                .as_deref(),
            Some("abcd")
        );
        assert_eq!(text("abc", false, false).text.unwrap().hash_prefix(), None);
        assert_eq!(text("abcg", false, false).text.unwrap().hash_prefix(), None);
        let short =
            Selection::new(&text("000", false, false), 0, &jiff::tz::TimeZone::UTC).unwrap();
        assert!(!short.takes(&id(1), "a", 0, "nothing".into()));
    }

    /// UI-26: the last days count back from the time of the reading; a span of days is from the start of its first
    /// day to the end of its last one; the filters add up.
    #[test]
    fn ui26_the_date_and_the_filters_add_up() {
        let day = 24 * 60 * 60;
        let now = 100 * day;
        let commits = [
            ("Анна", now - 60, "an hour ago"),
            ("Boris", now - 2 * day, "two days ago"),
            ("Анна", now - 10 * day, "ten days ago"),
            ("Анна", now - 40 * day, "forty days ago"),
        ];
        let date = |date| Filter {
            date: Some(date),
            ..Filter::default()
        };
        let subjects = |filter: &Filter| shown(filter, now, &commits).0;
        assert_eq!(subjects(&date(DateFilter::Last24Hours)), ["an hour ago"]);
        assert_eq!(
            subjects(&date(DateFilter::Last7Days)),
            ["an hour ago", "two days ago"]
        );
        assert_eq!(subjects(&date(DateFilter::Last30Days)).len(), 3);
        let both = Filter {
            author: Some("Анна".into()),
            date: Some(DateFilter::Last30Days),
            text: text("ago", false, false).text,
            ..Filter::default()
        };
        assert_eq!(subjects(&both), ["an hour ago", "ten days ago"]);
        let both = Filter {
            text: text("days", false, false).text,
            ..both
        };
        assert_eq!(subjects(&both), ["ten days ago"]);
    }
}

//! The commits of the log, read with `gix` on a thread of the plugin (GIT-6, AR-4).
//!
//! The order is the one of `git log --topo-order`: `gix` gives it itself (`Sorting::TopoOrder`, the probe of
//! step 1 compared them row by row on 50 thousand commits), so `bek.rs` of the donor is not taken (question 1
//! of docs/decisions/0050). With a commit-graph the first thousand rows come in under a millisecond; without
//! one `gix` walks the whole history before the first row. The rows go to the view by parts, the first one
//! small, so that the list shows at once; the reader looks at the flag of the reading between commits and
//! stops when nobody waits for it.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use gix::bstr::ByteSlice as _;

use super::{
    Commit, Fed, Feed, Filter, Label, LabelKind, ObjectId, Part, References, graph::Layout,
};
use crate::repository::{Read, ReadError};

/// The rows of the first part: what fills the window at once.
pub const FIRST_PART: usize = 100;
/// The rows of every next part.
pub const PART: usize = 2_000;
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

/// Reads the log of `filter` into `feed` by parts until it ends or `stop` is set. Gives [`Fed::Start`] first.
pub fn read(
    mut repository: gix::Repository,
    filter: &Filter,
    zone: jiff::tz::TimeZone,
    feed: &Feed,
    stop: &AtomicBool,
) -> Read<Vec<String>> {
    let began = Instant::now();
    repository.object_cache_size_if_unset(OBJECT_CACHE);
    let refs = std::sync::Arc::new(refs(&repository)?);
    let tips = refs.tips(filter.branch.as_deref());
    feed.send(Fed::Start {
        refs: refs.clone(),
        tips: tips.clone(),
        zone,
    });
    let mut reader = Reader::new(filter);
    if !tips.is_empty() {
        let mailmap = repository.open_mailmap();
        let hidden = hidden(&repository, &refs, filter.branch.as_deref());
        let walk = repository
            .rev_walk(tips)
            .sorting(gix::revision::walk::Sorting::TopoOrder)
            .with_hidden(hidden)
            .all()
            .map_err(ReadError::of)?;
        for info in walk {
            if stop.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            let info = info.map_err(ReadError::of)?;
            let parents: Vec<ObjectId> = info.parent_ids().map(|id| id.detach()).collect();
            let commit = info.object().map_err(ReadError::of)?;
            let decoded = commit.decode().map_err(ReadError::of)?;
            let author = decoded.author().map_err(ReadError::of)?;
            let name = match mailmap.try_resolve_ref(author).and_then(|found| found.name) {
                Some(name) => name.to_str_lossy().into_owned(),
                None => author.name.trim().to_str_lossy().into_owned(),
            };
            let time = author.time().map_or(0, |time| time.seconds);
            let subject = gix::objs::commit::MessageRef::from_bytes(decoded.message).summary();
            let subject = subject.to_str_lossy().into_owned().into_boxed_str();
            if let Some(part) = reader.take(info.id, &parents, name, time, subject) {
                feed.send(Fed::Part(part));
            }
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
/// commits both have (UI-24, decision 46 of docs/plans/stage-6b.md). Nothing for any other filter.
fn hidden(repository: &gix::Repository, refs: &References, branch: Option<&str>) -> Vec<ObjectId> {
    let Some((one, other)) = branch.and_then(|branch| branch.split_once("...")) else {
        return Vec::new();
    };
    let (one, other) = (refs.tips(Some(one)), refs.tips(Some(other)));
    let (Some(one), Some(other)) = (one.first(), other.first()) else {
        return Vec::new();
    };
    let bases = repository.merge_bases_many(*one, &[*other]);
    bases.map_or_else(
        |_| Vec::new(),
        |bases| bases.into_iter().map(|base| base.detach()).collect(),
    )
}

/// Makes the rows and the parts of the commits as they come.
struct Reader {
    /// The commits of one author: a flat list without a graph.
    author: Option<String>,
    layout: Layout,
    /// The keys of the commits the layout knows and waits for: a commit is named by its key from the time a
    /// commit above it names it as a parent, until its own row; then nothing names it again.
    keys: HashMap<ObjectId, u32>,
    next_key: u32,
    /// The authors by name, the number of each in the order they came.
    authors: HashMap<String, u32>,
    new_authors: Vec<String>,
    rows: Vec<Commit>,
    size: usize,
}

impl Reader {
    fn new(filter: &Filter) -> Self {
        Self {
            author: filter.author.clone(),
            layout: Layout::default(),
            keys: HashMap::new(),
            next_key: 0,
            authors: HashMap::new(),
            new_authors: Vec::new(),
            rows: Vec::new(),
            size: FIRST_PART,
        }
    }

    fn key(&mut self, id: ObjectId) -> u32 {
        *self.keys.entry(id).or_insert_with(|| {
            self.next_key += 1;
            self.next_key
        })
    }

    /// Adds a commit; a part when it is full.
    fn take(
        &mut self,
        id: ObjectId,
        parents: &[ObjectId],
        name: String,
        time: i64,
        subject: Box<str>,
    ) -> Option<Part> {
        if self.author.as_ref().is_some_and(|wanted| *wanted != name) {
            return None;
        }
        if self.author.is_none() {
            let key = self.keys.remove(&id).unwrap_or_else(|| {
                self.next_key += 1;
                self.next_key
            });
            let parents: Vec<u32> = parents.iter().map(|parent| self.key(*parent)).collect();
            self.layout.push(key, &parents);
        }
        let count = self.authors.len() as u32;
        let author = *self.authors.entry(name).or_insert_with_key(|name| {
            self.new_authors.push(name.clone());
            count
        });
        self.rows.push(Commit {
            id,
            subject,
            author,
            time,
        });
        if self.rows.len() < self.size {
            return None;
        }
        self.size = PART;
        self.rest()
    }

    /// The rows not given yet.
    fn rest(&mut self) -> Option<Part> {
        if self.rows.is_empty() {
            return None;
        }
        Some(Part {
            commits: std::mem::take(&mut self.rows),
            graph: self.author.is_none().then(|| self.layout.take()),
            authors: std::mem::take(&mut self.new_authors),
        })
    }

    /// Every author that came, sorted by name, for the list of the filter.
    fn all_authors(&self) -> Vec<String> {
        let mut authors: Vec<String> = self.authors.keys().cloned().collect();
        authors.sort_by_key(|name| name.to_lowercase());
        authors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u32) -> ObjectId {
        let mut bytes = [0u8; 20];
        bytes[..4].copy_from_slice(&number.to_be_bytes());
        ObjectId::from_bytes_or_panic(&bytes)
    }

    /// GIT-6: the first part is small, the next ones big; every author is named once, in the part where it
    /// came first; the keys of the commits that the layout no longer waits for are forgotten.
    #[test]
    fn git6_the_rows_go_by_parts_with_their_graph() {
        let mut reader = Reader::new(&Filter::default());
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
            parts.extend(reader.take(this, &parents, author, index as i64, "s".into()));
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

    /// GIT-6: the commits of an author are a flat list.
    #[test]
    fn git6_the_commits_of_an_author_have_no_graph() {
        let filter = Filter {
            branch: None,
            author: Some("Анна".into()),
        };
        let mut reader = Reader::new(&filter);
        for (index, name) in ["Анна", "Boris", "Анна"].into_iter().enumerate() {
            let parents = [id(index as u32 + 1)];
            let this = id(index as u32);
            assert!(
                reader
                    .take(this, &parents, name.into(), 0, "s".into())
                    .is_none()
            );
        }
        let part = reader.rest().unwrap();
        assert_eq!(part.commits.len(), 2);
        assert!(part.graph.is_none());
        assert_eq!(part.authors, ["Анна"]);
    }
}

//! What git does not say of the entries of the stash (G41, GT-62, docs/decisions/0196): which of them came back into the
//! files already, and the ones that were dropped lately. A dropped entry is a commit that nothing names: it can come back
//! while git still has it. The store of the project keeps both.

use std::collections::BTreeSet;

use webcyclone_plugin_api::storage::Store;

use crate::{Git, stash::Entry};

const KEPT: &str = "shelf.kept";
const UNSHELVED: &str = "unshelved";
const DELETED: &str = "deleted";
/// Dropped entries are forgotten after a week, and the oldest of more than this.
const LATELY: i64 = 7 * 24 * 60 * 60;
const MOST: usize = 30;

/// An entry that was dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Deleted {
    pub(crate) entry: Entry,
    /// When it was dropped, in seconds since 1970-01-01 UTC.
    pub(crate) when: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) unshelved: BTreeSet<String>,
    /// The latest first.
    pub(crate) deleted: Vec<Deleted>,
}

impl Kept {
    fn parse(text: &str) -> Self {
        let mut kept = Self::default();
        for line in text.lines() {
            let mut parts = line.splitn(5, '\t');
            match (parts.next(), parts.next()) {
                (Some(UNSHELVED), Some(id)) => {
                    kept.unshelved.insert(id.to_owned());
                }
                (Some(DELETED), Some(when)) => {
                    let (Ok(when), Some(Ok(time)), Some(id), Some(message)) = (
                        when.parse(),
                        parts.next().map(str::parse),
                        parts.next(),
                        parts.next(),
                    ) else {
                        continue;
                    };
                    let entry = Entry {
                        id: id.to_owned(),
                        message: message.to_owned(),
                        time,
                    };
                    kept.deleted.push(Deleted { entry, when });
                }
                _ => {}
            }
        }
        kept
    }

    fn written(&self) -> Option<String> {
        let unshelved = self.unshelved.iter().map(|id| format!("{UNSHELVED}\t{id}"));
        let deleted = self.deleted.iter().map(|deleted| {
            let Entry { id, message, time } = &deleted.entry;
            format!("{DELETED}\t{}\t{time}\t{id}\t{message}", deleted.when)
        });
        let lines: Vec<String> = unshelved.chain(deleted).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub(crate) fn delete(&mut self, entry: Entry, now: i64) {
        self.unshelved.remove(&entry.id);
        self.restore(&entry.id);
        self.deleted.insert(0, Deleted { entry, when: now });
        self.deleted.truncate(MOST);
    }

    pub(crate) fn restore(&mut self, id: &str) {
        self.deleted.retain(|deleted| deleted.entry.id != id);
    }

    fn forget_the_old(&mut self, now: i64) {
        self.deleted.retain(|deleted| now - deleted.when < LATELY);
    }
}

pub(crate) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

impl Git {
    pub(crate) fn shelf_kept(&self) -> Kept {
        let text = self.host.storage.get(Store::Project, KEPT.into());
        let mut kept = Kept::parse(&text.ok().flatten().unwrap_or_default());
        kept.forget_the_old(now());
        kept
    }

    /// Changes what is kept. A store that cannot keep it leaves the entries without their marks.
    pub(crate) fn keep(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = self.shelf_kept();
        change(&mut kept);
        let storage = &self.host.storage;
        let _ = storage.set(Store::Project, KEPT.into(), kept.written());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Entry {
        Entry {
            id: id.into(),
            message: format!("On main: {id}\twith a tab"),
            time: 5,
        }
    }

    /// GT-62: what is kept comes back from its text; a dropped entry is there once, the latest first, and goes after a week.
    #[test]
    fn g41_gt62_the_marks_of_the_entries() {
        let mut kept = Kept::default();
        assert_eq!(kept.written(), None);
        kept.unshelved.extend(["a".to_owned(), "b".to_owned()]);
        kept.delete(entry("a"), 10);
        kept.delete(entry("c"), 20);
        kept.delete(entry("a"), 30);
        assert_eq!(kept.unshelved, BTreeSet::from(["b".to_owned()]));
        let ids = |kept: &Kept| -> Vec<String> {
            let ids = kept.deleted.iter().map(|deleted| deleted.entry.id.clone());
            ids.collect()
        };
        assert_eq!(ids(&kept), ["a", "c"]);
        assert_eq!(Kept::parse(&kept.written().unwrap()), kept);
        assert_eq!(
            Kept::parse("deleted\tx\t1\ta\tb\nother\nunshelved"),
            Kept::default()
        );
        kept.forget_the_old(20 + LATELY);
        assert_eq!(ids(&kept), ["a"]);
        kept.restore("a");
        assert!(kept.deleted.is_empty());
        for number in 0..MOST + 5 {
            kept.delete(entry(&number.to_string()), 40);
        }
        assert_eq!(kept.deleted.len(), MOST);
        assert_eq!(kept.deleted[0].entry.id, (MOST + 4).to_string());
    }
}

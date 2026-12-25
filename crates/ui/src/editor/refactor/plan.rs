//! What a refactoring changes (docs/decisions/0187): the places of the files with what stands there after it. It is made
//! first and shown in the window Find when the person asks for the preview, then done in one step for all the files; a
//! file whose text is another one since stops it before anything is written.

use std::{ops::Range, sync::Arc};

use webcyclone_core::{
    api::{
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        positions::Lines,
        text::TextEdit,
    },
    documents::{DiskChange, DocumentService, disk},
};

/// Where a change comes from: the groups of the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// The code says so.
    Code,
    /// A member with the name, whose type the server does not know (N46).
    Dynamic,
    /// A comment or a string has the same words.
    Mentions,
    /// Another file that is no script has the word (N46).
    Texts,
}

/// A place of a text and what stands there after the refactoring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub new: String,
    pub group: Group,
    /// The person took it out in the preview.
    pub is_left_out: bool,
}

impl Change {
    pub fn code(range: Range<usize>, new: impl Into<String>) -> Self {
        Self {
            range,
            new: new.into(),
            group: Group::Code,
            is_left_out: false,
        }
    }
}

/// A file with the changes of its text, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub name: String,
    /// The text the places are in.
    pub text: Arc<str>,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub documents: Vec<Document>,
    /// The ones of them that are not there yet: their files are made first (N19).
    pub creates: Vec<String>,
}

impl Plan {
    /// Adds a file, when something changes in it: the places in their order, without the ones that lie over another.
    pub fn add(&mut self, name: String, text: Arc<str>, changes: Vec<Change>) {
        let changes = apart(changes);
        if !changes.is_empty() {
            self.documents.push(Document {
                name,
                text,
                changes,
            });
        }
    }

    /// Adds the changes of another plan about the same texts.
    pub fn join(&mut self, other: Self) {
        self.creates.extend(other.creates);
        for document in other.documents {
            let mut own = self.documents.iter_mut();
            let own = own.find(|own| own.name == document.name && own.text == document.text);
            match own {
                Some(own) => {
                    let mut changes = std::mem::take(&mut own.changes);
                    changes.extend(document.changes);
                    own.changes = apart(changes);
                }
                None => self.documents.push(document),
            }
        }
    }

    /// Whether the code alone changes.
    pub fn is_only_code(&self) -> bool {
        let mut changes = self.documents.iter().flat_map(|document| &document.changes);
        changes.all(|change| change.group == Group::Code)
    }

    /// The files to make: not the ones whose places the person left out.
    pub fn made(&self) -> Vec<String> {
        let documents = self.documents.iter().filter(|document| {
            let is_new = self.creates.contains(&document.name);
            is_new && document.changes.iter().any(|change| !change.is_left_out)
        });
        documents.map(|document| document.name.clone()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }

    /// How many places it changes, in how many files: without what the person left out.
    pub fn count(&self) -> (usize, usize) {
        let counts = self.documents.iter().map(|document| {
            let changes = document.changes.iter();
            changes.filter(|change| !change.is_left_out).count()
        });
        let counts = counts.filter(|count| *count > 0);
        counts.fold((0, 0), |(places, files), count| (places + count, files + 1))
    }
}

/// The changes in the order of the text, without the ones that lie over another.
fn apart(mut changes: Vec<Change>) -> Vec<Change> {
    changes.sort_by_key(|change| (change.range.start, change.group, change.range.end));
    let mut end = 0;
    changes.retain(|change| {
        let is_apart = change.range.start >= end;
        if is_apart {
            end = change.range.end;
        }
        is_apart
    });
    changes
}

/// What was done: for the undo of the files that are not open.
#[derive(Debug, Default)]
pub struct Done {
    pub on_disk: Vec<DiskChange>,
    /// How many open documents have it.
    pub in_editors: usize,
}

/// The error about a text that changed meanwhile.
pub fn stale(name: &str) -> ApiError {
    ApiError {
        code: "documents.stale".into(),
        place: format!("document {name}"),
        message: "the text is another one than the refactoring looked at".into(),
        expected: "a text that nobody changes until the refactoring is done".into(),
        fix: "run the refactoring again".into(),
        source: None,
    }
}

/// Whether the texts are the ones the plan was made for: asked before a file is made for it.
pub async fn is_current(documents: &DocumentService, plan: &Plan) -> Result<(), ApiError> {
    let there = plan.documents.iter();
    for document in there.filter(|document| !plan.creates.contains(&document.name)) {
        if *documents.read(document.name.clone()).await? != *document.text {
            return Err(stale(&document.name));
        }
    }
    Ok(())
}

/// Does the changes that are not left out, in all the files or in none. `now` says the name a file has now: it may have
/// moved since the plan was made.
pub async fn apply(
    documents: &DocumentService,
    file_of: impl Fn(&str) -> Result<std::path::PathBuf, ApiError>,
    plan: &Plan,
    now: impl Fn(&str) -> String,
) -> Result<Done, ApiError> {
    let mut done = Done::default();
    let mut edits = Vec::new();
    for document in &plan.documents {
        let changes = document.changes.iter();
        let changes: Vec<&Change> = changes.filter(|change| !change.is_left_out).collect();
        if changes.is_empty() {
            continue;
        }
        let name = now(&document.name);
        let open = documents.text(name.clone());
        let version = open.as_ref().map(|open| open.version);
        let text = match open {
            Some(open) => open.text,
            None => documents.read(name.clone()).await?,
        };
        if *text != *document.text {
            return Err(stale(&name));
        }
        match version {
            Some(_) => done.in_editors += 1,
            None => {
                let file = file_of(&name)?;
                let (before, _) = disk::read_bytes(&file, &name)?;
                done.on_disk.push(DiskChange {
                    path: name.clone(),
                    file,
                    before,
                    after: Vec::new(),
                });
            }
        }
        let lines = Lines::new(&text);
        let edited = changes.into_iter().map(|change| TextEdit {
            range: lines.range(&text, change.range.clone()),
            new_text: change.new.clone(),
        });
        edits.push(DocumentEdits {
            path: name,
            version,
            edits: edited.collect(),
        });
    }
    if edits.is_empty() {
        return Ok(done);
    }
    documents.apply(edits).await?;
    for change in &mut done.on_disk {
        // What the change left is what the undo looks for before it writes.
        (change.after, _) = disk::read_bytes(&change.file, &change.path)?;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n17_a_plan_keeps_the_changes_in_order_and_apart() {
        let mut plan = Plan::default();
        let mention = Change {
            group: Group::Mentions,
            ..Change::code(2..6, "b")
        };
        let changes = vec![
            Change::code(8..9, "c"),
            mention.clone(),
            Change::code(2..4, "a"),
        ];
        plan.add("a.ts".into(), "0123456789".into(), changes);
        plan.add("b.ts".into(), "".into(), Vec::new());
        assert_eq!(plan.documents.len(), 1);
        let changes = &plan.documents[0].changes;
        assert_eq!(*changes, [Change::code(2..4, "a"), Change::code(8..9, "c")]);
        assert_eq!(plan.count(), (2, 1));
        for change in &mut plan.documents[0].changes {
            change.is_left_out = true;
        }
        assert_eq!(plan.count(), (0, 0));
    }

    #[test]
    fn n19_a_file_is_made_when_something_goes_into_it() {
        let mut plan = Plan::default();
        plan.add("a.ts".into(), "a".into(), vec![Change::code(0..1, "")]);
        let mut other = Plan::default();
        other.add("b.ts".into(), "".into(), vec![Change::code(0..0, "a")]);
        other.creates.push("b.ts".into());
        plan.join(other);
        assert_eq!(plan.made(), ["b.ts"]);
        plan.documents[1].changes[0].is_left_out = true;
        assert_eq!(plan.made(), Vec::<String>::new());
    }
}

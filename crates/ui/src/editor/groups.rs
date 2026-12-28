//! The undo of a change of several files (RS-13, PL-7, docs/decisions/0174): Rename and the fixes of the servers change
//! many files at once (`documents.apply`), and Undo in one of them takes the change back in the others, as in
//! `gpui-final`. The open ones go back in their tabs, as an edit of their own; the ones that were changed on the disk are
//! written back there, on a thread of the core.
//!
//! Nothing that was done since is lost: a file goes back only while it has the text the change left — the one of the disk
//! is compared right before it is replaced —, and the person is told about the rest. Redo makes the change again in the
//! one document it is pressed in: the group is gone.
//!
//! Undo in the window Project takes back what was done with the files last (N17, U34, docs/decisions/0187, 0189): moves
//! them back, makes again what was deleted, and asks whether to delete what was made.

use std::{path::Path, sync::Arc};

use async_channel::Receiver;
use rune::KeyEvent;
use webcyclone_core::{
    api::{
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
    },
    documents::{DiskChange, disk},
    for_agent, is_for_agent,
};

use super::{
    Editor, News,
    files::{self, deleted::Deleted},
    follow_the_front,
    language::tools,
    requests::ByteEdits,
    tab,
};
use crate::find_in_files::{
    replace,
    rewrite::{self, Back, Files},
};

/// How many changes of several files can be taken back as one.
const KEPT: usize = 16;
/// How much memory what was deleted may take.
const MOST_BYTES: usize = 64 * 1024 * 1024;

/// The changes of several files that Undo in one of them takes back in all.
#[derive(Default)]
pub(super) struct Groups {
    kept: Vec<Group>,
    /// The last change, when it was of one file only: a file that moves with it makes it a change of several (N17).
    single: Option<Group>,
    /// Closed when the last undo is over: the next one compares the files after they are written.
    writing: Option<Receiver<()>>,
    /// Every move that has not ended keeps one of it: an undo would take back the part that is told already (U34).
    moving: Arc<()>,
    /// What an undo asked to delete: its deletion is not undone in its turn, or the keys would go back and forth.
    unmaking: Vec<String>,
}

#[derive(Default)]
struct Group {
    members: Vec<Member>,
    on_disk: Vec<DiskChange>,
    /// The file or the directory that moved with it, from and to.
    moved: Option<(String, String)>,
    /// What went to the Trash (U34).
    deleted: Vec<Deleted>,
    /// The files and the directories that were made together.
    made: Vec<String>,
    /// It is taken back together with the one before: several files that moved at once.
    joins: bool,
    /// Every file of a change of too many to keep their texts (N58): they go back by their hashes, and the members only say
    /// whose undo it is.
    by_hash: Option<Arc<Vec<Back>>>,
}

impl Group {
    /// Whether Undo in the window Project is about it.
    fn is_of_the_files(&self) -> bool {
        self.moved.is_some() || !self.deleted.is_empty() || !self.made.is_empty()
    }
}

/// An open document of a change.
pub(super) struct Member {
    /// The ids of tabs are never used again.
    pub(super) tab: u64,
    pub(super) name: String,
    pub(super) before: Arc<str>,
    pub(super) after: Arc<str>,
    /// The edits of the text after that make the text before ([`back`]).
    pub(super) back: ByteEdits,
}

impl Groups {
    /// Keeps a change that was made. One of a single file is the undo of its field alone.
    pub(super) fn keep(&mut self, mut members: Vec<Member>, on_disk: Vec<DiskChange>) {
        // A document that the edits left as it was has nothing to undo.
        members.retain(|member| member.before != member.after);
        let group = Group {
            members,
            on_disk,
            ..Group::default()
        };
        if group.members.len() + group.on_disk.len() < 2 {
            self.single = Some(group);
            return;
        }
        self.single = None;
        self.push(group);
    }

    /// Keeps a change of many files; `members` are the ones with a tab.
    pub(super) fn keep_made(&mut self, members: Vec<Member>, made: Arc<Vec<Back>>) {
        self.single = None;
        self.push(Group {
            members,
            by_hash: Some(made),
            ..Group::default()
        });
    }

    fn push(&mut self, group: Group) {
        self.kept.push(group);
        let steps = self.kept.iter().filter(|group| !group.joins).count();
        if steps > KEPT {
            self.kept.remove(0);
            let joined = self.kept.iter().take_while(|group| group.joins).count();
            self.kept.drain(..joined);
        }
    }

    /// The question of the undo was answered otherwise.
    pub(super) fn keeps_what_was_made(&mut self) {
        self.unmaking.clear();
    }

    /// Files and directories went to the Trash with one question.
    pub(super) fn deleted(&mut self, all: Vec<Deleted>) {
        let unmaking = std::mem::take(&mut self.unmaking);
        // Also when there are none.
        if all.iter().all(|it| unmaking.contains(&it.name)) {
            return;
        }
        self.push(Group {
            deleted: all,
            ..Group::default()
        });
        // The older ones give way.
        let mut size = 0;
        let deleted = self.kept.iter_mut().rev();
        for deleted in deleted.flat_map(|group| &mut group.deleted) {
            size += deleted.size();
            if size > MOST_BYTES {
                deleted.forget();
            }
        }
    }

    /// Files and directories were made, or copied, together.
    pub(super) fn made(&mut self, names: Vec<String>) {
        self.push(Group {
            made: names,
            ..Group::default()
        });
    }

    /// Files begin to move: until what this gives is dropped nothing that was done with files is taken back.
    pub(super) fn moving(&self) -> Arc<()> {
        self.moving.clone()
    }

    /// A file or a directory moved, and the names of it were changed right before (N17): one undo takes both back.
    pub(super) fn moved(
        &mut self,
        from: &str,
        to: &str,
        on_disk: Vec<DiskChange>,
        in_editors: usize,
        joins: bool,
    ) {
        let last = match in_editors {
            // The documents that are not open are changed without the editors.
            0 => None,
            _ => self.single.take().or_else(|| self.kept.pop()),
        };
        let group = last.unwrap_or_else(|| Group {
            on_disk,
            ..Group::default()
        });
        self.push(Group {
            moved: Some((from.to_owned(), to.to_owned())),
            joins,
            ..group
        });
    }

    /// What was done with the files last, the end of it first, when nothing was refactored since; with `of`, only a move of
    /// this document.
    fn take_the_files(&mut self, of: Option<&str>) -> Vec<Group> {
        if Arc::strong_count(&self.moving) > 1 {
            return Vec::new();
        }
        let is_it = self.kept.last().is_some_and(|last| match of {
            None => last.is_of_the_files(),
            Some(name) => {
                let moved = last.moved.as_ref();
                moved.is_some_and(|(_, to)| files::tabs::is_in(name, to))
            }
        });
        let mut taken = Vec::new();
        let mut goes_on = is_it;
        while goes_on && let Some(group) = self.kept.pop() {
            goes_on = group.joins;
            taken.push(group);
        }
        taken
    }

    /// The document of the tab `from` is the one of the tab `to` now (E26).
    pub(super) fn renumber(&mut self, from: u64, to: u64) {
        let groups = self.kept.iter_mut();
        for member in groups.flat_map(|group| &mut group.members) {
            if member.tab == from {
                member.tab = to;
            }
        }
    }

    /// Whether the files of the last undo are written and the person was told of the ones that are not.
    #[cfg(test)]
    pub(super) fn are_written(&self) -> bool {
        self.writing.as_ref().is_none_or(Receiver::is_closed)
    }

    /// Whether an undo would take back what was done with a file: the window hears of it after the disk has it.
    #[cfg(test)]
    pub(super) fn has_files(&self) -> bool {
        self.kept.last().is_some_and(Group::is_of_the_files)
    }

    /// The change that an undo which made `now` of `was` in a tab took back.
    fn take(&mut self, tab: u64, was: &str, now: &str) -> Option<Group> {
        let is_it =
            |member: &Member| member.tab == tab && *member.after == *was && *member.before == *now;
        let mut kept = self.kept.iter();
        let found = kept.rposition(|group| group.members.iter().any(is_it))?;
        Some(self.kept.remove(found))
    }
}

/// The person pressed Undo in the field of a tab, or ran the command: when it took back a change of several files, the
/// others go back too.
pub(super) fn undone(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tabs.iter().find(|tab| tab.id == id) else {
        return;
    };
    let has_undone = *tab.snapshot != *tab.edit.text;
    let name = tab.name.clone();
    let group = editor.groups.take(id, &tab.snapshot, &tab.edit.text);
    let groups = match group {
        Some(group) => vec![group],
        // Nothing of the text is left to undo: the file goes back to where it was.
        None if !has_undone => editor.groups.take_the_files(Some(&name)),
        None => Vec::new(),
    };
    // Every undo is a version of its own, also when the next one comes in the same frame.
    follow_the_front(editor);
    for group in groups {
        take_back(editor, id, group);
    }
}

/// Undo in the window Project (N17, U34): what was done with the files last, if it was the last refactoring.
pub(super) fn undo_of_the_files(editor: &mut Editor) {
    // The person still answers the question of the step before.
    if !editor.deleting.is_empty() {
        return;
    }
    for group in editor.groups.take_the_files(None) {
        if !group.made.is_empty() {
            ask_to_unmake(editor, &group.made);
        }
        // No tab has this number.
        take_back(editor, 0, group);
    }
}

/// The question of Delete about what was made: the person may have worked in it since. What is gone is not asked about.
fn ask_to_unmake(editor: &mut Editor, names: &[String]) {
    let Some(link) = &editor.link else {
        return;
    };
    let found = names.iter().filter_map(|name| {
        let file = link.paths.resolve(name).ok()?;
        Some(files::Found {
            name: name.clone(),
            is_directory: file.symlink_metadata().ok()?.is_dir(),
            file,
        })
    });
    editor.deleting = found.collect();
    editor.groups.unmaking = names.to_vec();
}

/// The key of Undo in the text of a file that moved last (N17): the field takes the key also when it has nothing to undo
/// and says nothing then, so the undo is made here. Whether the key was taken.
pub(super) fn undo_key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let is_undo = event.edit_command() == Some('z') && !event.mods.shift;
    let Some(tab) = editor.front().filter(|_| is_undo) else {
        return false;
    };
    let id = tab.id;
    let last = editor.groups.kept.last();
    let moved = last.and_then(|group| group.moved.as_ref());
    if !moved.is_some_and(|(_, to)| files::tabs::is_in(&tab.name, to)) {
        return false;
    }
    if let Some(tab) = editor.tab_mut(id) {
        tab.edit.undo();
    }
    editor.touched();
    undone(editor, id);
    true
}

fn take_back(editor: &mut Editor, undone: u64, group: Group) {
    let Some(link) = &editor.link else {
        return;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let (calls, messages) = (link.calls.clone(), link.messages.clone());
    let runtime = link.runtime.clone();
    let (paths, send) = (link.paths.clone(), link.send.clone());
    let (moved, deleted) = (group.moved, group.deleted);
    if let Some(made) = group.by_hash {
        let Some(services) = tools::services(editor) else {
            return;
        };
        let documents = services.shared.documents.clone();
        runtime.spawn(Box::pin(async move {
            // The one of the undo has its text again already.
            let error = match rewrite::take_back(Files { documents, paths }, made).await {
                Ok(left) if left.is_empty() => return,
                Ok(left) => replace::incomplete("a change of several files", &left),
                Err(error) => error,
            };
            messages.command_failed(error);
        }));
        return;
    }
    let mut left = Vec::new();
    for member in group.members {
        if member.tab == undone {
            continue;
        }
        let Some(tab) = editor.tab_mut(member.tab) else {
            left.push(member.name);
            continue;
        };
        if *tab.edit.text != *member.after {
            left.push(tab.name.clone());
            continue;
        }
        tab::apply(&mut tab.edit, &member.back);
        if let Some(event) = tab.follow(&store) {
            told.document_event(&tab.language, event);
        }
    }
    // One that was opened since and has changes of the person: they are of the text the change left.
    let (changed, on_disk): (Vec<_>, Vec<_>) = group.on_disk.into_iter().partition(|change| {
        let tab = editor.named(&change.path);
        tab.is_some_and(tab::Tab::is_modified)
    });
    left.extend(changed.into_iter().map(|change| change.path));

    let by_agent = is_for_agent();
    let before = editor.groups.writing.take();
    let (done, writing) = async_channel::bounded::<()>(1);
    editor.groups.writing = Some(writing);
    runtime.spawn(Box::pin(async move {
        if let Some(before) = before {
            // It is never sent to: this is the end of the writes of the undo before.
            let _ = before.recv().await;
        }
        let Written { back, unwritten } = write_back(on_disk, &mut left);
        if !back.is_empty() {
            let event = ProjectEvent::FilesChanged(back);
            match by_agent {
                true => for_agent(|| calls.project_event(event)),
                false => calls.project_event(event),
            }
        }
        if !left.is_empty() || !unwritten.is_empty() {
            messages.command_failed(incomplete(&left, &unwritten));
        }
        // The names first: they were written while the file was there.
        if let Some((from, to)) = moved {
            match files::move_back(&paths, &calls, &to, &from).await {
                Ok(()) => {
                    let _ = send.try_send(News::MovedBack { from: to, to: from });
                }
                Err(error) => messages.command_failed(error),
            }
        }
        for deleted in deleted.into_iter().rev() {
            if let Err(error) = deleted.put_back(&paths, &calls).await {
                messages.command_failed(error);
            }
        }
        drop(done);
    }));
}

/// What became of the files of the disk: the ones that have their text again, and why the disk refused the others.
struct Written {
    back: Vec<FileChange>,
    unwritten: Vec<String>,
}

/// Writes the text before the change into the files that still have the one it left; the others go to `left`.
fn write_back(on_disk: Vec<DiskChange>, left: &mut Vec<String>) -> Written {
    let mut written = Written {
        back: Vec::new(),
        unwritten: Vec::new(),
    };
    for change in on_disk {
        // Looked at right before the file is replaced.
        let is_untouched = |file: &Path| disk::has_bytes(file, &change.path, &change.after);
        match disk::write_if(&change.file, &change.before, &change.path, is_untouched) {
            Ok(Ok(_)) => written.back.push(FileChange {
                path: change.path,
                kind: ChangeKind::Changed,
            }),
            Ok(Err(disk::NotThose)) => left.push(change.path),
            Err(error) => {
                let why = format!("{} ({})", change.path, error.message);
                written.unwritten.push(why);
            }
        }
    }
    written
}

/// Which files keep the change, and why.
fn incomplete(left: &[String], unwritten: &[String]) -> ApiError {
    let mut why = Vec::new();
    if !left.is_empty() {
        let files = left.join(", ");
        why.push(format!(
            "these files were changed or closed after it and keep it: {files}"
        ));
    }
    if !unwritten.is_empty() {
        let files = unwritten.join(", ");
        why.push(format!("these files could not be written: {files}"));
    }
    ApiError {
        code: "editor.undo-incomplete".into(),
        place: "undo of a change of several files".into(),
        message: why.join("; "),
        expected: "files whose text is the one the change left".into(),
        fix: "take the change back in them by hand".into(),
        source: None,
    }
}

/// The edits that take back `edits` of `before`: ranges of the text after them.
pub(super) fn back(before: &str, edits: &ByteEdits) -> ByteEdits {
    let mut sorted: Vec<_> = edits.iter().collect();
    sorted.sort_by_key(|(range, _)| (range.start, range.end));
    let mut shift = 0isize;
    let mut back = Vec::with_capacity(edits.len());
    for (range, new) in sorted {
        let start = range.start.saturating_add_signed(shift);
        back.push((start..start + new.len(), before[range.clone()].to_owned()));
        shift += new.len() as isize - range.len() as isize;
    }
    back
}

#[cfg(test)]
mod tests {
    use rune::TextEdit;

    use super::*;

    /// RS-13: the latest changes are kept, and of two that made the same of a document the undo is of the later one.
    #[test]
    fn rs13_the_latest_changes_are_kept() {
        let mut groups = Groups::default();
        let mut keep = |before: &str, file: &str| {
            let member = Member {
                tab: 1,
                name: "a.ts".into(),
                before: before.into(),
                after: "after".into(),
                back: Vec::new(),
            };
            let on_disk = DiskChange {
                path: file.into(),
                file: file.into(),
                before: Vec::new(),
                after: Vec::new(),
            };
            groups.keep(vec![member], vec![on_disk]);
        };
        // One more than are kept.
        for number in 0..=16 {
            keep(&number.to_string(), "b.ts");
        }
        keep("16", "c.ts");
        let mut taken = |before: &str| {
            let group = groups.take(1, "after", before)?;
            Some(group.on_disk[0].path.clone())
        };
        assert_eq!(taken("1"), None, "the oldest ones are gone");
        assert_eq!(taken("2").as_deref(), Some("b.ts"));
        assert_eq!(taken("16").as_deref(), Some("c.ts"));
        assert_eq!(taken("16").as_deref(), Some("b.ts"));
        assert_eq!(taken("16"), None);
    }

    /// U34: what several files did together is one step; the oldest steps go whole; an undo that deletes is no step.
    #[test]
    fn u34_the_files_that_moved_together_are_one_step() {
        let moved = |groups: &mut Groups, name: &str, joins| {
            groups.moved(name, &format!("to/{name}"), Vec::new(), 0, joins);
        };
        let taken = |groups: &mut Groups| {
            let groups = groups.take_the_files(None).into_iter();
            let names = groups.map(|group| group.moved.map_or_else(String::new, |(from, _)| from));
            names.collect::<Vec<_>>()
        };
        let mut groups = Groups::default();
        moved(&mut groups, "a", false);
        moved(&mut groups, "b", true);
        moved(&mut groups, "c", true);
        moved(&mut groups, "d", false);
        assert!(groups.take_the_files(Some("to/c")).is_empty(), "not last");
        assert_eq!(taken(&mut groups), ["d"]);
        assert_eq!(taken(&mut groups), ["c", "b", "a"]);
        assert!(taken(&mut groups).is_empty());

        // The second one is on its way: the undo waits for both.
        let moving = groups.moving();
        moved(&mut groups, "a", false);
        assert!(taken(&mut groups).is_empty());
        moved(&mut groups, "b", true);
        drop(moving);
        assert_eq!(taken(&mut groups), ["b", "a"]);

        moved(&mut groups, "a", false);
        moved(&mut groups, "b", true);
        for _ in 0..KEPT {
            moved(&mut groups, "x", false);
        }
        assert_eq!(groups.kept.len(), KEPT, "a and b went together");

        let deleted = |name: &str| {
            vec![Deleted {
                name: name.into(),
                kept: None,
            }]
        };
        let steps = |groups: &Groups| {
            groups
                .kept
                .iter()
                .filter(|it| !it.deleted.is_empty())
                .count()
        };
        groups.unmaking = vec!["new.ts".into()];
        groups.deleted(deleted("new.ts"));
        assert_eq!(steps(&groups), 0);
        groups.deleted(deleted("new.ts"));
        assert_eq!(steps(&groups), 1, "the person deleted it");
        groups.deleted(Vec::new());
        assert_eq!(steps(&groups), 1, "nothing went");
    }

    /// RS-13, PL-7: the edits that take a change back make the text before it, also when insertions and a replacement
    /// start at one place and when an edit deletes.
    #[test]
    fn rs13_pl7_the_edits_that_take_a_change_back_make_the_text_before_it() {
        let before = "let 👋 = user; user();\nuser";
        let first = before.find("user").unwrap();
        let second = before[first + 4..].find("user").unwrap() + first + 4;
        let last = before.rfind("user").unwrap();
        let edits = vec![
            (last..last + 4, "клиент".to_owned()),
            (first..first + 4, "client".to_owned()),
            (second..second, "/* a */".to_owned()),
            (second..second + 4, "client".to_owned()),
            (second..second, "/* b */".to_owned()),
            (second + 4..second + 6, String::new()),
            (second + 6..second + 7, "!".to_owned()),
        ];
        let mut field = TextEdit::new(before);
        tab::apply(&mut field, &edits);
        assert_eq!(field.text, "let 👋 = client; /* a *//* b */client!\nклиент");
        tab::apply(&mut field, &back(before, &edits));
        assert_eq!(field.text, before);
    }
}

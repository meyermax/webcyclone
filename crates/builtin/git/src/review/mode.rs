//! Review Mode (G52, GT-186, docs/decisions/0200): the branch of a merge request is checked out, and its files in the editor
//! have what it changes and what is said about it. The marks at the margin and Previous Version compare with the commit where
//! the branch left the target, not with HEAD; a conversation that is not resolved is a note at its line, as a language server
//! gives one, so the editor, F2 and the window Problems have it without knowing of merge requests.
//!
//! Add a Review Comment opens the difference of the file with the field under the line of the caret, where the other
//! conversations are ([`crate::views::diff::talk`]). The mode ends with the branch.
//!
//! An agent of the control API does not get these notes: what other people write there is for the person
//! (`crates/app/src/control/diagnostics.rs`).

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::{Argument, Command},
    diagnostics::{Diagnostic, Severity},
    errors::ApiError,
    languages::LanguageProvider,
    manifest::Contribution,
    notifications::Notification,
    text::{Position, Range},
};

use super::{
    ReviewState,
    detail::{Conversation, Revisions},
    either,
    lines::{Chosen, Talk},
    model::prefix,
    server::Trouble,
};
use crate::{
    Git,
    diff::{Content, DiffKey, Difference, Revision, Sides, commands::OPEN_FILE},
    operations::Told,
};

/// Turns the mode on for the merge request of the current branch, or off.
pub const MODE: &str = "git.review-mode";
/// Begins a conversation at the line of the caret.
pub const COMMENT_HERE: &str = "git.review-comment-here";
/// Go to the conversation after the caret, or before it, in the file and then in the others.
pub const NEXT_COMMENT: &str = "git.review-next-comment";
pub const PREVIOUS_COMMENT: &str = "git.review-previous-comment";
/// Whose the notes are.
pub const PROVIDER: &str = "git.review-comments";
/// Reads the review for the mode, or places its notes anew.
pub(crate) const TASK: &str = "git.read-for-the-mode";

const NO_REVIEW: &str = "git.branch-without-review";
const IS_ON: &str = "git.review-mode-is-on";
const NOT_READ: &str = "git.review-not-read";
const NO_COMMENTS: &str = "git.review-without-comments";

/// So many letters of a conversation are in its note.
const LONGEST: usize = 1000;

/// What the mode is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Mode {
    number: u64,
    revisions: Revisions,
    /// Where the notes are now: the files of the project and the lines, in order.
    places: Vec<(String, usize)>,
}

/// What the task has to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    reads: bool,
    places: bool,
}

impl ReviewState {
    fn mode(&self) -> Option<Mode> {
        self.lock().mode.0.clone()
    }

    /// The commit that the files are compared with while the mode is on.
    pub(crate) fn base_of_the_mode(&self) -> Option<String> {
        let mode = &self.lock().mode.0;
        mode.as_ref().map(|mode| mode.revisions.base.clone())
    }

    fn want(&self, reads: bool) {
        let wanted = &mut self.lock().mode.1;
        wanted.reads |= reads;
        wanted.places = true;
    }

    fn take_wanted(&self) -> Wanted {
        std::mem::take(&mut self.lock().mode.1)
    }

    /// The line of the new side of a difference where the person begins a conversation, once its tab asks.
    fn wants_a_comment(&self, key: DiffKey, line: usize) {
        self.change(|inner, _| inner.comment = Some((key, line)));
    }

    pub(crate) fn take_comment(&self, key: &DiffKey) -> Option<usize> {
        let comment = &mut self.lock().comment;
        let (_, line) = comment.take_if(|(of, _)| of == key)?;
        Some(line)
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let notification = |id: &str, severity, text: &str| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        }
        .into()
    };
    vec![
        command(MODE, "commands.review-mode"),
        command(COMMENT_HERE, "commands.review-comment-here"),
        command(NEXT_COMMENT, "commands.review-next-comment"),
        command(PREVIOUS_COMMENT, "commands.review-previous-comment"),
        LanguageProvider {
            id: PROVIDER.into(),
            // Of every language: the notes are at lines.
            languages: Vec::new(),
            features: Vec::new(),
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        BackgroundTask {
            id: TASK.into(),
            at_start: false,
        }
        .into(),
        notification(NO_REVIEW, Severity::Information, "review.mode-no-review"),
        notification(IS_ON, Severity::Information, "review.mode-is-on"),
        notification(NOT_READ, Severity::Warning, "review.mode-not-read"),
        notification(NO_COMMENTS, Severity::Information, "review.mode-no-comments"),
    ]
}

impl Git {
    /// A command of the mode; `None`: it is another one.
    pub(super) async fn mode_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        Some(match command {
            MODE => match self.reviews.mode() {
                Some(_) => {
                    self.leave_the_mode();
                    Ok(())
                }
                None => match self.reviews.of_the_branch() {
                    Some(_) => self.ask_for_the_mode(true),
                    None => {
                        self.tell(Told::new(NO_REVIEW));
                        Ok(())
                    }
                },
            },
            COMMENT_HERE => self.comment_here().await,
            NEXT_COMMENT => self.go_to_a_comment(true),
            PREVIOUS_COMMENT => self.go_to_a_comment(false),
            _ => return None,
        })
    }

    fn ask_for_the_mode(&self, reads: bool) -> Result<(), ApiError> {
        self.reviews.want(reads);
        self.host.background.start(TASK.into())
    }

    /// The files or what is said changed: the notes go to their lines again. `reads`: the server says something else now.
    pub(crate) fn refresh_the_mode(&self, reads: bool) {
        if self.reviews.mode().is_some() {
            // Without it the notes stay where they were.
            let _ = self.ask_for_the_mode(reads);
        }
    }

    /// The branch is another one, or the person has seen enough: the files are compared with HEAD again.
    pub(crate) fn leave_the_mode(&self) {
        let Some(mode) = self.reviews.lock().mode.0.take() else {
            return;
        };
        let files: BTreeSet<String> = mode.places.into_iter().map(|(path, _)| path).collect();
        for path in files {
            self.publish_notes(path, None, Vec::new());
        }
        self.annotations_changed();
    }

    /// The task, until nothing more is wanted.
    pub(crate) async fn work_for_the_mode(&self) -> Result<(), ApiError> {
        loop {
            let wanted = self.reviews.take_wanted();
            if wanted.reads && self.read_for_the_mode().await.is_err() {
                self.tell(Told::new(NOT_READ));
            }
            if !wanted.places {
                return Ok(());
            }
            self.place_the_notes().await;
        }
    }

    async fn read_for_the_mode(&self) -> Result<(), Trouble> {
        let Some(number) = self.reviews.of_the_branch() else {
            return Ok(());
        };
        let (server, project) = self.server_of_the_project().await?;
        let detail = either::detail(&server, &project.path, number).await?;
        let files = either::files(&server, &project.path, number, None).await?;
        let timeline = either::timeline(&server, &project.path, number).await?;
        let revisions = detail.revisions;
        let keys = files.into_iter().map(|file| {
            let (path, old_path) = (file.changed.path, file.changed.old_path);
            DiffKey::between(&revisions.base, &revisions.head, path, old_path)
        });
        self.reviews.keep_files(keys.collect());
        let talk = Talk::of(&project, number, &revisions, &timeline);
        let count = talk.conversations.iter().filter(|one| is_open(one)).count();
        self.reviews.keep_talk(talk);
        let was_on = {
            let mode = &mut self.reviews.lock().mode.0;
            let before = mode.take();
            let places = before.as_ref().map(|mode| mode.places.clone());
            *mode = Some(Mode {
                number,
                revisions,
                places: places.unwrap_or_default(),
            });
            before.is_some()
        };
        if !was_on {
            self.annotations_changed();
            let number = format!("{}{number}", prefix(project.account.kind));
            let told = Told::new(IS_ON).with("number", number);
            self.tell(told.with("count", count.to_string()));
        }
        Ok(())
    }

    /// Puts each conversation that waits for something at the line where its code is now.
    async fn place_the_notes(&self) {
        let Some(mode) = self.reviews.mode() else {
            return;
        };
        let whole = DiffKey::between(&mode.revisions.base, &mode.revisions.head, "", None);
        let Some(talk) = self.reviews.talk_of(&whole) else {
            return;
        };
        let of_the_project = |path: &str| self.location()?.in_project(path);
        let mut files: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
        // The files that had some lose the ones that are gone.
        for (path, _) in &mode.places {
            files.insert(path.clone(), Vec::new());
        }
        let names: BTreeSet<&str> = talk.conversations.iter().filter_map(path_of).collect();
        let mut places = Vec::new();
        for name in names {
            let Some(path) = of_the_project(name) else {
                continue;
            };
            let notes = self.notes_of(&talk, name, &path).await;
            places.extend(
                notes
                    .iter()
                    .map(|note| (path.clone(), note.range.start.line as usize)),
            );
            files.insert(path, notes);
        }
        places.sort();
        let is_the_same = {
            let mode_now = &mut self.reviews.lock().mode.0;
            let same = mode_now
                .as_mut()
                .filter(|now| now.revisions == mode.revisions);
            same.map(|now| now.places = places).is_some()
        };
        if !is_the_same {
            return;
        }
        for (path, notes) in files {
            let version = self.host.documents.text(path.clone());
            self.publish_notes(path, version.map(|text| text.version), notes);
        }
    }

    fn publish_notes(&self, path: String, version: Option<u32>, notes: Vec<Diagnostic>) {
        // A provider that is gone has no notes either.
        let _ = (self.host.diagnostics).publish(PROVIDER.into(), path, version, notes);
    }

    /// The notes of a file by its name in the repository, at the lines that its text has now.
    async fn notes_of(&self, talk: &Talk, name: &str, path: &str) -> Vec<Diagnostic> {
        let of = |old: bool| {
            let revision = match old {
                true => &talk.revisions.base,
                false => &talk.revisions.head,
            };
            Revision::Commit(revision.clone())
        };
        let key = DiffKey::between(&talk.revisions.base, &talk.revisions.head, name, None);
        let conversations: Vec<_> = talk
            .of_the_file(&key)
            .filter(|(one, ..)| is_open(one))
            .collect();
        let mut notes = Vec::new();
        for old in [false, true] {
            let mut here = conversations.iter().filter(|one| one.1 == old).peekable();
            if here.peek().is_none() {
                continue;
            }
            let Some(sides) = self.against_the_file(of(old), name, path).await else {
                continue;
            };
            let lines = lines_of(&sides);
            let difference = Difference::new(sides.old, sides.new);
            for (one, _, line) in here {
                let line = difference.line_on_new(*line);
                let text = lines.get(line).map_or("", String::as_str);
                notes.push(note(one, line, text, talk));
            }
        }
        notes.sort_by_key(|note| note.range.start.line);
        notes
    }

    /// A file of a commit against the one of the project; `None`: one of them is not there.
    async fn against_the_file(&self, revision: Revision, name: &str, path: &str) -> Option<Sides> {
        let key = DiffKey {
            old_path: Some(name.to_owned()),
            ..DiffKey::working(path)
        };
        let key = DiffKey {
            old: revision,
            ..key
        };
        let sides = self.sides(&key).await.ok()?;
        (!sides.new.is_absent() && !sides.old.is_absent()).then_some(sides)
    }

    /// Opens the difference of the file in front with a new conversation at the line of the caret.
    async fn comment_here(&self) -> Result<(), ApiError> {
        let Some(mode) = self.reviews.mode() else {
            self.tell(Told::new(NO_REVIEW));
            return Ok(());
        };
        let Some(active) = self.host.documents.active() else {
            return Ok(());
        };
        let name = self.in_the_repository(&active.path);
        let (base, head) = (&mode.revisions.base, &mode.revisions.head);
        let whole = DiffKey::between(base, head, "", None);
        let files = self.reviews.files_of(&whole).unwrap_or_default();
        let key = files.into_iter().find(|key| Some(&key.path) == name.as_ref());
        let (Some(key), Some(name)) = (key, name) else {
            // The merge request does not change it, so its server has no place for a comment there.
            self.tell(Told::new(NO_COMMENTS));
            return Ok(());
        };
        let revision = Revision::Commit(head.clone());
        let line = active.caret.line as usize;
        let line = match self
            .against_the_file(revision, &name, &active.path)
            .await
        {
            // The other way round: from the text of the editor to the commit.
            Some(sides) => Difference::new(sides.new, sides.old).line_on_new(line),
            None => line,
        };
        self.reviews.wants_a_comment(key.clone(), line);
        self.open_diff(&key, true)
    }

    fn in_the_repository(&self, path: &str) -> Option<String> {
        let state = self.state();
        let (opened, root) = (state.repository.as_ref()?, state.root.as_ref()?);
        opened.location.in_repository(path, root)
    }

    fn go_to_a_comment(&self, forward: bool) -> Result<(), ApiError> {
        let places = self.reviews.mode().map(|mode| mode.places);
        let active = self.host.documents.active();
        let from = active.map(|active| (active.path, active.caret.line as usize));
        let Some((path, line)) = neighbor(places.unwrap_or_default(), from, forward) else {
            self.tell(Told::new(NO_COMMENTS));
            return Ok(());
        };
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("line", i64::try_from(line).unwrap_or(i64::MAX)),
            Argument::new("character", 0_i64),
        ];
        self.host.commands.execute(OPEN_FILE.into(), arguments)
    }
}

/// A conversation that waits for somebody.
fn is_open(one: &Conversation) -> bool {
    one.is_resolved != Some(true)
}

fn path_of(one: &Conversation) -> Option<&str> {
    one.spot.as_ref().map(|spot| spot.path.as_str())
}

fn lines_of(sides: &Sides) -> Vec<String> {
    match &sides.new.content {
        Content::Bytes(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.lines().map(str::to_owned).collect()
        }
        Content::Absent | Content::Binary => Vec::new(),
    }
}

/// A conversation as a note at the text of its line.
fn note(one: &Conversation, line: usize, text: &str, talk: &Talk) -> Diagnostic {
    let units = |text: &str| u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    let indent = units(&text[..text.len() - text.trim_start().len()]);
    let line = u32::try_from(line).unwrap_or(u32::MAX);
    let notes = one.notes.iter().map(|note| {
        let author = match note.is_draft {
            true => talk.project.account.person.shown(),
            false => note.author.shown(),
        };
        format!("{author}: {}", note.body.trim())
    });
    let mut message = notes.collect::<Vec<_>>().join("\n");
    if let Some((end, _)) = message.char_indices().nth(LONGEST) {
        message.truncate(end);
        message.push('…');
    }
    Diagnostic {
        range: Range::new(
            Position::new(line, indent),
            Position::new(line, units(text.trim_end()).max(indent)),
        ),
        severity: Severity::Information,
        message,
        code: None,
        source: Some(format!("{}{}", prefix(talk.project.account.kind), talk.number)),
        tags: Vec::new(),
        related: Vec::new(),
    }
}

/// The place after another one, or before it, round; the first one or the last one without it.
fn neighbor(
    places: Vec<(String, usize)>,
    from: Option<(String, usize)>,
    forward: bool,
) -> Option<(String, usize)> {
    let next = from.and_then(|from| match forward {
        true => places.iter().find(|place| **place > from),
        false => places.iter().rev().find(|place| **place < from),
    });
    let round = match forward {
        true => places.first(),
        false => places.last(),
    };
    next.or(round).cloned()
}

/// The new conversation of a tab of a difference at a line of its new side.
pub(crate) fn chosen_at(line: usize) -> Chosen {
    Chosen {
        old: false,
        first: line,
        last: line,
    }
}

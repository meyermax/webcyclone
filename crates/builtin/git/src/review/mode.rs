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
    notifications::{Notification, NotificationAction},
    text::{Position, Range},
};

use super::{
    ReviewState,
    commands::OPEN_CURRENT,
    detail::{Conversation, Revisions},
    either,
    lines::Talk,
    model::prefix,
    server::Trouble,
};
use crate::{
    Git,
    diff::{Content, DiffKey, Difference, Revision, Sides, files::OPEN_FILE},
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
const NOT_CHANGED: &str = "git.review-without-the-file";

/// So many letters of a conversation are in its note.
const LONGEST: usize = 1000;

/// What the mode is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Mode {
    number: u64,
    /// The number as the server writes it: `!12`.
    shown: String,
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

    pub(super) fn is_in_the_mode(&self) -> bool {
        self.lock().mode.0.is_some()
    }

    /// What a file of the repository is compared with while the mode is on: the commit, and its name there.
    pub(crate) fn base_of(&self, path: &str) -> Option<(String, String)> {
        let revisions = self.mode()?.revisions;
        let files = self.files_of(&whole(&revisions)).unwrap_or_default();
        let file = files.iter().find(|key| key.path == path);
        let name = file.map_or(path, DiffKey::old_path).to_owned();
        Some((revisions.base, name))
    }

    /// Whether the mode has notes in a file of the project.
    fn has_notes_in(&self, path: &str) -> bool {
        let mode = &self.lock().mode.0;
        let mut places = mode.iter().flat_map(|mode| &mode.places);
        places.any(|(file, _)| file == path)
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
        let (_, line) = comment.take_if(|(of, _)| *of == *key)?;
        Some(line)
    }
}

/// The difference of the whole review: its two commits.
fn whole(revisions: &Revisions) -> DiffKey {
    DiffKey::between(&revisions.base, &revisions.head, "", None)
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
    let notification = |id: &str, severity, text: &str, action: Option<(&str, &str)>| {
        let action = action.map(|(command, title)| NotificationAction {
            title_key: title.into(),
            command: command.into(),
        });
        Contribution::from(Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: action.into_iter().collect(),
        })
    };
    let told = Severity::Information;
    let next = Some((NEXT_COMMENT, "commands.review-next-comment"));
    let page = Some((OPEN_CURRENT, "commands.review-open-current"));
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
        notification(NO_REVIEW, told, "review.mode-no-review", None),
        notification(IS_ON, told, "review.mode-is-on", next),
        notification(NOT_READ, Severity::Warning, "review.mode-not-read", page),
        notification(NO_COMMENTS, told, "review.mode-no-comments", None),
        notification(NOT_CHANGED, told, "review.mode-not-changed", None),
    ]
}

impl Git {
    /// A command of the mode; `None`: it is another one.
    pub(super) async fn mode_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        Some(match command {
            MODE => match self.reviews.mode() {
                Some(mode) => {
                    self.leave_the_mode();
                    self.show_the_number(Some(mode.shown))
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

    /// The server may say something else about the review now; the notes go to their lines again.
    pub(crate) fn read_the_mode_again(&self) {
        if self.reviews.mode().is_some() {
            // Without it the notes stay what they were.
            let _ = self.ask_for_the_mode(true);
        }
    }

    /// Keeps what is said at the lines of a review; the notes of the mode are it.
    pub(super) fn keep_the_talk(&self, talk: Talk) {
        let mode = self.reviews.mode();
        let mode = mode.filter(|mode| mode.number == talk.number);
        let is_of_these_commits = mode.is_some_and(|mode| mode.revisions == talk.revisions);
        if self.reviews.keep_talk(talk) {
            match is_of_these_commits {
                true => self.place_the_notes_again(),
                false => self.read_the_mode_again(),
            }
        }
    }

    pub(crate) fn place_the_notes_again(&self) {
        if self.reviews.mode().is_some() {
            let _ = self.ask_for_the_mode(false);
        }
    }

    /// The text of files of the project is another one.
    pub(crate) fn files_of_the_mode<'a>(&self, mut paths: impl Iterator<Item = &'a str>) {
        if paths.any(|path| self.reviews.has_notes_in(path)) {
            self.place_the_notes_again();
        }
    }

    /// The branch is another one, or the person has seen enough: the files are compared with HEAD again.
    pub(crate) fn leave_the_mode(&self) {
        let Some(mode) = self.reviews.lock().mode.0.take() else {
            return;
        };
        let files: BTreeSet<String> = mode.places.into_iter().map(|(path, _)| path).collect();
        for path in files {
            self.publish_the_notes(path, Notes::default());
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
        let (branch, known) = (self.branch_now(), self.reviews.mode());
        let known = known.map(|mode| mode.number);
        let Some(number) = known.or_else(|| self.reviews.of_the_branch()) else {
            return Ok(());
        };
        let (server, project) = self.server_of_the_project().await?;
        let detail = either::detail(&server, &project.path, number).await?;
        let files = either::files(&server, &project.path, number, None).await?;
        let timeline = either::timeline(&server, &project.path, number).await?;
        if self.branch_now() != branch {
            return Ok(()); // another one was checked out meanwhile
        }
        let revisions = detail.revisions;
        let keys = files.into_iter().map(|file| {
            let (path, old_path) = (file.changed.path, file.changed.old_path);
            DiffKey::between(&revisions.base, &revisions.head, path, old_path)
        });
        self.reviews.keep_files(keys.collect());
        let talk = Talk::of(&project, number, &revisions, &timeline);
        let count = talk.conversations.iter().filter(|one| is_open(one)).count();
        self.reviews.keep_talk(talk);
        let shown = format!("{}{number}", prefix(project.account.kind));
        let before = {
            let mode = &mut self.reviews.lock().mode.0;
            let before = mode.take();
            let places = before.as_ref().map(|mode| mode.places.clone());
            *mode = Some(Mode {
                number,
                shown: shown.clone(),
                revisions: revisions.clone(),
                places: places.unwrap_or_default(),
            });
            before.map(|mode| mode.revisions.base)
        };
        if before.as_ref() != Some(&revisions.base) {
            self.annotations_changed();
        }
        if before.is_none() {
            let told = Told::new(IS_ON).with("number", shown.as_str());
            self.tell(told.with("count", count.to_string()));
            // Without it the status bar only does not say that the mode is on.
            let _ = self.show_the_number(Some(shown));
        }
        Ok(())
    }

    /// Puts each conversation that waits for something at the line where its code is now.
    async fn place_the_notes(&self) {
        let Some(mode) = self.reviews.mode() else {
            return;
        };
        let Some(talk) = self.reviews.talk_of(&whole(&mode.revisions)) else {
            return;
        };
        let Some(location) = self.location() else {
            return;
        };
        // The files that had some lose the ones that are gone.
        let empty = mode.places.iter();
        let mut files: BTreeMap<String, Notes> = empty
            .map(|(path, _)| (path.clone(), Notes::default()))
            .collect();
        let names: BTreeSet<&str> = talk.conversations.iter().filter_map(path_of).collect();
        let mut places = Vec::new();
        for name in names {
            let Some(path) = location.in_project(name) else {
                continue;
            };
            let notes = self.notes_of(&talk, name, &path).await;
            let lines = notes.notes.iter().map(|note| note.range.start.line);
            places.extend(lines.map(|line| (path.clone(), line as usize)));
            files.insert(path, notes);
        }
        places.sort();
        places.dedup();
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
            self.publish_the_notes(path, notes);
        }
    }

    fn publish_the_notes(&self, path: String, Notes { version, notes }: Notes) {
        let diagnostics = &self.host.diagnostics;
        // A provider that is gone has no notes either.
        let _ = diagnostics.publish(PROVIDER.into(), path, version, notes);
    }

    /// The notes of a file by its name in the repository, at the lines that its text has now.
    async fn notes_of(&self, talk: &Talk, name: &str, path: &str) -> Notes {
        let key = DiffKey {
            path: name.to_owned(),
            ..whole(&talk.revisions)
        };
        let conversations = talk.of_the_file(&key).filter(|(one, ..)| is_open(one));
        let conversations: Vec<_> = conversations.collect();
        let mut made = Notes::default();
        for old in [false, true] {
            let here = conversations.iter().filter(|one| one.1 == old);
            let here: Vec<_> = here.collect();
            let Some(spot) = here.first().and_then(|one| one.0.spot.as_ref()) else {
                continue;
            };
            let (commit, name) = match old {
                true => (&talk.revisions.base, spot.old_path.as_str()),
                false => (&talk.revisions.head, name),
            };
            let Some(sides) = self.against_the_file(commit, name, path).await else {
                continue;
            };
            let lines = lines_of(&sides);
            made.version = sides.version;
            let difference = Difference::new(sides.old, sides.new);
            for (one, _, line) in here {
                let line = difference.line_on_new(*line);
                // Below the end where the end was taken away.
                let line = line.min(lines.len().saturating_sub(1));
                let text = lines.get(line).map_or("", String::as_str);
                made.notes.push(note(one, line, text, talk));
            }
        }
        made.notes.sort_by_key(|note| note.range.start.line);
        made
    }

    /// A file of a commit against the one of the project.
    fn against(&self, commit: &str, name: &str, path: &str) -> Option<DiffKey> {
        Some(DiffKey {
            old: Revision::Commit(commit.to_owned()),
            old_path: Some(self.location()?.in_project(name)?),
            ..DiffKey::working(path)
        })
    }

    /// The difference that the marks at the margin of a file are of; `None`: they are against HEAD.
    pub(crate) fn of_the_marks(&self, path: &str) -> Option<DiffKey> {
        let (commit, name) = self.reviews.base_of(&self.in_the_repository(path)?)?;
        self.against(&commit, &name, path)
    }

    /// The two texts; `None`: one of them is not there.
    pub(crate) async fn against_the_file(
        &self,
        commit: &str,
        name: &str,
        path: &str,
    ) -> Option<Sides> {
        let key = self.against(commit, name, path)?;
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
        let files = self.reviews.files_of(&whole(&mode.revisions));
        let mut files = files.unwrap_or_default().into_iter();
        let Some(key) = files.find(|key| Some(&key.path) == name.as_ref()) else {
            // The server has no place for a comment there.
            self.tell(Told::new(NOT_CHANGED));
            return Ok(());
        };
        let line = active.caret.line as usize;
        let head = &mode.revisions.head;
        let line = match self.against_the_file(head, &key.path, &active.path).await {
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

/// The notes of a file, and the version of the document that their lines are of.
#[derive(Default)]
struct Notes {
    version: Option<u32>,
    notes: Vec<Diagnostic>,
}

/// A conversation that waits for somebody.
fn is_open(one: &Conversation) -> bool {
    one.is_resolved != Some(true)
}

fn path_of(one: &Conversation) -> Option<&str> {
    one.spot.as_ref().map(|spot| spot.path.as_str())
}

pub(crate) fn lines_of(sides: &Sides) -> Vec<String> {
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
        source: Some(format!(
            "{}{}",
            prefix(talk.project.account.kind),
            talk.number
        )),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Project, accounts::Account, detail::Note, model::Person};
    use webcyclone_plugin_api::hosting::Kind;

    fn person(name: &str) -> Person {
        Person {
            name: name.into(),
            ..Person::default()
        }
    }

    fn said(author: &str, body: &str, is_draft: bool) -> Note {
        Note {
            id: 1,
            author: person(author),
            body: body.into(),
            created: 0,
            is_edited: false,
            is_draft,
            reactions: Vec::new(),
        }
    }

    fn talk() -> Talk {
        let account = Account {
            kind: Kind::GitLab,
            address: "https://gitlab.example".into(),
            person: person("Anna"),
        };
        let project = Project {
            account,
            path: "shop/site".into(),
        };
        Talk::of(&project, 12, &Revisions::default(), &[])
    }

    #[test]
    fn g52_gt186_a_conversation_as_a_note() {
        let mut one = Conversation {
            id: "a".into(),
            notes: vec![said("Peter", " Why?\n", false), said("", "Because", true)],
            spot: None,
            is_resolved: None,
        };
        assert!(is_open(&one));
        // The emoji is two units of UTF-16.
        let made = note(&one, 4, "\t\tlet 🎴;  ", &talk());
        assert_eq!(made.message, "Peter: Why?\nAnna: Because");
        let range = Range::new(Position::new(4, 2), Position::new(4, 9));
        assert_eq!((made.range, made.source.as_deref()), (range, Some("!12")));
        assert_eq!(made.severity, Severity::Information);
        // A line without a letter has no width.
        let empty = note(&one, 0, "  ", &talk());
        assert_eq!(
            empty.range,
            Range::new(Position::new(0, 2), Position::new(0, 2))
        );
        one.notes[0].body = "ж".repeat(LONGEST);
        let cut = note(&one, 0, "", &talk()).message;
        assert!(cut.ends_with('…') && cut.chars().count() == LONGEST + 1);
        one.is_resolved = Some(true);
        assert!(!is_open(&one));
    }

    #[test]
    fn g52_gt186_from_one_comment_to_another() {
        let at = |path: &str, line| Some((path.to_owned(), line));
        let places: Vec<_> = [at("a", 1), at("a", 5), at("b", 0)]
            .into_iter()
            .flatten()
            .collect();
        let go = |from, forward| neighbor(places.clone(), from, forward);
        assert_eq!(go(at("a", 1), true), at("a", 5));
        assert_eq!(go(at("a", 9), true), at("b", 0));
        assert_eq!(go(at("b", 0), true), at("a", 1), "round");
        assert_eq!(go(at("a", 5), false), at("a", 1));
        assert_eq!(go(at("a", 1), false), at("b", 0), "round");
        assert_eq!(go(None, true), at("a", 1));
        assert_eq!(go(None, false), at("b", 0));
        assert_eq!(neighbor(Vec::new(), at("a", 1), true), None);
    }
}

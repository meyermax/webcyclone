//! One review as its page shows it (G28, docs/decisions/0200): its state and what keeps it from being merged, its files,
//! its commits and its conversation, the same for both hostings.

use webcyclone_plugin_api::texts::Message;

use super::model::{Person, Review, Time};
use crate::log::ChangedFile;

/// How far the checks of the last commit are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// They did not begin, or wait for a machine.
    Waiting,
    Running,
    Passed,
    Failed,
    Cancelled,
    Skipped,
    /// A person has to start the next one.
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub progress: Progress,
    /// Its page in the browser.
    pub address: String,
}

/// Why a review cannot be merged now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Obstacle {
    Draft,
    Conflicts,
    /// The target has commits that the source does not; so many.
    NeedsRebase(u32),
    /// The checks have to pass, and they did not or are not over.
    Checks,
    /// The conversations have to be resolved.
    Conversations,
    /// So many approvals are missing.
    Approvals(u32),
    /// A reviewer asks for changes.
    ChangesRequested,
    /// The server looks whether it can be merged.
    Checking,
    /// The person may not merge into the target.
    NotAllowed,
    /// The rules of the target branch are not met; the server does not say which.
    Rules,
    /// Another reason, by the name that the server gives it.
    Other(String),
}

/// Who approved a review.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approvals {
    pub by: Vec<Person>,
    /// How many are missing.
    pub left: u32,
    /// The person approved it.
    pub is_mine: bool,
    /// The person may approve it.
    pub may: bool,
    /// The server lets the person take their approval back.
    pub may_take_back: bool,
}

/// What a reviewer said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing yet.
    #[default]
    Waits,
    /// Left comments only.
    Commented,
    AsksForChanges,
    Approved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewer {
    pub person: Person,
    pub verdict: Verdict,
}

/// The commits that the difference of a review is between.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Revisions {
    /// Where the source left the target: the old side.
    pub base: String,
    /// The target when the last commit came: GitLab wants it for the place of a comment.
    pub start: String,
    /// The last commit of the source: the new side.
    pub head: String,
}

/// What the page says over the files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub review: Review,
    /// Markdown.
    pub description: String,
    pub revisions: Revisions,
    pub pipeline: Option<Pipeline>,
    pub obstacles: Vec<Obstacle>,
    /// `None`: the server does not say.
    pub approvals: Option<Approvals>,
    /// Who was asked to review it.
    pub reviewers: Vec<Reviewer>,
    /// The person may merge it, and the server does so now.
    pub can_merge: bool,
    /// What the author asked for.
    pub squash: bool,
    pub removes_source: bool,
    /// The server rebases it now.
    pub is_rebasing: bool,
    /// Why the last merge or rebase on the server failed, in its words.
    pub failure: Option<String>,
}

/// A changed file and the mark of its change: the same change has the same one, so a file that was viewed is not any more
/// once it changes again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewFile {
    pub changed: ChangedFile,
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewCommit {
    pub id: String,
    /// The first parent; `None`: the first commit of a repository.
    pub parent: Option<String>,
    pub subject: String,
    pub author: String,
    pub time: Time,
}

/// Where in the files a conversation is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub path: String,
    pub old_path: String,
    /// From zero, the last one of the commented lines; `None`: the line is not on this side.
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    /// The commits that the person looked at.
    pub revisions: Revisions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub author: Person,
    /// Markdown.
    pub body: String,
    pub created: Time,
    pub is_edited: bool,
    /// Only the person sees it until the drafts are sent.
    pub is_draft: bool,
    pub reactions: Vec<Reaction>,
}

/// The people who answered a note with the same picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    /// The name on the server: `thumbsup`.
    pub name: String,
    pub by: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    /// The first one and the answers; never empty.
    pub notes: Vec<Note>,
    /// `None`: it is about the whole review.
    pub spot: Option<Spot>,
    /// `None`: nothing to resolve; else whether it is.
    pub is_resolved: Option<bool>,
}

impl Conversation {
    /// Nobody but the person sees any of it yet.
    pub fn is_draft(&self) -> bool {
        self.notes.iter().all(|note| note.is_draft)
    }
}

/// A part of the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// What somebody did, in the words of the server: `approved this merge request`.
    Event {
        by: Person,
        what: String,
        time: Time,
    },
    /// The same in the words of the program: the server gives the parts of it only.
    Did {
        by: Person,
        did: Message,
        time: Time,
    },
    /// Closed, merged, or opened again.
    Stage {
        by: Person,
        stage: super::model::Stage,
        time: Time,
    },
    Conversation(Conversation),
}

impl Entry {
    pub fn time(&self) -> Time {
        match self {
            Self::Event { time, .. } | Self::Did { time, .. } | Self::Stage { time, .. } => *time,
            Self::Conversation(conversation) => {
                let first = conversation.notes.first();
                first.map_or(0, |note| note.created)
            }
        }
    }
}

/// What the person does with a review; every one of them other people see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// The commits up to `head`, which the person looked at.
    Approve {
        head: String,
    },
    TakeApprovalBack,
    Merge(Merge),
    Rebase,
    Close,
    Reopen,
    /// It is no draft any more; the title is the one without the mark.
    Post {
        title: String,
    },
    /// All the reviewers from now on.
    Reviewers(Vec<Person>),
    /// A reviewer who said something is asked to look again.
    AskAgain(Person),
    Say(Say),
}

/// What the person says in the conversations (G29).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    /// Begins a conversation, about the whole review without a place.
    New {
        spot: Option<Lines>,
        body: String,
        is_draft: bool,
    },
    Answer {
        conversation: String,
        body: String,
        is_draft: bool,
    },
    /// Another text of an own note.
    Edit {
        note: NoteId,
        body: String,
    },
    Delete(NoteId),
    Resolve {
        conversation: String,
        is_resolved: bool,
    },
    /// The picture is there, or is not any more.
    React {
        conversation: String,
        note: u64,
        name: String,
        /// The person, by the id on the server.
        me: u64,
        is_there: bool,
    },
    /// All the drafts become comments that everybody sees.
    SendDrafts,
    /// It should not be merged as it is, and why; the commits up to `head`.
    AskForChanges {
        head: String,
        body: String,
    },
}

/// Which note, as the server finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteId {
    Draft(u64),
    Said { conversation: String, note: u64 },
}

/// The lines that a new conversation is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    pub path: String,
    pub old_path: String,
    pub first: Line,
    pub last: Line,
    pub revisions: Revisions,
}

/// A line of a difference as both sides count it, from zero: a line that one side does not have is after so many lines of
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub old: usize,
    pub new: usize,
    pub kind: LineKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Added,
    Removed,
}

/// How a review is merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merge {
    /// The server refuses when the source has another last commit by now.
    pub head: String,
    /// `None`: the message that the server makes.
    pub message: Option<String>,
    pub squash: bool,
    pub removes_source: bool,
}

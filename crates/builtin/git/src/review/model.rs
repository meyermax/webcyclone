//! What a server of a hosting says of its merge requests, the same for GitLab and GitHub (G27, docs/decisions/0200). A
//! merge request of GitLab and a pull request of GitHub are both a [`Review`].

use webcyclone_plugin_api::hosting::Kind;

/// What stands before the number of a review: `!12` on GitLab, `#12` on GitHub.
pub fn prefix(kind: Kind) -> char {
    match kind {
        Kind::GitHub => '#',
        Kind::GitLab => '!',
    }
}

/// Seconds since 1970.
pub type Time = i64;

/// A person on the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub id: u64,
    /// `m.ivanova`: what the filters and `@` take.
    pub login: String,
    pub name: String,
}

impl Person {
    /// The name, or the login of a person without one.
    pub fn shown(&self) -> &str {
        match self.name.is_empty() {
            true => &self.login,
            false => &self.name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    /// Red, green and blue, as the server draws it.
    pub color: Option<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Stage {
    #[default]
    Open,
    Merged,
    Closed,
}

impl Stage {
    pub const ALL: [Self; 3] = [Self::Open, Self::Merged, Self::Closed];
}

/// A row of the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Review {
    /// `!12` of GitLab, `#12` of GitHub: the number in the project.
    pub number: u64,
    pub title: String,
    pub stage: Stage,
    pub is_draft: bool,
    /// It cannot be merged until the conflicts are resolved.
    pub has_conflicts: bool,
    /// It changed since the person opened it here last (`seen`).
    pub is_new: bool,
    pub author: Person,
    pub assignees: Vec<Person>,
    pub reviewers: Vec<Person>,
    pub labels: Vec<Label>,
    pub source: String,
    pub target: String,
    /// The source is in another project.
    pub is_of_a_fork: bool,
    pub created: Time,
    pub updated: Time,
    pub comments: u32,
    /// The page in the browser.
    pub address: String,
}

/// A part of a list, the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub reviews: Vec<Review>,
    /// The number of the next page.
    pub next: Option<u32>,
}

/// The quick filters: what the person has to do with a review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mine {
    /// The person is a reviewer.
    ToReview,
    Assigned,
    /// The person is the author.
    Own,
}

impl Mine {
    pub const ALL: [Self; 3] = [Self::ToReview, Self::Assigned, Self::Own];
}

/// Which reviews the list has.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Filter {
    /// Words of the title and of the description.
    pub text: String,
    /// `None`: all of them.
    pub stage: Option<Stage>,
    pub mine: Option<Mine>,
    /// The logins, and the name of a label.
    pub author: Option<String>,
    pub assignee: Option<String>,
    pub reviewer: Option<String>,
    pub label: Option<String>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            text: String::new(),
            stage: Some(Stage::Open),
            mine: None,
            author: None,
            assignee: None,
            reviewer: None,
            label: None,
        }
    }
}

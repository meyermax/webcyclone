//! The two hostings by one name (G54, docs/decisions/0200): what the window and the pages ask is asked of the programs of the
//! server that the person is logged in to.

use webcyclone_plugin_api::hosting::Kind;

use super::{
    create::{Habits, NewReview},
    detail::{Act, Detail, Entry, ReviewCommit, ReviewFile},
    github, gitlab,
    model::{Filter, Label, Page, Person},
    server::{Server, Trouble},
};

/// Who has the token.
pub(super) async fn me(server: &Server) -> Result<Person, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::me(server).await,
        Kind::GitHub => github::me(server).await,
    }
}

pub(super) async fn reviews(
    server: &Server,
    project: &str,
    filter: &Filter,
    page: u32,
) -> Result<Page, Trouble> {
    let me = &server.me.login;
    match server.kind {
        Kind::GitLab => gitlab::reviews(server, project, me, filter, page).await,
        Kind::GitHub => github::reviews(server, project, me, filter, page).await,
    }
}

pub(super) async fn people(server: &Server, project: &str) -> Result<Vec<Person>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::people(server, project).await,
        Kind::GitHub => github::people(server, project).await,
    }
}

pub(super) async fn labels(server: &Server, project: &str) -> Result<Vec<Label>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::labels(server, project).await,
        Kind::GitHub => github::labels(server, project).await,
    }
}

pub(super) async fn of_a_branch(
    server: &Server,
    project: &str,
    branch: &str,
) -> Result<Option<u64>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::of_a_branch(server, project, branch).await,
        Kind::GitHub => github::of_a_branch(server, project, branch).await,
    }
}

// One review.

pub(super) async fn detail(server: &Server, project: &str, number: u64) -> Result<Detail, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::detail(server, project, number).await,
        Kind::GitHub => github::page::detail(server, project, number).await,
    }
}

pub(super) async fn files(
    server: &Server,
    project: &str,
    number: u64,
    commit: Option<&str>,
) -> Result<Vec<ReviewFile>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::files(server, project, number, commit).await,
        Kind::GitHub => github::page::files(server, project, number, commit).await,
    }
}

pub(super) async fn commits(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<ReviewCommit>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::commits(server, project, number).await,
        Kind::GitHub => github::page::commits(server, project, number).await,
    }
}

pub(super) async fn timeline(
    server: &Server,
    project: &str,
    number: u64,
) -> Result<Vec<Entry>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::timeline(server, project, number).await,
        Kind::GitHub => github::talk::timeline(server, project, number).await,
    }
}

pub(super) async fn text(
    server: &Server,
    project: &str,
    commit: &str,
    path: &str,
) -> Result<Option<Vec<u8>>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::text(server, project, commit, path).await,
        Kind::GitHub => github::page::text(server, project, commit, path).await,
    }
}

pub(super) async fn act(
    server: &Server,
    project: &str,
    number: u64,
    act: &Act,
) -> Result<(), Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::page::act(server, project, number, act).await,
        Kind::GitHub => github::page::act(server, project, number, act).await,
    }
}

/// Gives a file to the project; GitHub has no program for it.
pub(super) async fn upload(server: &Server, project: &str, file: &str) -> Result<String, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::talk::upload(server, project, file).await,
        Kind::GitHub => Err(Trouble::NotFound),
    }
}

// A new one.

pub(super) async fn habits(server: &Server, project: &str) -> Result<Habits, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::new::habits(server, project).await,
        Kind::GitHub => github::new::habits(server, project).await,
    }
}

pub(super) async fn templates(server: &Server, project: &str) -> Result<Vec<String>, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::new::templates(server, project).await,
        Kind::GitHub => github::new::templates(server, project).await,
    }
}

pub(super) async fn template(
    server: &Server,
    project: &str,
    name: &str,
) -> Result<String, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::new::template(server, project, name).await,
        Kind::GitHub => github::new::template(server, project, name).await,
    }
}

pub(super) async fn create(
    server: &Server,
    project: &str,
    new: &NewReview,
) -> Result<u64, Trouble> {
    match server.kind {
        Kind::GitLab => gitlab::new::create(server, project, new).await,
        Kind::GitHub => github::new::create(server, project, new).await,
    }
}

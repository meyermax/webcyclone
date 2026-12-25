//! The source of the tab Git of Search Everywhere (N56, NV-67, GT-24, docs/decisions/0185): the branches and the tags
//! whose names have the query, then the commits whose message has it or whose id starts with it. Each of them runs the
//! command that shows a commit in the log.
//!
//! The contract has no kind of search for Git, so the source is one of actions, and the palette says that it wants this
//! one by the directory of the options, as it does for the libraries: another search of actions gets nothing from here
//! and reads no history.

use std::sync::Arc;

use jiff::tz::TimeZone;
use webcyclone_plugin_api::{
    commands::Argument,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    search::{CommandTarget, SearchQuery, SearchResult, SearchTarget},
    text::Span,
};

use super::{
    Commit, Fed, Feed, Filter, LabelKind, ObjectId, Reading, References, TextFilter,
    commands::SHOW_COMMIT, history, source::CloseOnDrop,
};
use crate::Git;

/// The source.
pub const SOURCE: &str = "git.search";
/// The directory in the options of a search that wants it.
pub const DIRECTORY: &str = ".git";

/// The names stand above the commits, the ones that begin with the query above the others.
const NAMES: i32 = 1000;
/// So many characters of an id are shown.
const SHORT: usize = 8;

pub(crate) async fn search(git: &Git, query: SearchQuery) -> Result<(), ApiError> {
    let text = query.text.trim().to_owned();
    if query.options.directory.as_deref() != Some(DIRECTORY) || text.is_empty() {
        return Ok(());
    }
    let Some((opened, _)) = git.known_repository().await else {
        return Ok(());
    };
    let repository = opened.clone();
    let refs = git
        .search
        .run(move |_| history::refs(&repository.repository.to_thread_local()));
    let refs = match refs.await {
        Ok(Ok(refs)) => refs,
        Ok(Err(error)) => return Err(failed(&error.0)),
        Err(_) => return Err(failed("reading the branches panicked")),
    };
    if !git.host.search.add(query.run, names(&refs, &text))? {
        return Ok(());
    }

    let feed = Arc::new(Feed::default());
    let closing = CloseOnDrop(feed.clone());
    let filter = Filter {
        text: Some(TextFilter {
            query: text.clone(),
            regex: false,
            match_case: false,
        }),
        ..Filter::default()
    };
    let job = git.search.run(move |stop| {
        let closing = closing;
        let repository = opened.repository.to_thread_local();
        let now = jiff::Timestamp::now().as_second();
        let zone = TimeZone::system();
        if let Err(error) = history::read(repository, &filter, zone, now, &closing.0, stop) {
            closing.0.send(Fed::Failed(error.0));
        }
    });
    // Dropped with the search or once there are enough: the reader stops.
    let reading = Reading::new(feed, Box::new(job));
    let mut left = query.limit as usize;
    let mut authors: Vec<String> = Vec::new();
    while let Some(fed) = reading.next().await {
        match fed {
            Fed::Part(part) => {
                authors.extend(part.authors);
                let commits = part.commits.iter().take(left);
                let found: Vec<SearchResult> = commits
                    .map(|commit| {
                        let author = authors.get(commit.author as usize);
                        commit_of(commit, author.map_or("", String::as_str), &text)
                    })
                    .collect();
                left -= found.len();
                if !git.host.search.add(query.run, found)? || left == 0 {
                    break;
                }
            }
            Fed::Failed(reason) => return Err(failed(&reason)),
            _ => {}
        }
    }
    Ok(())
}

/// The branches and the tags with the text in their names.
fn names(refs: &References, text: &str) -> Vec<SearchResult> {
    let mut found = Vec::new();
    for (id, labels) in &refs.labels {
        for label in labels {
            let Some(place) = part_of(&label.name, text) else {
                continue;
            };
            let (icon, detail) = match label.kind {
                LabelKind::Current => (ActionIcon::Branch, "current branch"),
                LabelKind::Local => (ActionIcon::Branch, "branch"),
                LabelKind::Remote => (ActionIcon::Branch, "remote branch"),
                LabelKind::Tag => (ActionIcon::Tag, "tag"),
                LabelKind::Head => continue,
            };
            // The branches of the person come before the ones of a remote and the tags.
            let kind = match label.kind {
                LabelKind::Current => 3,
                LabelKind::Local => 2,
                _ => 1,
            };
            let first = if place.start == 0 { 10 } else { 0 };
            found.push(SearchResult {
                rank: NAMES + first + kind,
                ..result(
                    label.name.clone(),
                    Some(place),
                    detail.to_owned(),
                    icon,
                    *id,
                )
            });
        }
    }
    found.sort_by(|one, other| (other.rank, &one.label).cmp(&(one.rank, &other.label)));
    found
}

fn commit_of(commit: &Commit, author: &str, text: &str) -> SearchResult {
    let id = commit.id.to_string();
    let short = &id[..SHORT.min(id.len())];
    let day = jiff::Timestamp::from_second(commit.time)
        .map(|time| TimeZone::system().to_datetime(time).date());
    let detail = match day {
        Ok(day) => format!("{short} {author}, {day}"),
        Err(_) => format!("{short} {author}"),
    };
    let subject = commit.subject.to_string();
    let place = part_of(&subject, text);
    result(subject, place, detail, ActionIcon::Commit, commit.id)
}

/// Where a text is in a name, in any case, in the units of the contract.
fn part_of(name: &str, text: &str) -> Option<Span> {
    let (name, text) = (name.to_lowercase(), text.to_lowercase());
    let at = name.find(&text)?;
    let start = name[..at].encode_utf16().count() as u32;
    Some(Span {
        start,
        end: start + text.encode_utf16().count() as u32,
    })
}

fn result(
    label: String,
    place: Option<Span>,
    detail: String,
    icon: ActionIcon,
    commit: ObjectId,
) -> SearchResult {
    SearchResult {
        label,
        matches: place.into_iter().collect(),
        detail: Some(detail),
        icon: Some(Icon::Action(icon)),
        rank: 0,
        target: SearchTarget::Command(CommandTarget {
            command: SHOW_COMMIT.into(),
            arguments: vec![
                Argument::new("path", ""),
                Argument::new("revision", commit.to_string()),
            ],
        }),
    }
}

fn failed(reason: &str) -> ApiError {
    ApiError {
        code: "git.search-failed".into(),
        place: "the search in the history".into(),
        message: reason.to_owned(),
        expected: "a repository that can be read".into(),
        fix: "check the repository with `git fsck`".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Label;

    /// N56, GT-24: the names with the text in any case: the ones that begin with it first, the branch HEAD is on before
    /// the others.
    #[test]
    fn n56_gt24_the_names_of_the_branches_and_the_tags() {
        let id = |byte: u8| ObjectId::from_bytes_or_panic(&[byte; 20]);
        let label = |kind, name: &str| Label {
            kind,
            name: name.to_owned(),
        };
        let mut refs = References::default();
        refs.labels.insert(
            id(1),
            vec![
                label(LabelKind::Current, "Fix-login"),
                label(LabelKind::Remote, "origin/fix-login"),
            ],
        );
        refs.labels.insert(
            id(2),
            vec![
                label(LabelKind::Local, "fix-menu"),
                label(LabelKind::Head, "fix"),
                label(LabelKind::Local, "hot-fix"),
                label(LabelKind::Tag, "fix-1"),
                label(LabelKind::Tag, "v1-fix"),
                label(LabelKind::Tag, "v2"),
            ],
        );
        let found = names(&refs, "FIX");
        let labels: Vec<&str> = found.iter().map(|it| it.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Fix-login",
                "fix-menu",
                "fix-1",
                "hot-fix",
                "origin/fix-login",
                "v1-fix"
            ]
        );
        assert_eq!(found[4].matches, [Span { start: 7, end: 10 }]);
        let SearchTarget::Command(command) = &found[5].target else {
            panic!("{:?}", found[5].target)
        };
        assert_eq!(command.command, SHOW_COMMIT);
        let revision = Argument::new("revision", id(2).to_string());
        assert_eq!(command.arguments[1], revision);
    }
}

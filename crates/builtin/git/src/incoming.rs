//! What comes from the servers (G22, G23, docs/decisions/0195): Fetch by itself, so that ↓ of a branch shows what is new
//! (GT-159), whether it takes the tags (GT-163), and the commits that an update brought in (GT-87, GT-157).
//!
//! - The plugin fetches every repository of the project once in so many minutes (`git.fetch-every`), only in a trusted
//!   project and while no operation of git runs or waits. Nothing is told: the arrows of the branch change. git asks for
//!   no password then as it never does, but the agent of the keys may show a window of its own; so a repository whose
//!   server gave no access is left in peace until the person fetches or updates themselves. A commit or a checkout does
//!   not wait for it: the fetch is ended as soon as another write comes, and tried again at the next look.
//! - The notification of Update Project says how many commits and files came, and shows them in the log: the ones of the
//!   server that the branch did not have, without its own ones that a rebase made anew.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::Command,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use crate::{
    Git, Wanted,
    failure::Reason,
    log::commands::WINDOW,
    operations::Told,
    push,
    repository::ReadError,
    run::{Access, GitRun},
};

/// The background task that fetches.
pub const TASK: &str = "git.incoming";
/// How many minutes are between two fetches; `0`: none.
pub const EVERY: &str = "git.fetch-every";
/// `auto`, as git and the configuration have it, `always` or `never`.
pub const TAGS: &str = "git.fetch-tags";
/// The commits that the last update brought in.
pub const SHOW: &str = "git.show-updated-commits";

const NOTHING: &str = "git.nothing-updated";

/// How often the task looks whether it is time.
const LOOKS: u32 = 60_000;
const MINUTES: i64 = 20;

/// What is remembered of the servers while the project is open.
#[derive(Default)]
pub(crate) struct Incoming {
    /// When the servers were asked last, by a person or by the task: by the clock of the wall, so that the time a computer
    /// slept counts.
    asked: Option<SystemTime>,
    /// When a server answered last: the tooltip of the branch says it (G36).
    answered: Option<SystemTime>,
    /// The repositories whose server gave no access to the task.
    refused: BTreeSet<PathBuf>,
    /// What the last update brought in, as the filter of the log has it: `<before>..<tip of the server>`.
    updated: Option<String>,
}

/// Whether it is time to fetch: `since` the servers were asked, `None` when they were not since the project opened.
fn is_time(since: Option<Duration>, minutes: i64) -> bool {
    let minutes = u64::try_from(minutes).unwrap_or(0);
    minutes > 0 && since.is_none_or(|since| since >= Duration::from_secs(minutes * 60))
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let choice = |value: Value, title: &str| SettingChoice {
        value,
        title_key: title.into(),
    };
    let every = [
        (0, "choices.fetch-every.off"),
        (5, "choices.fetch-every.five"),
        (10, "choices.fetch-every.ten"),
        (MINUTES, "choices.fetch-every.twenty"),
        (60, "choices.fetch-every.hour"),
    ];
    let tags = [
        ("auto", "choices.fetch-tags.auto"),
        ("always", "choices.fetch-tags.always"),
        ("never", "choices.fetch-tags.never"),
    ];
    vec![
        BackgroundTask {
            id: TASK.into(),
            at_start: true,
        }
        .into(),
        Command {
            id: SHOW.into(),
            title_key: "commands.show-updated-commits".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Notification {
            id: NOTHING.into(),
            severity: Severity::Information,
            text_key: "incoming.nothing-updated".into(),
            actions: Vec::new(),
        }
        .into(),
        Setting {
            key: EVERY.into(),
            kind: ValueKind::Integer,
            default: Value::Integer(MINUTES),
            description_key: "settings.fetch-every".into(),
            choices: every
                .map(|(minutes, title)| choice(Value::Integer(minutes), title))
                .into(),
            program: false,
        }
        .into(),
        Setting {
            key: TAGS.into(),
            kind: ValueKind::Text,
            default: Value::Text("auto".into()),
            description_key: "settings.fetch-tags".into(),
            choices: tags
                .map(|(way, title)| choice(Value::Text(way.into()), title))
                .into(),
            program: false,
        }
        .into(),
    ]
}

/// The button of the notification of an update.
pub(crate) fn of_an_update() -> Vec<NotificationAction> {
    vec![NotificationAction {
        title_key: "delete.view-commits".into(),
        command: SHOW.into(),
    }]
}

impl Git {
    fn incoming(&self) -> MutexGuard<'_, Incoming> {
        self.coming_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A person fetched or updated, and the server answered.
    pub(crate) fn has_fetched(&self) {
        let now = SystemTime::now();
        let mut incoming = self.incoming();
        (incoming.asked, incoming.answered) = (Some(now), Some(now));
        incoming.refused.clear();
    }

    /// When a server answered last since the project opened, as a person reads it: `2026-12-26 14:05`.
    pub(crate) fn last_answer(&self) -> Option<String> {
        let answered = jiff::Timestamp::try_from(self.incoming().answered?).ok()?;
        let answered = jiff::tz::TimeZone::system().to_datetime(answered);
        Some(answered.strftime("%Y-%m-%d %H:%M").to_string())
    }

    /// The option of `git fetch` for the tags.
    pub(crate) fn tags_option(&self) -> Option<&'static str> {
        match self.host.settings.get(TAGS.into()) {
            Ok(Value::Text(way)) if way == "always" => Some("--tags"),
            Ok(Value::Text(way)) if way == "never" => Some("--no-tags"),
            _ => None,
        }
    }

    /// The task: fetches when it is time, as long as the project is open.
    pub(crate) async fn fetch_by_itself(&self) {
        loop {
            self.host.background.sleep(LOOKS).await;
            self.fetch_when_it_is_time(SystemTime::now()).await;
        }
    }

    /// One look of the task; whether it asked every server it had to.
    pub async fn fetch_when_it_is_time(&self, now: SystemTime) -> bool {
        let minutes = match self.host.settings.get(EVERY.into()) {
            Ok(Value::Integer(minutes)) => minutes,
            _ => MINUTES,
        };
        let is_time = {
            let asked = self.incoming().asked;
            // A clock that was set back: as if nothing was asked.
            is_time(
                asked.and_then(|asked| now.duration_since(asked).ok()),
                minutes,
            )
        };
        if !is_time || !self.host.project.is_trusted() || self.is_operating() {
            return false;
        }
        let roots = self.state().roots.clone();
        let mut asked = false;
        for opened in roots {
            let reading = opened.clone();
            let has_remotes = self.read.run(move |_| {
                let repository = reading.repository.to_thread_local();
                !repository.remote_names().is_empty()
            });
            if !has_remotes.await.unwrap_or(false) {
                continue;
            }
            let target = opened.target();
            if self.incoming().refused.contains(&target.directory) {
                continue;
            }
            let words = ["fetch", "--all", "--prune", "--quiet"].into_iter();
            let run = GitRun::new(Access::Network, words.chain(self.tags_option())).silently();
            match self.queue.run_giving_way(&target, run).await {
                // Something else wants the repository: again at the next look.
                None => return false,
                Some(Err(failure))
                    if matches!(
                        failure.reason,
                        Reason::NoAccess | Reason::RepositoryNotFound
                    ) =>
                {
                    self.incoming().refused.insert(target.directory);
                }
                // Without a network: again after the same time.
                Some(Err(_)) => {}
                Some(Ok(_)) => self.incoming().answered = Some(now),
            }
            asked = true;
        }
        if asked {
            self.incoming().asked = Some(now);
            let _ = self.want(Wanted::SNAPSHOT);
        }
        asked
    }

    /// `None` for another command.
    pub(crate) fn incoming_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        if command != SHOW {
            return None;
        }
        let range = self.incoming().updated.clone();
        Some(match range {
            Some(range) => {
                self.log.set_branch(Some(range));
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            None => self.say(NOTHING),
        })
    }

    /// What to tell of an update that brought something in: from the commit `before` of the branch to the one `after`,
    /// with the commits of `tracking`.
    pub(crate) async fn what_came(
        &self,
        upstream: &str,
        tracking: Option<String>,
        before: &str,
        after: &str,
    ) -> Told {
        let files = self.files_between(before, after).await;
        let files = files.map_or_else(|_| "?".to_owned(), |files| files.len().to_string());
        let from = before.to_owned();
        let came = match tracking {
            Some(tracking) => {
                let read = self.read_now(move |repository| {
                    let tip = repository.rev_parse_single(tracking.as_str());
                    let tip = tip.map_err(ReadError::of)?.detach();
                    let from = gix::ObjectId::from_hex(from.as_bytes());
                    let from = from.map_err(ReadError::of)?;
                    let (commits, more) = push::outgoing(repository, tip, vec![from])?;
                    Ok((tip.to_string(), commits.len(), more))
                });
                read.await.ok()
            }
            None => None,
        };
        let (range, count) = match came {
            Some((tip, count, more)) => {
                let more = if more { "+" } else { "" };
                (format!("{before}..{tip}"), format!("{count}{more}"))
            }
            None => (format!("{before}..{after}"), "?".to_owned()),
        };
        self.updated(upstream, range, count, files)
    }

    /// The same for a branch that had no commits.
    pub(crate) fn all_came(&self, upstream: &str, after: &str) -> Told {
        self.updated(upstream, after.to_owned(), "?".into(), "?".into())
    }

    fn updated(&self, upstream: &str, range: String, count: String, files: String) -> Told {
        self.incoming().updated = Some(range);
        Told::new("git.pulled")
            .with("upstream", upstream)
            .with("count", count)
            .with("files", files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G23, GT-159: the first look fetches, then once in so many minutes; zero turns it off.
    #[test]
    fn g23_gt159_when_it_is_time_to_fetch() {
        let minutes = |minutes: u64| Some(Duration::from_secs(minutes * 60));
        assert!(is_time(None, 20));
        assert!(!is_time(minutes(19), 20));
        assert!(is_time(minutes(20), 20));
        for off in [0, -5] {
            assert!(!is_time(None, off) && !is_time(minutes(90), off));
        }
    }
}

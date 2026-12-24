//! `notifications.list` (docs/decisions/0107; review B of stage 5, findings A3 and B3): what the person was shown about
//! the third-party plugins of the project, from three places that keep it — the history of the store of notifications
//! (the plugins' own, and the question of WebCyclone about their permissions), the history of what the host of
//! plugins told the person about each plugin (the errors of its versions and files), and the card of the window that
//! shows those errors now. On the main thread: all three are in memory, at most a few hundred entries (AR-4). No other
//! notification of WebCyclone is read: they are about files, version control and the project.

use std::time::SystemTime;

use webcyclone_control_api::{
    Call, Handlers,
    changes::rfc3339,
    notifications::{
        Action, By, Notification, NotificationsList, NotificationsListAnswer,
        NotificationsListInput, Severity, refusals,
    },
};
use webcyclone_core::api::{diagnostics, errors::ApiError};
use webcyclone_ui::State;

use super::{project, shown};
use crate::permissions::PLUGINS_ASK;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<NotificationsList>(list);
}

fn list(
    cx: &mut State,
    call: &Call,
    input: NotificationsListInput,
) -> Result<NotificationsListAnswer, ApiError> {
    let app = project::of_call(cx, call)?;
    let plugins = shown::plugins_named(&app, input.plugin.as_deref(), |plugin| {
        refusals::built_in("notifications.list", plugin)
    })?;
    let locale = rust_i18n::locale().to_string();
    let mut found: Vec<(SystemTime, Notification)> = Vec::new();
    // The notifications of the store: the plugins' own, and the question about their permissions.
    for past in app.services.notifications.past(&locale) {
        let shown_one = &past.notification;
        let (by, about) = match shown::is_theirs(&app, &past.plugin) {
            true => (By::Plugin, vec![past.plugin.clone()]),
            false if shown_one.id == PLUGINS_ASK => {
                let names = past
                    .arguments
                    .iter()
                    .map(|argument| argument.value.as_str());
                let names: Vec<&str> = names.collect();
                (By::Webcyclone, named_in(&names, &plugins))
            }
            false => continue,
        };
        let about: Vec<String> = about
            .into_iter()
            .filter(|plugin| plugins.contains(plugin))
            .collect();
        if about.is_empty() {
            continue;
        }
        let actions = shown_one.actions.iter().map(|action| Action {
            title: action.title.clone(),
            command: action.command.clone(),
        });
        found.push((
            past.at,
            Notification {
                plugins: about,
                by,
                id: Some(shown_one.id.clone()),
                severity: severity(shown_one.severity),
                title: None,
                text: shown_one.text.clone(),
                time: rfc3339(past.at),
                shown: past.shown,
                actions: actions.collect(),
            },
        ));
    }
    // What the host told the person about a plugin, in the card of what does not work as it is set up.
    let on_screen = app.messages.on_screen();
    for told in app.plugins.told() {
        if !plugins.contains(&told.id) {
            continue;
        }
        found.push((
            told.at,
            Notification {
                plugins: vec![told.id.clone()],
                by: By::Webcyclone,
                id: None,
                severity: Severity::Error,
                title: Some(webcyclone_ui::messages::not_used_title()),
                text: webcyclone_ui::messages::error_line(&told.error),
                time: rfc3339(told.at),
                shown: !told.taken_back && on_screen.contains(&told.error),
                actions: Vec::new(),
            },
        ));
    }
    // The latest first; of the same second, in the order each history keeps.
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    let count = input.count() as usize;
    let truncated = found.len().saturating_sub(count) as u32;
    found.truncate(count);
    Ok(NotificationsListAnswer {
        notifications: found.into_iter().map(|(_, one)| one).collect(),
        truncated,
    })
}

/// The plugins a notification of WebCyclone names, among `plugins`: by their ids, which it writes in parentheses
/// after each name — `Word Count (acme.word-count)`, `Word Count (acme.word-count, made by an agent)`.
fn named_in(arguments: &[&str], plugins: &std::collections::BTreeSet<String>) -> Vec<String> {
    let named = plugins.iter().filter(|plugin| {
        arguments.iter().any(|argument| {
            argument.contains(&format!("({plugin})")) || argument.contains(&format!("({plugin},"))
        })
    });
    named.cloned().collect()
}

fn severity(severity: diagnostics::Severity) -> Severity {
    match severity {
        diagnostics::Severity::Error => Severity::Error,
        diagnostics::Severity::Warning => Severity::Warning,
        diagnostics::Severity::Information => Severity::Information,
        diagnostics::Severity::Hint => Severity::Hint,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// AG-2, SEC-1: the question about permissions names its plugins by their ids, as the resources of the window write
    /// them; a plugin whose id is a part of another's is not named by it.
    #[test]
    fn ag2_sec1_the_question_names_its_plugins_by_their_ids() {
        let plugins = BTreeSet::from([
            "acme.count".to_owned(),
            "acme.count-words".to_owned(),
            "acme.other".to_owned(),
        ]);
        let of_agent = rust_i18n::t!(
            "permissions.asking_of_agent",
            name = "Words",
            id = "acme.count-words"
        );
        let changed = rust_i18n::t!(
            "permissions.asking_changed_by_agent",
            name = "Other",
            id = "acme.other"
        );
        let names = format!("{of_agent}, {changed}");
        assert_eq!(
            super::named_in(&[&names], &plugins),
            vec!["acme.count-words".to_owned(), "acme.other".to_owned()]
        );
        let plain = rust_i18n::t!("permissions.asking", name = "Count", id = "acme.count");
        assert_eq!(
            super::named_in(&[&plain], &plugins),
            vec!["acme.count".to_owned()]
        );
    }
}

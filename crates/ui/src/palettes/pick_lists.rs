//! What plugins ask the window to show (GIT-4, docs/decisions/0051, 0057, 0073): a list of choices, a field for one
//! line of text, a question whether to do something. They are palettes too, over the middle of the window (`main`:
//! `crates/ui/src/pick_lists`): the list asks its plugin for the items (`pick-list-handler.items`) and takes what is
//! typed meanwhile, the pinned items first whatever is typed, then the groups in the order of the plugin; Enter runs
//! the command of the item, as a person chose it. The field runs the command of the prompt with what was typed
//! (`text`); the question runs its command only by its button (`Calls::run_confirmed`), Cancel and Escape nothing.

use webcyclone_core::{
    PickRequest, TrustLevel,
    api::{
        commands::Argument,
        errors::ApiError,
        pick_lists::PickItem,
        search::{CommandTarget, SearchTarget},
        texts::Label,
    },
    fuzzy_score,
};

use super::{Decor, Palette, Row, Target, matched};
use crate::{icons, project::Project, remedy, window::State};

/// The items of a list as its plugin answered: `None` until it did.
pub type Items = Option<Result<Vec<PickItem>, ApiError>>;

/// The title of what a plugin asks.
pub fn title(request: &PickRequest, project: &Project) -> String {
    let (plugin, key) = match request {
        PickRequest::Show { plugin, list, .. } => (plugin, &list.title_key),
        PickRequest::Ask { plugin, prompt, .. } => (plugin, &prompt.title_key),
        PickRequest::Confirm {
            plugin,
            confirmation,
            ..
        } => (plugin, &confirmation.title_key),
    };
    project.registry.text(plugin.as_str(), key, "en")
}

/// "Asked by the plugin …" when the plugin is not a part of the application: a third-party plugin does not pass for it
/// (`main`: `pick_lists/confirm.rs`, docs/decisions/0069).
pub fn asked_by(request: &PickRequest, project: &Project) -> Option<String> {
    let id = request.plugin().as_str();
    let is_third_party = project.registry.plugin(id)?.trust == TrustLevel::ThirdParty;
    is_third_party.then(|| {
        let name = project.registry.plugin_name(id, "en");
        let name = name.unwrap_or_else(|| id.to_owned());
        rust_i18n::t!("pick_list.asked_by", name = name, id = id).into_owned()
    })
}

/// The text of the empty field.
pub fn placeholder(request: &PickRequest, project: &Project) -> Option<String> {
    let (plugin, key) = match request {
        PickRequest::Show { plugin, list, .. } => (plugin, list.placeholder_key.as_ref()?),
        PickRequest::Ask { plugin, prompt, .. } => (plugin, prompt.placeholder_key.as_ref()?),
        PickRequest::Confirm { .. } => return None,
    };
    Some(project.registry.text(plugin.as_str(), key, "en"))
}

/// Asks the plugin of a list for its items, on the threads of the core; the answer comes to the palette when the
/// window polls.
pub fn ask(palette: &mut Palette, project: &Project, bell: &crate::bell::Bell) {
    let Some(PickRequest::Show { list, context, .. }) = &palette.request else {
        return;
    };
    let (answer, answered) = async_channel::bounded(1);
    palette.answered = Some(answered);
    match project.calls.pick_list_items(&list.id, context.clone()) {
        Ok(call) => {
            let bell = bell.clone();
            project.runtime.spawn(Box::pin(async move {
                let _ = answer.send(call.await).await;
                bell.ring();
            }));
        }
        Err(error) => palette.items = Some(Err(error)),
    }
}

/// The one row of a list that cannot be shown: what helps with that, when something does.
fn helps(error: &ApiError, plugin: &str, project: &Project) -> Vec<Row> {
    let helps = remedy::of(error, plugin, &project.registry).into_iter();
    helps
        .map(|helps| Row {
            label: helps.title,
            matches: Vec::new(),
            detail: None,
            keys: None,
            available: true,
            group: None,
            target: Target::Found(SearchTarget::Command(CommandTarget {
                command: helps.command.into(),
                arguments: helps.arguments,
            })),
            decor: Decor::default(),
        })
        .collect()
}

/// The rows of a list for the query: the pinned items whatever is typed, then the items that match, by groups in the
/// order of the plugin, the best match first in a group.
pub fn rows(palette: &Palette, project: &Project, query: &str) -> Vec<Row> {
    match &palette.request {
        Some(PickRequest::Show { plugin, .. }) => {
            let items = match &palette.items {
                Some(Ok(items)) => items,
                Some(Err(error)) => return helps(error, plugin.as_str(), project),
                None => return Vec::new(),
            };
            let text = |label: &Label| match label {
                Label::Data(data) => data.clone(),
                Label::Message(message) => project.registry.message(plugin.as_str(), message, "en"),
            };
            let query = query.trim();
            let mut pinned = Vec::new();
            let mut groups: Vec<Group> = Vec::new();
            for item in items {
                let label = text(&item.label);
                let icon = item.icon.as_ref();
                let icon =
                    icon.map(|icon| icons::of_plugin(&project.registry, plugin.as_str(), icon));
                let row = Row {
                    matches: matched(query, &label),
                    label,
                    detail: item.detail.clone(),
                    keys: None,
                    available: true,
                    group: None,
                    target: Target::Found(SearchTarget::Command(item.command.clone())),
                    decor: Decor {
                        icon,
                        ..Decor::default()
                    },
                };
                if item.pinned {
                    pinned.push(row);
                    continue;
                }
                let Some(score) = fuzzy_score(query, &row.label) else {
                    continue;
                };
                let heading = item
                    .group_key
                    .as_ref()
                    .map(|key| project.registry.text(plugin.as_str(), key, "en"));
                match groups.iter_mut().find(|(group, _)| *group == heading) {
                    Some((_, members)) => members.push((score, row)),
                    None => groups.push((heading, vec![(score, row)])),
                }
            }
            let mut rows = pinned;
            for (heading, mut members) in groups {
                if !query.is_empty() {
                    // Stable: of equal scores the order of the plugin.
                    members.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
                }
                for (index, (_, mut row)) in members.into_iter().enumerate() {
                    if index == 0 {
                        row.group = heading.clone();
                    }
                    rows.push(row);
                }
            }
            rows
        }
        Some(PickRequest::Confirm {
            plugin,
            confirmation,
            ..
        }) => {
            let button = |label: String, target| Row {
                label,
                matches: Vec::new(),
                detail: None,
                keys: None,
                available: true,
                group: None,
                target,
                decor: Decor::default(),
            };
            // Cancel first and highlighted: what cannot be undone is not one Enter away.
            vec![
                button(rust_i18n::t!("confirm.cancel").into_owned(), Target::Cancel),
                button(
                    project
                        .registry
                        .text(plugin.as_str(), &confirmation.confirm_key, "en"),
                    Target::Confirm,
                ),
            ]
        }
        Some(PickRequest::Ask { .. }) | None => Vec::new(),
    }
}

/// The heading of a group of a list and its items with their scores.
type Group = (Option<String>, Vec<(i32, Row)>);

/// What the palette says: the list loads, did not come, matches nothing; the question; why the answer of the prompt
/// was not taken.
pub fn note(palette: &Palette, project: &Project) -> Option<String> {
    match palette.request.as_ref()? {
        PickRequest::Show { .. } => match &palette.items {
            None => Some(rust_i18n::t!("pick_list.loading").into_owned()),
            Some(Err(error)) => {
                Some(rust_i18n::t!("pick_list.failed", reason = error.message).into_owned())
            }
            Some(Ok(items)) if items.is_empty() => {
                Some(rust_i18n::t!("pick_list.empty").into_owned())
            }
            Some(Ok(_)) => {
                let matches = palette.rows.len() > items_pinned(palette);
                (!matches && !palette.query.text.trim().is_empty())
                    .then(|| rust_i18n::t!("pick_list.nothing").into_owned())
            }
        },
        PickRequest::Ask { plugin, error, .. } => error
            .as_ref()
            .map(|error| project.registry.message(plugin.as_str(), error, "en")),
        PickRequest::Confirm {
            plugin,
            confirmation,
            texts,
            ..
        } => {
            let message = webcyclone_core::api::texts::Message {
                key: confirmation.text_key.clone(),
                arguments: texts.clone(),
            };
            Some(project.registry.message(plugin.as_str(), &message, "en"))
        }
    }
}

fn items_pinned(palette: &Palette) -> usize {
    match &palette.items {
        Some(Ok(items)) => items.iter().filter(|item| item.pinned).count(),
        _ => 0,
    }
}

/// Enter in the field of a prompt: it closes, its command gets what was typed with the arguments of the question. A
/// plugin that does not take the answer asks again. Whether the palette is a prompt.
pub fn answer(s: &mut State) -> Option<Result<(), ApiError>> {
    let palette = s.palettes.open.as_ref()?;
    let Some(PickRequest::Ask {
        prompt, arguments, ..
    }) = &palette.request
    else {
        return None;
    };
    let mut arguments = arguments.clone();
    arguments.retain(|argument| argument.name != "text");
    arguments.push(Argument::new("text", palette.query.text.as_str()));
    let command = prompt.command.clone();
    let project = s.project.as_ref()?;
    Some(project.runner.execute_by_person(command, arguments))
}

/// The answer of a question: only its button runs its command, the one way to run it (docs/decisions/0084), if the
/// question is still the one of its plugin.
pub fn confirm(palette: &Palette, project: &Project) {
    let Some(PickRequest::Confirm {
        plugin,
        confirmation,
        arguments,
        ..
    }) = &palette.request
    else {
        return;
    };
    let registry = &project.registry;
    let entry = registry.find::<webcyclone_core::api::dialogs::Confirmation>(&confirmation.id);
    if entry.is_some_and(|entry| entry.plugin == *plugin) {
        project
            .runner
            .run_confirmed(&confirmation.id, arguments.clone());
    }
}

/// Whether what the palette shows is still there: a list, a prompt or a question goes with its plugin.
pub fn still_there(palette: &Palette, project: &Project) -> bool {
    use webcyclone_core::api::{dialogs, pick_lists};
    let registry = &project.registry;
    match &palette.request {
        Some(PickRequest::Show { plugin, list, .. }) => registry
            .find::<pick_lists::PickList>(&list.id)
            .is_some_and(|entry| entry.plugin == *plugin),
        Some(PickRequest::Ask { plugin, prompt, .. }) => registry
            .find::<dialogs::TextPrompt>(&prompt.id)
            .is_some_and(|entry| entry.plugin == *plugin),
        Some(PickRequest::Confirm {
            plugin,
            confirmation,
            ..
        }) => registry
            .find::<dialogs::Confirmation>(&confirmation.id)
            .is_some_and(|entry| entry.plugin == *plugin),
        None => true,
    }
}

/// The item of a list as a command a person chose.
pub fn command_of(target: &CommandTarget) -> (String, Vec<Argument>) {
    (target.command.clone(), target.arguments.clone())
}

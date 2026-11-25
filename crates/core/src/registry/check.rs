//! What a contribution must satisfy to get into the registry.

use std::collections::BTreeSet;

use super::{
    PluginRecord,
    tables::{Contributed as _, Tables},
};
use crate::{
    api::{
        Handlers, commands::Parameter, downloads::Download, errors::ApiError,
        languages::LanguageProvider, manifest::Contribution,
    },
    error::ErrorCode,
    id::{self, PluginId},
    languages::LANGUAGES,
    point::{ExtensionPoint, TrustLevel},
};

/// The id the plugin gave the contribution.
fn key(contribution: &Contribution) -> Option<&str> {
    match contribution {
        Contribution::Command(command) => command.key(),
        Contribution::KeyBinding(binding) => binding.key(),
        Contribution::Setting(setting) => setting.key(),
        Contribution::ToolWindow(window) => window.key(),
        Contribution::Theme(theme) => theme.key(),
        Contribution::DocumentListener(listener) => listener.key(),
        Contribution::ProjectListener(listener) => listener.key(),
        Contribution::LanguageProvider(provider) => provider.key(),
        Contribution::SearchSource(source) => source.key(),
        Contribution::StatusItem(item) => item.key(),
        Contribution::Notification(notification) => notification.key(),
        Contribution::BackgroundTask(task) => task.key(),
        Contribution::Process(process) => process.key(),
        Contribution::Download(download) => download.key(),
    }
}

/// The keys of the texts the contribution shows.
fn text_keys(contribution: &Contribution) -> Vec<&str> {
    match contribution {
        Contribution::Command(command) => vec![&command.title_key],
        Contribution::Setting(setting) => vec![&setting.description_key],
        Contribution::ToolWindow(window) => vec![&window.title_key],
        Contribution::Theme(theme) => vec![&theme.name_key],
        Contribution::Notification(notification) => {
            let titles = notification.actions.iter().map(|action| &action.title_key);
            let keys = std::iter::once(&notification.text_key).chain(titles);
            keys.map(String::as_str).collect()
        }
        Contribution::KeyBinding(_)
        | Contribution::DocumentListener(_)
        | Contribution::ProjectListener(_)
        | Contribution::LanguageProvider(_)
        | Contribution::SearchSource(_)
        | Contribution::StatusItem(_)
        | Contribution::BackgroundTask(_)
        | Contribution::Process(_)
        | Contribution::Download(_) => Vec::new(),
    }
}

/// `plugin themes, command themes.toggle`
fn place(plugin: &PluginId, contribution: &Contribution) -> String {
    let what = match contribution {
        Contribution::Command(command) => format!("command {}", command.id),
        Contribution::KeyBinding(binding) => {
            format!("key binding {} of {}", binding.keys, binding.command)
        }
        Contribution::Setting(setting) => format!("setting {}", setting.key),
        Contribution::ToolWindow(window) => format!("tool window {}", window.id),
        Contribution::Theme(theme) => format!("theme {}", theme.id),
        Contribution::DocumentListener(_) => "document listener".to_owned(),
        Contribution::ProjectListener(_) => "project listener".to_owned(),
        Contribution::LanguageProvider(provider) => format!("language provider {}", provider.id),
        Contribution::SearchSource(source) => format!("search source {}", source.id),
        Contribution::StatusItem(item) => format!("status item {}", item.id),
        Contribution::Notification(notification) => format!("notification {}", notification.id),
        Contribution::BackgroundTask(task) => format!("background task {}", task.id),
        Contribution::Process(process) => format!("process {}", process.id),
        Contribution::Download(download) => format!("download {}", download.id),
    };
    format!("plugin {plugin}, {what}")
}

pub(super) fn trust(
    record: &PluginRecord,
    contribution: &Contribution,
    required_trust: fn(ExtensionPoint) -> TrustLevel,
) -> Result<(), ApiError> {
    let point = ExtensionPoint::of(contribution);
    let required = required_trust(point);
    if record.info.trust >= required {
        return Ok(());
    }
    Err(ErrorCode::ContributionTrust.error(
        place(&record.info.id, contribution),
        format!(
            "a {} plugin contributes to the point \"{point}\"",
            record.info.trust
        ),
        format!("a {required} plugin"),
        "remove the contribution: the point is not open to plugins of this trust level",
    ))
}

/// The ids of the contributions of one plugin can never be the ids of another one.
pub(super) fn namespace<'a>(
    mut plugins: impl Iterator<Item = &'a PluginId>,
    plugin: &PluginId,
) -> Result<(), ApiError> {
    let overlapping = plugins.find(|other| {
        id::is_in_namespace(plugin.as_str(), other.as_str())
            || id::is_in_namespace(other.as_str(), plugin.as_str())
    });
    let Some(other) = overlapping else {
        return Ok(());
    };
    Err(ErrorCode::PluginNamespace.error(
        format!("plugin {plugin}"),
        format!("the ids of its contributions could be the ones of the plugin {other}"),
        "an id that does not continue the id of another plugin, nor the other way round",
        format!("change the id in the manifest or remove the plugin {other}"),
    ))
}

/// The contribution itself, whatever else is in the registry.
pub(super) fn content(record: &PluginRecord, contribution: &Contribution) -> Result<(), ApiError> {
    let plugin = &record.info.id;
    if let Some(key) = key(contribution) {
        if !id::is_valid(key) {
            return Err(invalid_id(plugin, contribution, key));
        }
        if !id::is_in_namespace(key, plugin.as_str()) {
            return Err(ErrorCode::ContributionForeignId.error(
                place(plugin, contribution),
                format!("`{key}` does not belong to the plugin"),
                format!("an id that starts with `{plugin}.`"),
                format!("name it `{plugin}.{key}` or similar"),
            ));
        }
    }
    for key in text_keys(contribution) {
        text(record, &place(plugin, contribution), key)?;
    }
    if let Some((has, handler)) = handler(&record.handlers, contribution)
        && !has
    {
        return Err(missing_handler(plugin, contribution, handler));
    }

    match contribution {
        Contribution::Command(command) => parameters(plugin, contribution, &command.parameters),
        Contribution::KeyBinding(binding) if !id::is_valid(&binding.command) => {
            Err(invalid_id(plugin, contribution, &binding.command))
        }
        Contribution::Setting(setting) if setting.default.kind() != setting.kind => {
            Err(ErrorCode::SettingsDefaultKind.error(
                place(plugin, contribution),
                format!("the default value has the kind {}", setting.default.kind()),
                format!("a value of the kind {}", setting.kind),
                "make `kind` and `default` agree",
            ))
        }
        Contribution::LanguageProvider(provider) => {
            language_provider(&place(plugin, contribution), provider)
        }
        Contribution::Notification(notification) => {
            let mut commands = notification.actions.iter().map(|action| &action.command);
            match commands.find(|command| !id::is_valid(command)) {
                Some(command) => Err(invalid_id(plugin, contribution, command)),
                None => Ok(()),
            }
        }
        Contribution::Download(content) => download(&place(plugin, contribution), content),
        Contribution::DocumentListener(listener) => {
            languages(&place(plugin, contribution), &listener.languages)
        }
        Contribution::KeyBinding(_)
        | Contribution::Setting(_)
        | Contribution::ToolWindow(_)
        | Contribution::Theme(_)
        | Contribution::ProjectListener(_)
        | Contribution::SearchSource(_)
        | Contribution::StatusItem(_)
        | Contribution::BackgroundTask(_)
        | Contribution::Process(_) => Ok(()),
    }
}

/// Whether the plugin has the handler that the contribution needs, and the name of it.
fn handler(handlers: &Handlers, contribution: &Contribution) -> Option<(bool, &'static str)> {
    Some(match contribution {
        Contribution::Command(_) => (handlers.command_handler.is_some(), "command-handler"),
        Contribution::ToolWindow(_) => (
            handlers.tool_window_handler.is_some(),
            "tool-window-handler",
        ),
        Contribution::DocumentListener(_) => {
            (handlers.document_handler.is_some(), "document-handler")
        }
        Contribution::ProjectListener(_) => (handlers.project_handler.is_some(), "project-handler"),
        // Without features it only publishes diagnostics.
        Contribution::LanguageProvider(provider) if !provider.features.is_empty() => {
            (handlers.language_handler.is_some(), "language-handler")
        }
        Contribution::SearchSource(_) => (handlers.search_handler.is_some(), "search-handler"),
        Contribution::BackgroundTask(_) => {
            (handlers.background_handler.is_some(), "background-handler")
        }
        Contribution::KeyBinding(_)
        | Contribution::Setting(_)
        | Contribution::Theme(_)
        | Contribution::LanguageProvider(_)
        | Contribution::StatusItem(_)
        | Contribution::Notification(_)
        | Contribution::Process(_)
        | Contribution::Download(_) => return None,
    })
}

fn parameters(
    plugin: &PluginId,
    contribution: &Contribution,
    parameters: &[Parameter],
) -> Result<(), ApiError> {
    let mut names = BTreeSet::new();
    for parameter in parameters {
        if parameter.name.trim().is_empty() {
            return Err(ErrorCode::CommandsInvalidParameter.error(
                place(plugin, contribution),
                "a parameter has no name",
                "a name for each parameter",
                "name the parameter in the manifest",
            ));
        }
        if !names.insert(&parameter.name) {
            return Err(ErrorCode::CommandsDuplicateParameter.error(
                place(plugin, contribution),
                format!("the parameter `{}` is listed twice", parameter.name),
                "parameters with different names",
                "rename or remove one of them",
            ));
        }
    }
    Ok(())
}

/// The languages are the ones of `documents.wit`: with another name nothing would ever happen.
fn languages(place: &str, languages: &[String]) -> Result<(), ApiError> {
    let unknown = languages
        .iter()
        .find(|language| !LANGUAGES.contains(&language.as_str()));
    match unknown {
        Some(language) => Err(ErrorCode::LanguagesUnknown.error(
            place,
            format!("there is no language `{language}`"),
            format!("one of {}", LANGUAGES.join(", ")),
            "correct the name in the manifest",
        )),
        None => Ok(()),
    }
}

fn language_provider(place: &str, provider: &LanguageProvider) -> Result<(), ApiError> {
    languages(place, &provider.languages)?;
    let invalid = |message: String, expected: &str, fix: &str| {
        Err(ErrorCode::LanguagesInvalidProvider.error(place, message, expected, fix))
    };
    if provider.languages.is_empty() {
        return invalid(
            "the provider has no languages".to_owned(),
            "at least one language",
            "name the languages of the provider in the manifest",
        );
    }
    let mut triggers = provider
        .completion_triggers
        .iter()
        .chain(&provider.signature_triggers);
    match triggers.find(|trigger| trigger.chars().count() != 1) {
        Some(trigger) => invalid(
            format!("the trigger `{trigger}` is not one character"),
            "one character for each trigger",
            "correct the triggers in the manifest",
        ),
        None => Ok(()),
    }
}

/// SEC-3: the place is pinned, so is the content.
fn download(place: &str, download: &Download) -> Result<(), ApiError> {
    let invalid = |message: String, expected: &str, fix: &str| {
        Err(ErrorCode::DownloadsInvalid.error(place, message, expected, fix))
    };
    if !download.url.starts_with("https://") {
        return invalid(
            format!("`{}` is not a secure address", download.url),
            "an address that starts with `https://`",
            "give the address the file is served from over https",
        );
    }
    let is_base64 = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/';
    let digits = download.sha512.strip_suffix("==");
    if !digits.is_some_and(|digits| digits.len() == 86 && digits.bytes().all(is_base64)) {
        return invalid(
            format!("`{}` is not a sha512", download.sha512),
            "64 bytes in base64: 88 characters, the last two of them `==`",
            "copy `dist.integrity` of the package without `sha512-`",
        );
    }
    Ok(())
}

/// What the user sees is there in English, and there is something to see in every language.
pub(super) fn text(record: &PluginRecord, place: &str, key: &str) -> Result<(), ApiError> {
    if !record.strings.has_english(key) {
        return Err(ErrorCode::StringsMissingText.error(
            place,
            format!("there is no English text `{key}`"),
            "a key that is in the string resource `en` of the plugin",
            "add the text to the resource or correct the key",
        ));
    }
    match record.strings.blank_in(key) {
        Some(locale) => Err(ErrorCode::StringsMissingText.error(
            format!("{place}, strings `{locale}`"),
            format!("the text `{key}` is empty"),
            "a text with at least one visible character",
            "write the text or correct the key",
        )),
        None => Ok(()),
    }
}

fn invalid_id(plugin: &PluginId, contribution: &Contribution, id: &str) -> ApiError {
    ErrorCode::ContributionInvalidId.error(
        place(plugin, contribution),
        format!("`{id}` is not an id"),
        "segments joined with dots; a segment is lowercase letters, digits and single dashes",
        format!("change the id, for example `{plugin}.greet`"),
    )
}

fn missing_handler(plugin: &PluginId, contribution: &Contribution, handler: &str) -> ApiError {
    ErrorCode::PluginMissingHandler.error(
        place(plugin, contribution),
        format!("the plugin has no {handler}"),
        format!("a plugin that implements {handler}"),
        "add the handler to the plugin or remove the contribution",
    )
}

/// No contribution in the registry has the same id in the same point.
pub(super) fn unique(
    tables: &Tables,
    record: &PluginRecord,
    contribution: &Contribution,
) -> Result<(), ApiError> {
    let point = ExtensionPoint::of(contribution);
    let owner = key(contribution).and_then(|key| tables.owner(point, key));
    match owner {
        Some(owner) => Err(duplicate(&record.info.id, contribution, &owner)),
        None => Ok(()),
    }
}

/// No contribution listed earlier in the manifest has the same id in the same point.
pub(super) fn unique_in_manifest<'a>(
    keys: &mut BTreeSet<(ExtensionPoint, &'a str)>,
    plugin: &PluginId,
    contribution: &'a Contribution,
) -> Result<(), ApiError> {
    match key(contribution) {
        Some(key) if !keys.insert((ExtensionPoint::of(contribution), key)) => {
            Err(duplicate(plugin, contribution, plugin))
        }
        _ => Ok(()),
    }
}

fn duplicate(plugin: &PluginId, contribution: &Contribution, owner: &PluginId) -> ApiError {
    ErrorCode::ContributionDuplicate.error(
        place(plugin, contribution),
        format!("the plugin {owner} already contributes this id"),
        "an id that is not taken in the extension point",
        "choose another id",
    )
}

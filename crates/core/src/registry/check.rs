//! What a contribution must satisfy to get into the registry.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    PluginCode, PluginInfo, PluginRecord,
    tables::{Contributed as _, Stored as _, Tables},
};
use crate::{
    api::{
        Handlers,
        commands::{Command, Parameter},
        downloads::Download,
        errors::ApiError,
        icons::Icon,
        language_servers::{LanguageServer, ProgramPlace, ServerProgram},
        languages::{Delimiters, Feature, Grammar, Language, LanguageProvider},
        manifest::{
            ActivationEvent, Contribution, FileScope, Implementation, Manifest, Permissions,
        },
        menus::{Menu, MenuItem, TitleItem},
        settings::Setting,
        tool_windows::{ContentKind, NativeContent, TableContent, ToolWindow, WindowAction},
        values::ValueKind,
        vcs::VcsProvider,
    },
    commands::is_action,
    condition::CORE_CONTEXT_KEYS,
    error::ErrorCode,
    id::{self, PluginId},
    languages::{LANGUAGES, PLAIN_TEXT, language_of},
    point::{ExtensionPoint, TrustLevel, contribution_trust},
    vcs,
};

/// The id the plugin gave the contribution.
fn key(contribution: &Contribution) -> Option<&str> {
    match contribution {
        Contribution::Command(command) => command.key(),
        Contribution::KeyBinding(binding) => binding.key(),
        Contribution::Setting(setting) => setting.key(),
        Contribution::ToolWindow(window) => window.key(),
        Contribution::Theme(theme) => theme.key(),
        Contribution::MenuItem(item) => item.key(),
        Contribution::DocumentListener(listener) => listener.key(),
        Contribution::ProjectListener(listener) => listener.key(),
        Contribution::LanguageProvider(provider) => provider.key(),
        Contribution::SearchSource(source) => source.key(),
        Contribution::StatusItem(item) => item.key(),
        Contribution::Notification(notification) => notification.key(),
        Contribution::BackgroundTask(task) => task.key(),
        Contribution::Process(process) => process.key(),
        Contribution::Download(download) => download.key(),
        Contribution::EditorView(view) => view.key(),
        Contribution::VcsProvider(provider) => provider.key(),
        Contribution::PickList(list) => list.key(),
        Contribution::TextPrompt(prompt) => prompt.key(),
        Contribution::TerminalProvider(provider) => provider.key(),
        Contribution::Confirmation(confirmation) => confirmation.key(),
        Contribution::Language(language) => language.key(),
        Contribution::LanguageServer(server) => server.key(),
        Contribution::DecorationSource(source) => source.key(),
    }
}

/// The keys of the texts the contribution shows.
fn text_keys(contribution: &Contribution) -> Vec<&str> {
    match contribution {
        Contribution::Command(command) => vec![&command.title_key],
        Contribution::Setting(setting) => {
            let titles = setting.choices.iter().map(|choice| &choice.title_key);
            let keys = std::iter::once(&setting.description_key).chain(titles);
            keys.map(String::as_str).collect()
        }
        Contribution::ToolWindow(window) => {
            let columns = match &window.content {
                ContentKind::Table(table) => table.columns.iter().collect(),
                _ => Vec::new(),
            };
            let titles = columns.into_iter().map(|column| &column.title_key);
            let keys = std::iter::once(&window.title_key).chain(titles);
            keys.map(String::as_str).collect()
        }
        Contribution::Theme(theme) => vec![&theme.name_key],
        Contribution::StatusItem(item) => {
            let initial = item.initial.iter();
            let texts =
                initial.flat_map(|status| std::iter::once(&status.text).chain(&status.tooltip));
            texts.map(|text| text.key.as_str()).collect()
        }
        Contribution::Confirmation(confirmation) => vec![
            &confirmation.title_key,
            &confirmation.text_key,
            &confirmation.confirm_key,
        ],
        Contribution::Language(language) => vec![&language.name_key],
        Contribution::LanguageServer(server) => vec![&server.title_key],
        Contribution::Notification(notification) => {
            let titles = notification.actions.iter().map(|action| &action.title_key);
            let keys = std::iter::once(&notification.text_key).chain(titles);
            keys.map(String::as_str).collect()
        }
        Contribution::PickList(list) => {
            let placeholder = list.placeholder_key.iter();
            let keys = std::iter::once(&list.title_key).chain(placeholder);
            keys.map(String::as_str).collect()
        }
        Contribution::TextPrompt(prompt) => {
            let placeholder = prompt.placeholder_key.iter();
            let keys = std::iter::once(&prompt.title_key).chain(placeholder);
            keys.map(String::as_str).collect()
        }
        Contribution::KeyBinding(_)
        | Contribution::MenuItem(_)
        | Contribution::DocumentListener(_)
        | Contribution::ProjectListener(_)
        | Contribution::LanguageProvider(_)
        | Contribution::SearchSource(_)
        | Contribution::BackgroundTask(_)
        | Contribution::Process(_)
        | Contribution::Download(_)
        | Contribution::EditorView(_)
        | Contribution::VcsProvider(_)
        | Contribution::TerminalProvider(_)
        | Contribution::DecorationSource(_) => Vec::new(),
    }
}

/// The ones of [`text_keys`] that are titles. The others are texts of their own, which may have several lines: the
/// description of a setting, the question of a confirmation, the text of a notification, a tooltip. A key that is both is
/// a title here too.
fn title_keys(contribution: &Contribution) -> Vec<&str> {
    match contribution {
        Contribution::Setting(setting) => {
            let titles = setting.choices.iter().map(|choice| &choice.title_key);
            titles.map(String::as_str).collect()
        }
        Contribution::Confirmation(confirmation) => {
            vec![&confirmation.title_key, &confirmation.confirm_key]
        }
        Contribution::Notification(notification) => {
            let titles = notification.actions.iter().map(|action| &action.title_key);
            titles.map(String::as_str).collect()
        }
        Contribution::StatusItem(item) => {
            let initial = item.initial.iter();
            initial.map(|status| status.text.key.as_str()).collect()
        }
        _ => text_keys(contribution),
    }
}

/// The titles of a third-party plugin — of its commands, windows, buttons, columns — are one short line in every
/// language (PL-15, PL-16, docs/decisions/0216): a menu, a stripe or a question is not theirs to fill.
fn titles(record: &PluginRecord, contribution: &Contribution) -> Result<(), ApiError> {
    if record.info.trust != TrustLevel::ThirdParty {
        return Ok(());
    }
    for key in title_keys(contribution) {
        for (locale, title) in record.strings.in_every_language(key) {
            let Some(problem) = crate::shown::title_problem(title) else {
                continue;
            };
            let place = place(&record.info.id, contribution);
            return Err(ErrorCode::StringsInvalidTitle.error(
                format!("{place}, strings `{locale}`"),
                format!("the text `{key}` is not a title: {problem}"),
                format!(
                    "one line of at most {} characters without control characters and marks of direction",
                    crate::shown::SHOWN_TITLE
                ),
                "write a short title; what needs more words is a description",
            ));
        }
    }
    Ok(())
}

/// The icons a contribution names.
fn icons(contribution: &Contribution) -> Vec<&Icon> {
    match contribution {
        Contribution::ToolWindow(window) => {
            let buttons = window.actions.iter().map(|action| &action.icon);
            window.icon.iter().chain(buttons).collect()
        }
        Contribution::StatusItem(item) => {
            let initial = item.initial.iter();
            initial.flat_map(|status| &status.icon).collect()
        }
        _ => Vec::new(),
    }
}

/// A picture is named as a file of the folder of the pictures of a third-party plugin (docs/decisions/0216, section 5):
/// a built-in plugin has no folder. Whether the file is there the reader of `plugin.toml` says.
fn pictures(record: &PluginRecord, contribution: &Contribution) -> Result<(), ApiError> {
    for icon in icons(contribution) {
        let Icon::Picture(path) = icon else { continue };
        let is_third_party = record.info.trust == TrustLevel::ThirdParty;
        if is_third_party && crate::pictures::is_picture_path(path) {
            continue;
        }
        return Err(ErrorCode::IconsInvalidPicture.error(
            place(&record.info.id, contribution),
            format!("`{}` is not a picture of the plugin", path.escape_debug()),
            "a file `.svg` in the folder `icons` of a third-party plugin: `icons/words.svg`",
            "put the picture into `icons/` of the folder of the plugin and name it so",
        ));
    }
    Ok(())
}

/// How many contributions of a kind a third-party plugin may have (PL-16, docs/decisions/0216): more of them are no use
/// to a person and take the place of everything else — a stripe full of windows, a menu longer than the screen.
/// Contributions for built-in plugins only have no number here: the level of trust refuses them.
pub fn most_contributions(point: ExtensionPoint) -> usize {
    match point {
        ExtensionPoint::StatusItems => 5,
        ExtensionPoint::ToolWindows | ExtensionPoint::SearchSources => 10,
        ExtensionPoint::DocumentListeners
        | ExtensionPoint::ProjectListeners
        | ExtensionPoint::LanguageProviders
        | ExtensionPoint::LanguageServers => 20,
        ExtensionPoint::Languages | ExtensionPoint::DecorationSources => 50,
        ExtensionPoint::Themes
        | ExtensionPoint::Processes
        | ExtensionPoint::PickLists
        | ExtensionPoint::TextPrompts
        | ExtensionPoint::Confirmations => 100,
        ExtensionPoint::MenuItems | ExtensionPoint::Notifications => 200,
        ExtensionPoint::Settings => 500,
        ExtensionPoint::Commands => 1_000,
        // The ones past `MAX_KEY_BINDINGS` are not registered and each is a problem that is told: not without end.
        ExtensionPoint::KeyBindings => 2_000,
        ExtensionPoint::BackgroundTasks
        | ExtensionPoint::Downloads
        | ExtensionPoint::EditorViews
        | ExtensionPoint::VcsProviders
        | ExtensionPoint::TerminalProviders => usize::MAX,
    }
}

/// How many items of a third-party plugin one menu has.
pub const MOST_IN_A_MENU: usize = 30;

/// The lists in a contribution of a third-party plugin: what they are of, how many there are, how many may be.
fn parts(contribution: &Contribution) -> Vec<(&'static str, usize, usize)> {
    match contribution {
        Contribution::Command(command) => vec![("parameters", command.parameters.len(), 100)],
        Contribution::Setting(setting) => vec![("choices", setting.choices.len(), 500)],
        Contribution::ToolWindow(window) => {
            let columns = match &window.content {
                ContentKind::Table(table) => table.columns.len(),
                _ => 0,
            };
            vec![
                ("buttons", window.actions.len(), 10),
                ("columns", columns, 50),
            ]
        }
        Contribution::Notification(notification) => {
            vec![("buttons", notification.actions.len(), 4)]
        }
        Contribution::Language(language) => vec![
            ("extensions", language.extensions.len(), 200),
            ("names of files", language.file_names.len(), 200),
            ("brackets", language.brackets.len(), 50),
            (
                "pairs that close by themselves",
                language.auto_closing.len(),
                50,
            ),
        ],
        _ => Vec::new(),
    }
}

/// A third-party plugin with more contributions of a kind, or longer lists in one, than a person can use is refused
/// ([`most_contributions`]).
pub(super) fn too_many(plugin: &PluginId, contributions: &[Contribution]) -> Result<(), ApiError> {
    let refused = |place: String, what: String, count: usize, most: usize| {
        Err(ErrorCode::ContributionTooMany.error(
            place,
            format!("the plugin has {count} {what}"),
            format!("at most {most}"),
            "keep the ones people use; what depends on data is an item of a list or of a window, not a contribution",
        ))
    };
    let mut counts = BTreeMap::<ExtensionPoint, usize>::new();
    let mut menus: Vec<(&Menu, usize)> = Vec::new();
    for contribution in contributions {
        let point = ExtensionPoint::of(contribution);
        let count = counts.entry(point).or_default();
        *count += 1;
        let most = most_contributions(point);
        if *count > most {
            let count = contributions
                .iter()
                .filter(|other| ExtensionPoint::of(other) == point)
                .count();
            return refused(place(plugin, contribution), point.to_string(), count, most);
        }
        if let Contribution::MenuItem(item) = contribution {
            let count = match menus.iter_mut().find(|(menu, _)| **menu == item.menu) {
                Some((_, count)) => {
                    *count += 1;
                    *count
                }
                None => {
                    menus.push((&item.menu, 1));
                    1
                }
            };
            if count > MOST_IN_A_MENU {
                let what = "items or more in one menu".to_owned();
                return refused(place(plugin, contribution), what, count, MOST_IN_A_MENU);
            }
        }
        for (what, count, most) in parts(contribution) {
            if count > most {
                return refused(place(plugin, contribution), what.to_owned(), count, most);
            }
        }
    }
    Ok(())
}

/// `plugin themes, command themes.toggle`: how the errors of the registry name a contribution, so that the
/// reader of `plugin.toml` puts them at its line (`crate::contribution_place`).
pub(super) fn place(plugin: &PluginId, contribution: &Contribution) -> String {
    let what = match contribution {
        Contribution::Command(command) => format!("command {}", command.id),
        Contribution::KeyBinding(binding) => {
            format!("key binding {} of {}", binding.keys, binding.command)
        }
        Contribution::Setting(setting) => format!("setting {}", setting.key),
        Contribution::ToolWindow(window) => format!("tool window {}", window.id),
        Contribution::Theme(theme) => format!("theme {}", theme.id),
        Contribution::MenuItem(item) => format!("menu item of {}", item.command),
        Contribution::DocumentListener(_) => "document listener".to_owned(),
        Contribution::ProjectListener(_) => "project listener".to_owned(),
        Contribution::LanguageProvider(provider) => format!("language provider {}", provider.id),
        Contribution::SearchSource(source) => format!("search source {}", source.id),
        Contribution::StatusItem(item) => format!("status item {}", item.id),
        Contribution::Notification(notification) => format!("notification {}", notification.id),
        Contribution::BackgroundTask(task) => format!("background task {}", task.id),
        Contribution::Process(process) => format!("process {}", process.id),
        Contribution::Download(download) => format!("download {}", download.id),
        Contribution::EditorView(view) => format!("editor view {}", view.id),
        Contribution::VcsProvider(provider) => format!("version control {}", provider.id),
        Contribution::PickList(list) => format!("pick list {}", list.id),
        Contribution::TextPrompt(prompt) => format!("text prompt {}", prompt.id),
        Contribution::TerminalProvider(provider) => format!("terminal provider {}", provider.id),
        Contribution::Confirmation(confirmation) => format!("confirmation {}", confirmation.id),
        Contribution::Language(language) => format!("language {}", language.id),
        Contribution::LanguageServer(server) => format!("language server {}", server.id),
        Contribution::DecorationSource(source) => format!("decoration source {}", source.id),
    };
    format!("plugin {plugin}, {what}")
}

pub(super) fn trust(
    record: &PluginRecord,
    contribution: &Contribution,
    required_trust: fn(ExtensionPoint) -> TrustLevel,
) -> Result<(), ApiError> {
    let point = ExtensionPoint::of(contribution);
    let required = required_trust(point).max(contribution_trust(contribution));
    if record.info.trust >= required {
        return Ok(());
    }
    let what = match contribution {
        Contribution::ToolWindow(_) if required_trust(point) < required => {
            "a tool window that the plugin draws itself".to_owned()
        }
        Contribution::LanguageProvider(_) if required_trust(point) < required => {
            "a language provider with features other than code-actions".to_owned()
        }
        _ => format!("to the point \"{point}\""),
    };
    Err(ErrorCode::ContributionTrust.error(
        place(&record.info.id, contribution),
        format!("a {} plugin contributes {what}", record.info.trust),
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
    // The id of a language is a name of its own, such as `toml`: `language`.
    let key = key(contribution).filter(|_| !matches!(contribution, Contribution::Language(_)));
    if let Some(key) = key {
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
    titles(record, contribution)?;
    pictures(record, contribution)?;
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
        Contribution::Setting(setting) => values(&place(plugin, contribution), setting),
        Contribution::MenuItem(item) if !id::is_valid(&item.command) => {
            Err(invalid_id(plugin, contribution, &item.command))
        }
        Contribution::MenuItem(MenuItem {
            menu: Menu::ToolWindow(window) | Menu::ToolWindowTitle(TitleItem { window, .. }),
            ..
        }) if !id::is_valid(window) => Err(invalid_id(plugin, contribution, window)),
        Contribution::LanguageProvider(provider) => {
            language_provider(&place(plugin, contribution), provider)
        }
        Contribution::StatusItem(item) => {
            let command = item
                .initial
                .as_ref()
                .and_then(|status| status.command.as_ref());
            match command.filter(|command| !id::is_valid(command)) {
                Some(command) => Err(invalid_id(plugin, contribution, command)),
                None => Ok(()),
            }
        }
        Contribution::Language(language) => language_itself(&place(plugin, contribution), language),
        Contribution::LanguageServer(server) => {
            let place = place(plugin, contribution);
            language_server(&place, server)?;
            shown_name(record, &format!("{place}, title-key"), &server.title_key)
        }
        Contribution::Notification(notification) => {
            let mut commands = notification.actions.iter().map(|action| &action.command);
            match commands.find(|command| !id::is_valid(command)) {
                Some(command) => Err(invalid_id(plugin, contribution, command)),
                None => Ok(()),
            }
        }
        Contribution::Download(content) => download(&place(plugin, contribution), content),
        Contribution::ToolWindow(window) => tool_window(plugin, contribution, window),
        Contribution::VcsProvider(provider) => ignored(&place(plugin, contribution), provider),
        Contribution::KeyBinding(_)
        | Contribution::MenuItem(_)
        | Contribution::Theme(_)
        | Contribution::ProjectListener(_)
        | Contribution::DocumentListener(_)
        | Contribution::SearchSource(_)
        | Contribution::BackgroundTask(_)
        | Contribution::Process(_)
        | Contribution::EditorView(_)
        | Contribution::PickList(_)
        | Contribution::TextPrompt(_)
        | Contribution::TerminalProvider(_)
        | Contribution::Confirmation(_)
        | Contribution::DecorationSource(_) => Ok(()),
    }
}

/// The commands of the buttons are ids; the key context of a window that the plugin draws is not one of the
/// core.
fn tool_window(
    plugin: &PluginId,
    contribution: &Contribution,
    window: &ToolWindow,
) -> Result<(), ApiError> {
    let commands = window.actions.iter();
    let mut commands = commands.map(|WindowAction { command, .. }| command);
    if let Some(command) = commands.find(|command| !id::is_valid(command)) {
        return Err(invalid_id(plugin, contribution, command));
    }
    if let ContentKind::Table(table) = &window.content {
        return columns(&place(plugin, contribution), table);
    }
    let ContentKind::Native(NativeContent {
        key_context: Some(key),
    }) = &window.content
    else {
        return Ok(());
    };
    let is_name = id::is_valid(key) && !key.contains('.');
    if is_name && !CORE_CONTEXT_KEYS.contains(&key.as_str()) {
        return Ok(());
    }
    Err(ErrorCode::ToolWindowsInvalidKeyContext.error(
        place(plugin, contribution),
        match is_name {
            true => format!("`{key}` is a context key of the core"),
            false => format!("`{key}` is not a name of a context key"),
        },
        "lowercase letters, digits and single dashes, not a key of the core such as `editor`",
        "name the key after what the window is, such as `terminal`",
    ))
}

/// The patterns of what the core does not tell the provider about (`vcs.wit`).
fn ignored(place: &str, provider: &VcsProvider) -> Result<(), ApiError> {
    let invalid = provider
        .ignored
        .iter()
        .find(|pattern| !vcs::is_pattern(pattern));
    match invalid {
        Some(pattern) => Err(ErrorCode::VcsInvalidProvider.error(
            place,
            format!("`{pattern}` is not a pattern of a path"),
            "a path relative to the directory with `/` between the names, `*` only at the start, \
             `/` at the end for a directory, `!` before it to take a path back",
            "correct the pattern in the manifest",
        )),
        None => Ok(()),
    }
}

/// The name of a feature whose questions go to `code-insight-handler`, which only built-in plugins have.
fn of_code_insight(feature: &Feature) -> Option<&'static str> {
    match feature {
        Feature::DocumentHighlights => Some("document-highlights"),
        Feature::CompletionStops => Some("completion-stops"),
        Feature::InlayHints => Some("inlay-hints"),
        Feature::CallHierarchy => Some("call-hierarchy"),
        Feature::TypeHierarchy => Some("type-hierarchy"),
        Feature::CodeActionPreviews => Some("code-action-previews"),
        Feature::Members => Some("members"),
        Feature::SourceDefinitions => Some("source-definitions"),
        _ => None,
    }
}

/// Whether the plugin has the handler that the contribution needs, and the name of it.
fn handler(handlers: &Handlers, contribution: &Contribution) -> Option<(bool, &'static str)> {
    Some(match contribution {
        Contribution::Command(_) => (handlers.command_handler.is_some(), "command-handler"),
        // The plugin draws it: there is no content to ask for.
        Contribution::ToolWindow(ToolWindow {
            content: ContentKind::Native(_),
            ..
        }) => return None,
        Contribution::ToolWindow(_) => (
            handlers.tool_window_handler.is_some(),
            "tool-window-handler",
        ),
        Contribution::VcsProvider(_) => (handlers.vcs_handler.is_some(), "vcs-handler"),
        Contribution::PickList(_) => (handlers.pick_list_handler.is_some(), "pick-list-handler"),
        Contribution::TerminalProvider(_) => {
            (handlers.terminal_handler.is_some(), "terminal-handler")
        }
        Contribution::DocumentListener(_) => {
            (handlers.document_handler.is_some(), "document-handler")
        }
        Contribution::ProjectListener(_) => (handlers.project_handler.is_some(), "project-handler"),
        // Without features it only publishes diagnostics.
        Contribution::LanguageProvider(provider) if !provider.features.is_empty() => {
            let needs_insight = provider.features.iter().find_map(of_code_insight);
            match needs_insight.is_some() && handlers.language_handler.is_some() {
                true => (
                    handlers.code_insight_handler.is_some(),
                    "code-insight-handler",
                ),
                false => (handlers.language_handler.is_some(), "language-handler"),
            }
        }
        Contribution::SearchSource(_) => (handlers.search_handler.is_some(), "search-handler"),
        Contribution::BackgroundTask(_) => {
            (handlers.background_handler.is_some(), "background-handler")
        }
        Contribution::KeyBinding(_)
        | Contribution::Setting(_)
        | Contribution::Theme(_)
        | Contribution::MenuItem(_)
        | Contribution::LanguageProvider(_)
        | Contribution::StatusItem(_)
        | Contribution::Notification(_)
        | Contribution::Process(_)
        | Contribution::Download(_)
        | Contribution::EditorView(_)
        | Contribution::TextPrompt(_)
        | Contribution::Confirmation(_)
        | Contribution::Language(_)
        | Contribution::LanguageServer(_)
        | Contribution::DecorationSource(_) => return None,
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

/// The default is a value of the setting, and so are the choices.
fn values(place: &str, setting: &Setting) -> Result<(), ApiError> {
    let Setting {
        kind,
        default,
        choices,
        ..
    } = setting;
    if default.kind() != *kind {
        return Err(ErrorCode::SettingsDefaultKind.error(
            place,
            format!("the default value has the kind {}", default.kind()),
            format!("a value of the kind {kind}"),
            "make `kind` and `default` agree",
        ));
    }
    let invalid = |message: String, expected: &str, fix: &str| {
        Err(ErrorCode::SettingsInvalidChoices.error(place, message, expected, fix))
    };
    for (index, choice) in choices.iter().enumerate() {
        if choice.value.kind() != *kind {
            return invalid(
                format!("a choice has the kind {}", choice.value.kind()),
                "choices of the kind of the setting",
                "make `kind` and the choices agree",
            );
        }
        if choices[..index]
            .iter()
            .any(|earlier| earlier.value == choice.value)
        {
            return invalid(
                format!("the choice `{:?}` is listed twice", choice.value),
                "choices with different values",
                "remove one of them",
            );
        }
    }
    if !choices.is_empty() && choices.iter().all(|choice| choice.value != *default) {
        return invalid(
            format!("the default value `{default:?}` is not one of the choices"),
            "one of the choices as the default value",
            "add it to the choices or choose another default",
        );
    }
    Ok(())
}

/// The command `id` of the plugin: listed in the manifest together with the contribution or contributed
/// before.
fn own_command(
    tables: &Tables,
    record: &PluginRecord,
    listed: &[Contribution],
    id: &str,
) -> Option<Command> {
    let command = listed.iter().find_map(|contribution| match contribution {
        Contribution::Command(command) if command.id == id => Some(command.clone()),
        _ => None,
    });
    let contributed = Command::table(tables).find(id);
    let contributed = contributed.filter(|entry| entry.plugin == record.info.id);
    command.or(contributed.map(|entry| entry.value.clone()))
}

/// What the contribution names of the other contributions of the plugin: the command that shows and
/// hides a tool window, the commands of a provider of version control and of a text prompt.
pub(super) fn named_commands(
    tables: &Tables,
    record: &PluginRecord,
    contribution: &Contribution,
    listed: &[Contribution],
) -> Result<(), ApiError> {
    let plugin = &record.info.id;
    match contribution {
        Contribution::ToolWindow(window) => toggle_command(
            plugin,
            contribution,
            window,
            own_command(tables, record, listed, &window.toggle_command),
        ),
        Contribution::VcsProvider(provider) => {
            let commands = [
                (
                    &provider.annotation_command,
                    [("path", ValueKind::Text), ("revision", ValueKind::Text)],
                ),
                (
                    &provider.diff_command,
                    [("path", ValueKind::Text), ("line", ValueKind::Integer)],
                ),
            ];
            for (id, parameters) in commands {
                let Some(id) = id else { continue };
                let command = own_command(tables, record, listed, id);
                let problem = parameters_problem(command.as_ref(), id, &parameters, true);
                if let Some(problem) = problem {
                    return Err(ErrorCode::VcsInvalidProvider.error(
                        place(plugin, contribution),
                        problem,
                        format!(
                            "a command of the plugin with the parameters {}, and no other required one",
                            described(&parameters)
                        ),
                        "add the command or its parameters to the manifest, or correct its id",
                    ));
                }
            }
            Ok(())
        }
        Contribution::Confirmation(confirmation) => {
            let command = own_command(tables, record, listed, &confirmation.command);
            match command {
                Some(_) => Ok(()),
                None => Err(ErrorCode::DialogsInvalidConfirmation.error(
                    place(plugin, contribution),
                    format!(
                        "the plugin contributes no command `{}`",
                        confirmation.command
                    ),
                    "a command of the plugin that does what the user confirms",
                    "add the command to the manifest or correct its id",
                )),
            }
        }
        Contribution::TextPrompt(prompt) => {
            let parameters = [("text", ValueKind::Text)];
            let command = own_command(tables, record, listed, &prompt.command);
            match parameters_problem(command.as_ref(), &prompt.command, &parameters, false) {
                Some(problem) => Err(ErrorCode::DialogsInvalidPrompt.error(
                    place(plugin, contribution),
                    problem,
                    "a command of the plugin with the parameter `text` of the kind text",
                    "add the command or its parameter to the manifest, or correct its id",
                )),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// `path` (text) and `line` (integer).
fn described(parameters: &[(&str, ValueKind)]) -> String {
    let parameters = parameters.iter();
    let parameters = parameters.map(|(name, kind)| format!("`{name}` ({kind})"));
    parameters.collect::<Vec<_>>().join(" and ")
}

/// What is wrong with the command that the core runs with `parameters`; `only` means that no other
/// parameter may be required.
fn parameters_problem(
    command: Option<&Command>,
    id: &str,
    parameters: &[(&str, ValueKind)],
    only: bool,
) -> Option<String> {
    let Some(command) = command else {
        return Some(format!("the plugin contributes no command `{id}`"));
    };
    for (name, kind) in parameters {
        let parameter = command
            .parameters
            .iter()
            .find(|parameter| parameter.name == *name);
        match parameter {
            None => return Some(format!("the command `{id}` has no parameter `{name}`")),
            Some(parameter) if parameter.kind != *kind => {
                return Some(format!(
                    "the parameter `{name}` of the command `{id}` has the kind {}",
                    parameter.kind
                ));
            }
            Some(_) => {}
        }
    }
    let known = |parameter: &&Parameter| parameters.iter().any(|(name, _)| parameter.name == *name);
    let mut others = command
        .parameters
        .iter()
        .filter(|parameter| !known(parameter));
    let other = others.find(|parameter| only && parameter.required)?;
    Some(format!(
        "the command `{id}` requires the parameter `{}`, which the core does not pass",
        other.name
    ))
}

/// A tool window names the command that shows and hides it: an action of the same plugin, which is listed
/// in the manifest or was contributed before.
fn toggle_command(
    plugin: &PluginId,
    contribution: &Contribution,
    window: &ToolWindow,
    command: Option<Command>,
) -> Result<(), ApiError> {
    let invalid = |message: String, fix: String| {
        Err(ErrorCode::ToolWindowsToggleCommand.error(
            place(plugin, contribution),
            message,
            "a command of the plugin without required parameters that shows and hides the window",
            fix,
        ))
    };
    let id = &window.toggle_command;
    match command {
        Some(command) if is_action(&command) => Ok(()),
        Some(_) => invalid(
            format!("the command `{id}` has required parameters"),
            "make the parameters optional or name another command".to_owned(),
        ),
        None => invalid(
            format!("the plugin contributes no command `{id}`"),
            format!("add a command, for example `{plugin}.toggle`"),
        ),
    }
}

/// A point that takes one contribution has none from another plugin, nor a second one in the manifest.
pub(super) fn only_one(
    tables: &Tables,
    record: &PluginRecord,
    contribution: &Contribution,
    listed: &[Contribution],
) -> Result<(), ApiError> {
    let point = ExtensionPoint::of(contribution);
    if !point.takes_one() {
        return Ok(());
    }
    let mut earlier = listed
        .iter()
        .take_while(|other| !std::ptr::eq(*other, contribution));
    let owner = match tables.any_owner(point) {
        Some(owner) => owner,
        None if earlier.any(|other| ExtensionPoint::of(other) == point) => record.info.id.clone(),
        None => return Ok(()),
    };
    Err(ErrorCode::ContributionOnlyOne.error(
        place(&record.info.id, contribution),
        format!("the plugin {owner} already contributes to the point \"{point}\""),
        "one contribution to the point in the application",
        "remove one of the contributions or one of the plugins",
    ))
}

/// What the plugin itself shows.
pub(super) fn plugin(record: &PluginRecord) -> Result<(), ApiError> {
    let PluginInfo { id, name_key, .. } = &record.info;
    let place = format!("plugin {id}, name-key");
    text(record, &place, name_key)?;
    shown_name(record, &place, name_key)
}

/// The languages that the contribution names are the ones of `documents.wit` or of `language` contributions,
/// in the registry or in the same manifest: with another name nothing would ever happen.
pub(super) fn known_languages(
    tables: &Tables,
    record: &PluginRecord,
    contribution: &Contribution,
    listed: &[Contribution],
) -> Result<(), ApiError> {
    let languages: &[String] = match contribution {
        Contribution::DocumentListener(listener) => &listener.languages,
        Contribution::LanguageProvider(provider) => &provider.languages,
        Contribution::LanguageServer(server) => &server.languages,
        _ => return Ok(()),
    };
    let place = place(&record.info.id, contribution);
    for language in languages {
        is_known(tables, listed, &place, language)?;
    }
    Ok(())
}

/// The languages of the activation of a plugin are known too.
pub(super) fn activation_languages(
    tables: &Tables,
    record: &PluginRecord,
    listed: &[Contribution],
) -> Result<(), ApiError> {
    let Some(code) = &record.info.code else {
        return Ok(());
    };
    let place = format!("plugin {}, activation", record.info.id);
    for event in &code.activation {
        if let ActivationEvent::Language(language) = event {
            is_known(tables, listed, &place, language)?;
        }
    }
    Ok(())
}

fn is_known(
    tables: &Tables,
    listed: &[Contribution],
    place: &str,
    language: &str,
) -> Result<(), ApiError> {
    let listed = listed.iter().any(|contribution| {
        matches!(contribution, Contribution::Language(listed) if listed.id == language)
    });
    if LANGUAGES.contains(&language) || listed || Language::table(tables).find(language).is_some() {
        return Ok(());
    }
    Err(ErrorCode::LanguagesUnknown.error(
        place,
        format!("there is no language `{language}`"),
        format!(
            "one of {} or a language that a plugin contributes",
            LANGUAGES.join(", ")
        ),
        "correct the name in the manifest or contribute the language",
    ))
}

fn language_provider(place: &str, provider: &LanguageProvider) -> Result<(), ApiError> {
    let invalid = |message: String, expected: &str, fix: &str| {
        Err(ErrorCode::LanguagesInvalidProvider.error(place, message, expected, fix))
    };
    // A click on a mark of what is below asks for the implementations (NAV-8).
    let features = &provider.features;
    if features.contains(&Feature::LineMarks) && !features.contains(&Feature::Implementation) {
        return invalid(
            "the provider has the feature line-marks but not implementation".to_owned(),
            "the feature implementation together with line-marks",
            "add the feature implementation to the provider, or take line-marks away",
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
    pinned(
        place,
        &download.url,
        &download.sha512,
        ErrorCode::DownloadsInvalid,
    )
}

/// An address over https and a sha512 in base64.
fn pinned(place: &str, url: &str, sha512: &str, code: ErrorCode) -> Result<(), ApiError> {
    let invalid =
        |message: String, expected: &str, fix: &str| Err(code.error(place, message, expected, fix));
    if !url.starts_with("https://") {
        return invalid(
            format!("`{url}` is not a secure address"),
            "an address that starts with `https://`",
            "give the address the file is served from over https",
        );
    }
    let is_base64 = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/';
    let digits = sha512.strip_suffix("==");
    if !digits.is_some_and(|digits| digits.len() == 86 && digits.bytes().all(is_base64)) {
        return invalid(
            format!("`{sha512}` is not a sha512"),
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
    if point == ExtensionPoint::Languages {
        // [`language_taken`] says it, with who gives way to whom.
        return Ok(());
    }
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

/// The columns of a table: at least one, with ids of their own.
fn columns(place: &str, table: &TableContent) -> Result<(), ApiError> {
    let invalid = |message: String| {
        Err(ErrorCode::ToolWindowsInvalidTable.error(
            place,
            message,
            "at least one column, each with an id of its own: lowercase letters, digits and single dashes",
            "correct the columns in the manifest",
        ))
    };
    if table.columns.is_empty() {
        return invalid("the table has no columns".to_owned());
    }
    let mut ids = BTreeSet::new();
    for column in &table.columns {
        if !id::is_segment(&column.id) {
            return invalid(format!("`{}` is not an id of a column", column.id));
        }
        if !ids.insert(&column.id) {
            return invalid(format!("the column `{}` is listed twice", column.id));
        }
    }
    Ok(())
}

/// A path in a folder: relative, `/` between the names, without `.` and `..`.
pub(crate) fn is_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && path
            .split('/')
            .all(|name| !name.is_empty() && name != "." && name != "..")
}

/// A program as `PATH` finds it, `eslint`, or an absolute path without `.` and `..`.
fn is_system_program(program: &str) -> bool {
    match program.strip_prefix('/') {
        Some(rest) => is_relative_path(rest),
        None => !program.is_empty() && !program.contains(['/', '\\']),
    }
}

/// The language itself, whatever else is in the registry.
fn language_itself(place: &str, language: &Language) -> Result<(), ApiError> {
    let invalid = |message: String, expected: &str| {
        Err(ErrorCode::LanguagesInvalidLanguage.error(
            place,
            message,
            expected,
            "correct the language in the manifest",
        ))
    };
    if !id::is_segment(&language.id) {
        return invalid(
            format!("`{}` is not a name of a language", language.id),
            "one segment: lowercase letters, digits and single dashes, such as `toml`",
        );
    }
    let is_extension = |extension: &String| {
        !extension.is_empty()
            && extension.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_+".contains(&byte)
            })
    };
    if let Some(extension) = language
        .extensions
        .iter()
        .find(|extension| !is_extension(extension))
    {
        return invalid(
            format!("`{extension}` is not an extension"),
            "an extension without the dot: lowercase letters, digits, `-`, `_` and `+`",
        );
    }
    let is_name = |name: &String| !name.is_empty() && !name.contains(['/', '\\']);
    if let Some(name) = language.file_names.iter().find(|name| !is_name(name)) {
        return invalid(
            format!("`{name}` is not a name of a file"),
            "a name of a file without a directory, such as `Cargo.lock`",
        );
    }
    let pairs = language.block_comment.iter();
    let pairs = pairs
        .chain(&language.brackets)
        .chain(&language.auto_closing);
    let empty_pair = |pair: &Delimiters| pair.open.is_empty() || pair.close.is_empty();
    if pairs.into_iter().any(empty_pair) || language.comment.as_deref() == Some("") {
        return invalid(
            "a comment or a pair of delimiters is empty".to_owned(),
            "an opening and a closing part, each not empty",
        );
    }
    match &language.grammar {
        Some(grammar) => grammar_files(place, grammar),
        None => Ok(()),
    }
}

/// The files of a grammar are in the folder of the plugin.
fn grammar_files(place: &str, grammar: &Grammar) -> Result<(), ApiError> {
    let files = [
        (Some(&grammar.module), ".wasm"),
        (Some(&grammar.highlights), ".scm"),
        (grammar.folds.as_ref(), ".scm"),
        (grammar.structure.as_ref(), ".scm"),
        (grammar.injections.as_ref(), ".scm"),
    ];
    for (file, extension) in files {
        let Some(file) = file else { continue };
        if !is_relative_path(file) || !file.ends_with(extension) {
            return Err(ErrorCode::LanguagesInvalidGrammar.error(
                place,
                format!("`{file}` is not a file `{extension}` in the folder of the plugin"),
                format!(
                    "a path relative to the folder of the plugin, `/` between the names, without `.` and \
                     `..`, that ends with `{extension}`"
                ),
                "correct the path in the manifest",
            ));
        }
    }
    Ok(())
}

/// The ids of the plugins of the program are one segment (`id::RESERVED`).
pub(super) fn is_of_the_program(plugin: &PluginId) -> bool {
    !plugin.as_str().contains('.')
}

/// Whether a plugin may have a language for the names and the files that another plugin has one for: a plugin of the person
/// may know more about its language than the parts of the program, which only color it and complete a few words
/// (docs/decisions/0207). Whose the files are says the person (`super::languages`).
pub(super) fn gives_way(of_the_program: &PluginId, to: &PluginId) -> bool {
    is_of_the_program(of_the_program) && !is_of_the_program(to)
}

/// A language takes its name, extensions and names of files from nobody: not from a built-in language, not
/// from another plugin but the ones that give way, not from a language listed earlier in the same manifest
/// (docs/decisions/0069).
pub(super) fn language_taken(
    tables: &Tables,
    record: &PluginRecord,
    contribution: &Contribution,
    listed: &[Contribution],
) -> Result<(), ApiError> {
    let Contribution::Language(language) = contribution else {
        return Ok(());
    };
    let place = place(&record.info.id, contribution);
    let taken = |what: String, by: String| {
        Err(ErrorCode::LanguagesTaken.error(
            &place,
            format!("{what} is taken by {by}"),
            "a name, extensions and names of files that no other language has",
            "take another name, or leave the extension to the language that has it",
        ))
    };
    if LANGUAGES.contains(&language.id.as_str()) {
        return taken(
            format!("the name `{}`", language.id),
            "a built-in language".to_owned(),
        );
    }
    for extension in &language.extensions {
        let built_in = language_of(&format!("file.{extension}"));
        if built_in != PLAIN_TEXT {
            return taken(
                format!("`.{extension}`"),
                format!("the built-in language `{built_in}`"),
            );
        }
    }
    for name in &language.file_names {
        let built_in = language_of(name);
        if built_in != PLAIN_TEXT {
            return taken(
                format!("`{name}`"),
                format!("the built-in language `{built_in}`"),
            );
        }
    }
    let registered = Language::table(tables).all().into_iter();
    let registered = registered.filter(|entry| !gives_way(&entry.plugin, &record.info.id));
    let registered = registered.map(|entry| (entry.plugin.to_string(), entry.value.clone()));
    let earlier = listed
        .iter()
        .take_while(|other| !std::ptr::eq(*other, contribution))
        .filter_map(|other| match other {
            Contribution::Language(other) => Some((record.info.id.to_string(), other.clone())),
            _ => None,
        });
    for (plugin, other) in registered.chain(earlier) {
        let by = || format!("the language `{}` of the plugin {plugin}", other.id);
        if other.id == language.id {
            return taken(format!("the name `{}`", language.id), by());
        }
        if let Some(extension) = language
            .extensions
            .iter()
            .find(|own| other.extensions.contains(own))
        {
            return taken(format!("`.{extension}`"), by());
        }
        if let Some(name) = language
            .file_names
            .iter()
            .find(|own| other.file_names.contains(own))
        {
            return taken(format!("`{name}`"), by());
        }
    }
    Ok(())
}

/// The program of a language server, its download and its triggers.
fn language_server(place: &str, server: &LanguageServer) -> Result<(), ApiError> {
    let invalid = |message: String, expected: &str| {
        Err(ErrorCode::LanguageServersInvalidServer.error(
            place,
            message,
            expected,
            "correct the language server in the manifest",
        ))
    };
    if server.languages.is_empty() {
        return invalid(
            "the server has no languages".to_owned(),
            "at least one language",
        );
    }
    if let Some(feature) = server.features.iter().find_map(of_code_insight) {
        return invalid(
            format!("the feature `{feature}` is not one of a language server"),
            "the features without it: a server that can answer is asked anyway",
        );
    }
    let mut triggers = server
        .completion_triggers
        .iter()
        .chain(&server.signature_triggers);
    if let Some(trigger) = triggers.find(|trigger| trigger.chars().count() != 1) {
        return invalid(
            format!("the trigger `{trigger}` is not one character"),
            "one character for each trigger",
        );
    }
    let program_problem = |program: &str, expected: &str| {
        Err(ErrorCode::LanguageServersInvalidProgram.error(
            place,
            format!("`{}` is not a program there", program.escape_debug()),
            expected,
            "correct the program in the manifest",
        ))
    };
    // The question of the permissions shows the program of a server of the plugin and its arguments
    // (docs/decisions/0084, 0087).
    if let ServerProgram::Command(command) = &server.program {
        let unseen = std::iter::once(&command.program)
            .chain(&command.arguments)
            .find_map(|text| Some((text, crate::shown::shown_text_problem(text)?)));
        if let Some((text, problem)) = unseen {
            return Err(ErrorCode::LanguageServersInvalidProgram.error(
                place,
                format!(
                    "`{}` cannot be shown in the question to a person: {problem}",
                    text.escape_debug()
                ),
                "a program and arguments of printable characters and ordinary spaces",
                "correct the program in the manifest",
            ));
        }
    }
    const SYSTEM: &str =
        "a name looked for in `PATH`, such as `node`, or an absolute path without `.` and `..`";
    const RELATIVE: &str =
        "a path relative to the folder, `/` between the names, without `.` and `..`";
    match &server.program {
        ServerProgram::Command(command) => {
            let (fits, expected) = match command.place {
                ProgramPlace::System => (is_system_program(&command.program), SYSTEM),
                ProgramPlace::Plugin | ProgramPlace::Project => {
                    (is_relative_path(&command.program), RELATIVE)
                }
            };
            match fits {
                true => Ok(()),
                false => program_problem(&command.program, expected),
            }
        }
        ServerProgram::Download(download) => {
            pinned(
                place,
                &download.url,
                &download.sha512,
                ErrorCode::LanguageServersInvalidServer,
            )?;
            if !is_relative_path(&download.file) {
                return program_problem(&download.file, RELATIVE);
            }
            match download.runner.as_deref() {
                Some(runner) if !is_system_program(runner) => program_problem(runner, SYSTEM),
                _ => Ok(()),
            }
        }
    }
}

/// What the manifest says of the code of a plugin: only a third-party plugin has code to load, and the
/// fields agree (docs/decisions/0070).
pub(super) fn code(
    manifest: &Manifest,
    trust: TrustLevel,
) -> Result<(Option<PluginCode>, Permissions), ApiError> {
    let Manifest {
        id,
        implementation,
        main,
        activation,
        permissions,
        ..
    } = manifest;
    let place = |field: &str| format!("plugin {id}, {field}");
    let has_fields = implementation.is_some()
        || main.is_some()
        || !activation.is_empty()
        || permissions.is_some();
    if trust == TrustLevel::BuiltIn {
        if !has_fields {
            return Ok((None, Permissions::default()));
        }
        return Err(ErrorCode::ManifestBuiltInFields.error(
            place("implementation"),
            "a built-in plugin names code, activation or permissions",
            "a manifest of a built-in plugin without `implementation`, `main`, `activation` and \
             `permissions`: its code is linked into the application and runs when it is called",
            "leave the fields empty",
        ));
    }
    // A plugin without code asks for what its contributions need, such as the program of a server.
    let permissions = permissions.clone().unwrap_or_default();
    asked_for(&place("permissions"), &permissions)?;
    let Some(implementation) = implementation else {
        let without = |field: &str, code: ErrorCode| {
            Err(code.error(
                place(field),
                format!("the plugin has `{field}` but no code"),
                "`implementation` together with it",
                "add `implementation = \"ts\"` or remove the field",
            ))
        };
        return match (main, activation.is_empty()) {
            (Some(_), _) => without("main", ErrorCode::ManifestMainWithoutImplementation),
            (_, false) => without(
                "activation",
                ErrorCode::ManifestActivationWithoutImplementation,
            ),
            _ => Ok((None, permissions)),
        };
    };
    if *implementation == Implementation::Rust {
        return Err(ErrorCode::ManifestUnsupportedImplementation.error(
            place("implementation"),
            "a plugin in Rust comes with stage 6",
            "`implementation = \"ts\"`",
            "write the plugin in TypeScript",
        ));
    }
    let Some(main) = main else {
        return Err(ErrorCode::ManifestMissingMain.error(
            place("main"),
            "the plugin has code but no file it starts from",
            "`main`, the file the code starts from; `plugin.toml` without it says `src/main.ts`",
            "name the file in `main`",
        ));
    };
    if !is_relative_path(main) {
        return Err(ErrorCode::ManifestInvalidPath.error(
            place("main"),
            format!("`{main}` is not a file in the folder of the plugin"),
            "a path relative to the folder of the plugin, `/` between the names, without `.` and `..`",
            "correct `main`",
        ));
    }
    for event in activation {
        if let ActivationEvent::ProjectFile(path) = event
            && !is_relative_path(path)
        {
            return Err(ErrorCode::ManifestInvalidActivation.error(
                place("activation"),
                format!("`{path}` is not a path in the project"),
                "a path relative to the root of the project, `/` between the names, without `.`, `..` \
                 and patterns, such as `package.json`",
                "correct the event in the manifest",
            ));
        }
    }
    let code = PluginCode {
        implementation: *implementation,
        main: main.clone(),
        activation: activation.clone(),
    };
    Ok((Some(code), permissions))
}

/// Each permission names what it is about in its own form (PL-14).
fn asked_for(place: &str, permissions: &Permissions) -> Result<(), ApiError> {
    let files = permissions
        .files
        .read
        .iter()
        .chain(&permissions.files.write);
    for scope in files {
        let FileScope::Path(path) = scope else {
            continue;
        };
        let rest = path.strip_prefix("~/").or_else(|| path.strip_prefix('/'));
        if !rest.is_some_and(is_relative_path) {
            return Err(ErrorCode::PermissionsInvalidPath.error(
                format!("{place}, files"),
                format!("`{path}` is not a place of files"),
                "`project`, an absolute path or one that starts with `~/`, without `.` and `..`",
                "name the project or a directory by its full path",
            ));
        }
        // The question of the permissions shows it (docs/decisions/0087).
        if let Some(problem) = crate::shown::shown_text_problem(path) {
            return Err(ErrorCode::PermissionsInvalidPath.error(
                format!("{place}, files"),
                format!(
                    "`{}` cannot be shown in the question to a person: {problem}",
                    path.escape_debug()
                ),
                "a path of printable characters and ordinary spaces",
                "name the place as people read it",
            ));
        }
    }
    if let Some(host) = permissions.network.iter().find(|host| !is_host(host)) {
        return Err(ErrorCode::PermissionsInvalidHost.error(
            format!("{place}, network"),
            format!("`{host}` is not a host name"),
            "a host such as `registry.npmjs.org`, or `*.example.com` for its subdomains; no scheme, port or \
             path",
            "write the host alone",
        ));
    }
    // The question of the permissions shows it (docs/decisions/0087).
    let is_program = |program: &String| {
        (is_system_program(program) || is_relative_path(program))
            && crate::shown::is_shown_text(program)
    };
    if let Some(program) = permissions
        .processes
        .iter()
        .find(|program| !is_program(program))
    {
        return Err(ErrorCode::PermissionsInvalidProgram.error(
            format!("{place}, processes"),
            format!(
                "`{}` is not a program that can be shown in the question to a person",
                program.escape_debug()
            ),
            "a name looked for in `PATH` (`eslint`), a path in the project (`node_modules/.bin/eslint`) or \
             an absolute path, without `.` and `..`, of printable characters and ordinary spaces",
            "name the program as the plugin starts it",
        ));
    }
    // What only a person runs is never allowed, whatever is asked (AG-5, docs/decisions/0084).
    if let Some(command) = permissions
        .commands
        .iter()
        .find(|command| crate::permissions::is_for_a_person(command))
    {
        return Err(ErrorCode::PermissionsInvalidCommand.error(
            format!("{place}, commands"),
            format!("`{command}` is run only by a person: no plugin is allowed it"),
            "a command of another plugin or of the core that a plugin may run",
            "remove it; the window Plugins and the questions of WebCyclone are where a person does that",
        ));
    }
    if let Some(command) = permissions
        .commands
        .iter()
        .find(|command| !id::is_valid(command))
    {
        return Err(ErrorCode::PermissionsInvalidCommand.error(
            format!("{place}, commands"),
            format!("`{command}` is not an id of a command"),
            "the id of a command of another plugin or of the core, such as `git.fetch`",
            "correct the id",
        ));
    }
    Ok(())
}

/// `registry.npmjs.org`, `*.example.com`.
fn is_host(host: &str) -> bool {
    let host = host.strip_prefix("*.").unwrap_or(host);
    let label_fits = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    !host.is_empty() && host.len() <= 253 && host.split('.').all(label_fits)
}

/// The id of a third-party plugin: the author and the name, and the author is not the product
/// (docs/decisions/0069, 0070). A built-in plugin is called as the product decides.
pub(super) fn third_party_id(info: &PluginInfo) -> Result<(), ApiError> {
    if info.trust != TrustLevel::ThirdParty {
        return Ok(());
    }
    id_of_a_third_party(info.id.as_str())
}

/// The id of a new third-party plugin by the rules of the core, before it is made: what `plugins.create` of the
/// control API checks (docs/decisions/0097), the same as the registry checks when the plugin is registered.
pub fn third_party_plugin_id(id: &str) -> Result<(), ApiError> {
    if !id::is_valid(id) {
        return Err(super::plugin::invalid_id(id));
    }
    id_of_a_third_party(id)
}

/// The name of a new third-party plugin by the rule of what the core shows (`plugin.invalid-name`, PL-15), before it
/// is written into its texts: what `plugins.create` checks (docs/decisions/0097).
pub fn third_party_plugin_name(name: &str, place: &str) -> Result<(), ApiError> {
    match name_problem(name) {
        Some(problem) => Err(invalid_name(name, place, &problem)),
        None => Ok(()),
    }
}

fn id_of_a_third_party(id: &str) -> Result<(), ApiError> {
    let Some((first, _)) = id.split_once('.') else {
        return Err(ErrorCode::PluginShortId.error(
            format!("plugin {id}"),
            "the id of a third-party plugin has one segment",
            "two segments at least: the author and the name, such as `acme.hello`",
            format!("name it `<author>.{id}`"),
        ));
    };
    // `lsp-…` is the prefix of the built-in clients of the language servers of plugins (docs/decisions/0084).
    if id::RESERVED.contains(&first) || first.starts_with(id::CLIENT_PREFIX) {
        return Err(ErrorCode::PluginReservedId.error(
            format!("plugin {id}"),
            format!("`{first}` is a name of the core or of a built-in plugin"),
            format!(
                "an id that does not start with one of {}",
                id::RESERVED.join(", ")
            ),
            "start the id with the name of the author",
        ));
    }
    Ok(())
}

/// The commands a contribution of a third-party plugin puts behind a key, a menu item, a button or an item of the
/// status bar (PL-14, AG-5, docs/decisions/0084): its own commands or one of [`SHOWING_COMMANDS`], never the answer
/// of one of its confirmations, which only the question of the core runs. A contribution is checked once, when it
/// is registered, while what a person allows changes at any time: a command of another plugin or of the core goes
/// through a command of the plugin that calls `commands.execute`, and that call is checked when it is made. The
/// answer of a confirmation, its own too, is refused when it is run (`commands.confirmation-only`).
///
/// [`SHOWING_COMMANDS`]: crate::SHOWING_COMMANDS
pub(super) fn foreign_commands(
    record: &PluginRecord,
    contribution: &Contribution,
) -> Result<(), ApiError> {
    if record.info.trust != TrustLevel::ThirdParty {
        return Ok(());
    }
    let plugin = &record.info.id;
    let named: Vec<&str> = match contribution {
        Contribution::KeyBinding(binding) => vec![binding.command.as_str()],
        Contribution::MenuItem(item) => vec![item.command.as_str()],
        Contribution::Notification(notification) => notification
            .actions
            .iter()
            .map(|action| action.command.as_str())
            .collect(),
        Contribution::ToolWindow(window) => window
            .actions
            .iter()
            .map(|action| action.command.as_str())
            .collect(),
        Contribution::StatusItem(item) => item
            .initial
            .iter()
            .filter_map(|status| status.command.as_deref())
            .collect(),
        _ => Vec::new(),
    };
    for command in named {
        let own = id::is_in_namespace(command, plugin.as_str());
        if own || crate::permissions::SHOWING_COMMANDS.contains(&command) {
            continue;
        }
        // What only a person runs no permission allows: the advice of `commands` would be refused (review C, C-11).
        let fix = match crate::permissions::is_for_a_person(command) {
            true => format!(
                "remove it: `{command}` is run only by a person, in the window Plugins and the questions of \
                 WebCyclone, and no permission allows it to a plugin"
            ),
            false => format!(
                "contribute a command of the plugin that runs `{command}` with `commands.execute`, and ask for \
                 `commands = [\"{command}\"]` under [permissions] in plugin.toml"
            ),
        };
        return Err(ErrorCode::ContributionForeignCommand.error(
            place(plugin, contribution),
            format!("`{command}` is not a command of the plugin"),
            format!(
                "a command of the plugin, or one of {}",
                crate::permissions::SHOWING_COMMANDS.join(", ")
            ),
            fix,
        ));
    }
    Ok(())
}

/// How many key bindings a third-party plugin may have: the ones after that are not registered, with a problem
/// (`keymap.too-many`, docs/decisions/0087). Each one is compared with every binding of the core and of the built-in
/// plugins when the plugin registers.
pub const MAX_KEY_BINDINGS: usize = 200;

/// The key bindings of a third-party plugin that cannot be given on `platform`, the one the application runs on
/// (UI-1, PL-14, docs/decisions/0084, 0087), by their places in `contributions`, each with the problem it is at its
/// line of `plugin.toml`:
///
/// - the keys of a binding of the core (`default-macos.toml`, `default-windows-linux.toml`) or of a built-in plugin
///   (`built_in`) where both may work (`condition::can_hold` of their contexts), their start, or a chord that starts
///   with them — GPUI runs the shorter one at once or waits for the longer one (`keymap.taken`);
/// - keys whose first keystroke types or edits text (`keymap::types_text`), unless the binding works only in a window
///   of the plugin itself: in the editor, in the field of a palette or of a dialog what a person types never runs a
///   command of a third-party plugin (`keymap.taken`);
/// - the ones after the first [`MAX_KEY_BINDINGS`] (`keymap.too-many`).
///
/// A binding for another platform only is given and not checked: it does not work here. None of this turns the
/// plugin off: the rest of it is registered. A person may bind any keys to its commands in their own keymap. Called
/// without the lock of the registry: it parses and compares, and `built_in` is what the registry had a moment ago.
pub(super) fn refused_bindings(
    plugin: &PluginId,
    contributions: &[Contribution],
    built_in: &[(
        crate::keymap::Keys,
        Option<crate::condition::Condition>,
        String,
    )],
    platform: crate::api::keymap::Platform,
) -> Vec<(usize, ApiError)> {
    use crate::{
        condition::{Condition, can_hold},
        keymap::{Keys, platform_name, types_text},
    };
    let own_windows: Vec<Condition> = contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::ToolWindow(window) => Some(Condition::Equal {
                key: "tool-window".to_owned(),
                value: window.id.clone(),
            }),
            _ => None,
        })
        .collect();
    let in_own_window = |context: &Option<Condition>| {
        let elsewhere = Condition::Not(Box::new(Condition::Any(own_windows.clone())));
        let outside = Condition::all([context.clone(), Some(elsewhere)]);
        !outside.is_none_or(|outside| can_hold(&outside))
    };
    let defaults = crate::keymap::default_bindings(platform);
    let here = platform_name(platform);
    let mut refused = Vec::new();
    let mut count = 0;
    for (index, contribution) in contributions.iter().enumerate() {
        let Contribution::KeyBinding(binding) = contribution else {
            continue;
        };
        count += 1;
        if count > MAX_KEY_BINDINGS {
            refused.push((
                index,
                ErrorCode::KeymapTooMany.error(
                    place(plugin, contribution),
                    format!("the plugin has more than {MAX_KEY_BINDINGS} key bindings"),
                    format!("at most {MAX_KEY_BINDINGS} key bindings of a plugin"),
                    "keep the bindings of the commands people use most; a person binds the others in their keymap",
                ),
            ));
            continue;
        }
        if !binding.platforms.is_empty() && !binding.platforms.contains(&platform) {
            continue;
        }
        // A binding that does not parse is told by the keymap, which reads it.
        let Ok(keys) = Keys::parse(&binding.keys) else {
            continue;
        };
        let Ok(context) = binding.context.as_deref().map(Condition::parse).transpose() else {
            continue;
        };
        let taken = defaults
            .iter()
            .chain(built_in)
            .find(|(taken, taken_context, _)| {
                let meets = keys.starts_with(taken) || taken.starts_with(&keys);
                let both = Condition::all([context.clone(), taken_context.clone()]);
                meets && both.is_none_or(|both| can_hold(&both))
            });
        let problem = match taken {
            // `keymap.wit` promises a plugin keys only.
            _ if keys.is_of_the_mouse() => Some(format!(
                "`{}` is of the mouse, whose clicks and buttons only a person binds",
                binding.keys
            )),
            Some((_, _, command)) => Some(format!(
                "`{}` is taken on {here} by `{command}` of WebCyclone where the binding works too",
                binding.keys
            )),
            None if types_text(&keys, platform) && !in_own_window(&context) => Some(format!(
                "`{}` types or edits text on {here}: in the editor and in the fields of WebCyclone it is for typing",
                binding.keys
            )),
            None => None,
        };
        if let Some(problem) = problem {
            refused.push((
                index,
                ErrorCode::KeymapTaken.error(
                    place(plugin, contribution),
                    problem,
                    "keys that the core and the built-in plugins do not use where the binding works, with Cmd or \
                     Ctrl if they type, or a context of a tool window of the plugin (`tool-window == <its id>`)",
                    format!(
                        "choose other keys; the binding is not used, the rest of the plugin is; a person may bind `{}` \
                         to the command in their own keymap",
                        binding.keys
                    ),
                ),
            ));
        }
    }
    refused
}

/// The bindings of the built-in plugins in the registry that work on `platform`: what a third-party binding is
/// compared with besides the defaults of the core. Quick, for the lock of the registry: the entries as they are.
pub(super) fn built_in_bindings(
    plugins: &std::collections::BTreeMap<PluginId, std::sync::Arc<PluginRecord>>,
    tables: &Tables,
    platform: crate::api::keymap::Platform,
) -> Vec<std::sync::Arc<crate::registry::Entry<crate::api::keymap::KeyBinding>>> {
    use crate::api::keymap::KeyBinding;
    let all = KeyBinding::table(tables).all().into_iter();
    all.filter(|entry| {
        let is_built_in = plugins
            .get(&entry.plugin)
            .is_some_and(|other| other.info.trust == TrustLevel::BuiltIn);
        let is_here = entry.value.platforms.is_empty() || entry.value.platforms.contains(&platform);
        is_built_in && is_here
    })
    .collect()
}

/// The keys and the contexts of bindings, parsed; the ones that do not parse are left out.
pub(super) fn parsed_bindings(
    entries: &[std::sync::Arc<crate::registry::Entry<crate::api::keymap::KeyBinding>>],
) -> Vec<(
    crate::keymap::Keys,
    Option<crate::condition::Condition>,
    String,
)> {
    use crate::{condition::Condition, keymap::Keys};
    let parsed = entries.iter().filter_map(|entry| {
        let keys = Keys::parse(&entry.value.keys).ok()?;
        let context = entry.value.context.as_deref().map(Condition::parse);
        Some((keys, context.transpose().ok()?, entry.value.command.clone()))
    });
    parsed.collect()
}

/// The longest name of a third-party plugin, in characters: the question about its permissions, the line under a
/// question of the core and the card of a notification say it in one line.
pub const MAX_NAME: usize = 64;

/// The name of a third-party plugin and of the language servers it describes, which the core shows in its own
/// questions and captions (PL-15, docs/decisions/0084): one line of at most [`MAX_NAME`] characters, without
/// control characters and marks of direction, and not the name of the product.
pub(super) fn shown_name(record: &PluginRecord, place: &str, key: &str) -> Result<(), ApiError> {
    if record.info.trust != TrustLevel::ThirdParty {
        return Ok(());
    }
    let Some(name) = record.strings.text(key, "en") else {
        return Ok(());
    };
    match name_problem(name) {
        Some(problem) => Err(invalid_name(name, place, &problem)),
        None => Ok(()),
    }
}

/// Who made a third-party plugin, as its manifest says: the window Plugins shows it beside the name, so the same rule
/// holds. A built-in plugin has none (docs/decisions/0216, section 5).
pub(super) fn author(
    plugin: &str,
    author: Option<&str>,
    trust: TrustLevel,
) -> Result<(), ApiError> {
    let Some(author) = author else {
        return Ok(());
    };
    let problem = match trust {
        TrustLevel::BuiltIn => Some("a plugin of the program has no author of its own".to_owned()),
        TrustLevel::ThirdParty if author.trim().is_empty() => Some("it is empty".to_owned()),
        TrustLevel::ThirdParty => name_problem(author),
    };
    match problem {
        Some(problem) => Err(invalid_name(
            author,
            &format!("plugin {plugin}, author"),
            &problem,
        )),
        None => Ok(()),
    }
}

/// Why a name of a third-party plugin cannot be shown, if it cannot.
fn name_problem(name: &str) -> Option<String> {
    if let Some(problem) = crate::shown::shown_text_problem(name) {
        Some(problem)
    } else if name.chars().count() > MAX_NAME {
        Some(format!("it is longer than {MAX_NAME} characters"))
    } else if says_the_product(name) {
        Some("it says WebCyclone, the name of the product".to_owned())
    } else {
        None
    }
}

/// Whether a name reads as the name of the product (PL-15, review A of stage 5): compared without spaces, dashes and
/// other signs, in one case, with the letters that look alike taken as one — `I`, `1` and `|` for `l`, `0` for `o`,
/// the Cyrillic and Greek letters that look like Latin ones, the letters of full width —: `Web Cyclone`,
/// `WebCycIone`, `Web-Cyclone Updates` and `WеbСусlоnе` all do.
pub(crate) fn says_the_product(name: &str) -> bool {
    let mut seen = String::new();
    for character in name.chars() {
        // Full width: `Ｗ` is `W`.
        let character = match u32::from(character) {
            code @ 0xFF01..=0xFF5E => char::from_u32(code - 0xFEE0).unwrap_or(character),
            _ => character,
        };
        let alike = match character {
            'I' | 'l' | '1' | '|' | '!' | 'і' | 'І' | 'ӏ' | 'Ӏ' | 'ι' | 'Ι' | 'ł' | 'Ł' => {
                'l'
            }
            '0' | 'о' | 'О' | 'ο' | 'Ο' | 'σ' | 'ө' => 'o',
            'е' | 'Е' | 'ε' | 'Ε' | 'ё' | 'Ё' | '3' => 'e',
            'с' | 'С' | 'ϲ' | 'Ϲ' | '(' => 'c',
            'у' | 'У' | 'ү' | 'Ү' | 'γ' | 'Υ' => 'y',
            'в' | 'В' | 'ь' | 'Ь' | 'β' | 'Β' | '6' => 'b',
            'ԝ' | 'Ԝ' | 'ω' | 'ѡ' | 'Ѡ' => 'w',
            'п' | 'П' | 'η' | 'Ν' | 'ո' => 'n',
            other => other,
        };
        if alike.is_alphanumeric() {
            seen.extend(alike.to_lowercase());
        }
    }
    // Two letters `v` read as `w`.
    seen.replace("vv", "w").contains("webcyclone")
}

fn invalid_name(name: &str, place: &str, problem: &str) -> ApiError {
    ErrorCode::PluginInvalidName.error(
        place,
        format!("the name `{}` cannot be shown: {problem}", name.escape_debug()),
        format!(
            "one line of at most {MAX_NAME} printable characters and ordinary spaces, which does not say \
             WebCyclone"
        ),
        "write the name of the plugin as people should see it in the questions of WebCyclone",
    )
}

use std::{
    future::ready,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use futures_lite::future::block_on;

use super::*;
use crate::{
    api::{
        Handlers,
        background::BackgroundTask,
        commands::{Command, Parameter},
        decorations::DecorationSource,
        dialogs::{Confirmation, TextPrompt},
        downloads::Download,
        keymap::KeyBinding,
        language_servers::LanguageServer,
        languages::{Feature, Language, LanguageProvider},
        listeners::{DocumentListener, ProjectListener},
        manifest::StringResource,
        menus::{Menu, MenuItem, TitleItem},
        native_views::EditorView,
        notifications::Notification,
        pick_lists::PickList,
        processes::Process,
        search::{SearchKind, SearchSource},
        settings::{Setting, SettingChoice},
        status_bar::StatusItem,
        terminals::TerminalProvider,
        texts::Message,
        themes::Theme,
        tool_windows::{ContentKind, ToolWindow},
        values::{Value, ValueKind},
        vcs::VcsProvider,
    },
    call::Calls,
    point::contribution_trust,
    testing::{
        Gate, ManualRuntime, background_task, command, confirmation, decoration_source, download,
        editor_view, eventually, handlers, language, language_provider, language_server, menu_item,
        notification, pick_list, plugin, process, search_source, setting, status_item,
        terminal_provider, text_command, text_prompt, theme, tool_window, vcs_provider,
    },
};

mod sandbox;
mod stage3;
mod stage4;

fn key_binding(command: &str) -> KeyBinding {
    KeyBinding {
        command: command.into(),
        keys: "cmd-1".into(),
        platforms: Vec::new(),
        context: None,
    }
}

/// With all handlers; they do nothing.
fn full_plugin(id: &str, contributions: Vec<Contribution>) -> Plugin {
    Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin(id, contributions)
    }
}

/// The command of [`everything`]: a tool window shows and hides with it, a text prompt gives it the text.
fn the_command(id: &str) -> Command {
    text_command(&format!("{id}.command"), &[("text", false)])
}

/// One contribution per point.
fn everything(id: &str) -> Vec<Contribution> {
    let mut contributions = shared(id);
    contributions.push(vcs_provider(&format!("{id}.vcs")).into());
    contributions.push(terminal_provider(&format!("{id}.terminal")).into());
    contributions
}

/// [`everything`] but the points that take one contribution in a registry: what several plugins of one
/// registry may have each.
fn shared(id: &str) -> Vec<Contribution> {
    vec![
        the_command(id).into(),
        key_binding(&format!("{id}.command")).into(),
        setting(&format!("{id}.setting"), 1).into(),
        tool_window(&format!("{id}.window"), ContentKind::Tree).into(),
        theme(&format!("{id}.theme")).into(),
        menu_item(&format!("{id}.command"), Menu::Editor).into(),
        DocumentListener {
            languages: vec!["typescript".into()],
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        language_provider(&format!("{id}.language")).into(),
        search_source(&format!("{id}.search"), SearchKind::Files).into(),
        status_item(&format!("{id}.status")).into(),
        notification(&format!("{id}.notification"), &format!("{id}.command")).into(),
        background_task(&format!("{id}.background"), false).into(),
        process(&format!("{id}.process")).into(),
        download(&format!("{id}.download")).into(),
        editor_view(&format!("{id}.view")).into(),
        pick_list(&format!("{id}.list")).into(),
        text_prompt(&format!("{id}.prompt"), &format!("{id}.command")).into(),
        confirmation(&format!("{id}.confirm"), &format!("{id}.command")).into(),
        // The name of a language is not in the namespace of the plugin, and no two plugins share it.
        language(&format!("{}-language", id.replace('.', "-"))).into(),
        language_server(&format!("{id}.server")).into(),
        decoration_source(&format!("{id}.decorations")).into(),
    ]
}

/// How many contributions [`shared`] is.
const SHARED: usize = POINTS - 2;

/// What a third-party plugin may contribute of it.
fn everything_open(id: &str) -> Vec<Contribution> {
    let mut contributions = everything(id);
    contributions.retain(|contribution| {
        let point = ExtensionPoint::of(contribution).required_trust();
        point.max(contribution_trust(contribution)) == TrustLevel::ThirdParty
    });
    contributions
}

fn register(registry: &Registry, plugin: Plugin) -> Result<PluginId, ApiError> {
    registry.register(plugin, TrustLevel::BuiltIn)
}

/// With the command that the tool window, the text prompt or the confirmation names.
fn with_command(contribution: Contribution) -> Vec<Contribution> {
    match contribution {
        Contribution::ToolWindow(ref window) => {
            vec![command(&window.toggle_command).into(), contribution]
        }
        Contribution::Confirmation(ref confirmation) => {
            vec![command(&confirmation.command).into(), contribution]
        }
        Contribution::TextPrompt(ref prompt) => {
            vec![
                text_command(&prompt.command, &[("text", true)]).into(),
                contribution,
            ]
        }
        contribution => vec![contribution],
    }
}

/// How many contributions [`everything`] is.
const POINTS: usize = ExtensionPoint::ALL.len();

/// In every point: the tables must agree with the list of who contributes what.
fn contribution_count(registry: &Registry) -> usize {
    let in_tables = registry.all::<Command>().len()
        + registry.all::<KeyBinding>().len()
        + registry.all::<Setting>().len()
        + registry.all::<ToolWindow>().len()
        + registry.all::<Theme>().len()
        + registry.all::<MenuItem>().len()
        + registry.all::<DocumentListener>().len()
        + registry.all::<ProjectListener>().len()
        + registry.all::<LanguageProvider>().len()
        + registry.all::<SearchSource>().len()
        + registry.all::<StatusItem>().len()
        + registry.all::<Notification>().len()
        + registry.all::<BackgroundTask>().len()
        + registry.all::<Process>().len()
        + registry.all::<Download>().len()
        + registry.all::<EditorView>().len()
        + registry.all::<VcsProvider>().len()
        + registry.all::<PickList>().len()
        + registry.all::<TextPrompt>().len()
        + registry.all::<TerminalProvider>().len()
        + registry.all::<Confirmation>().len()
        + registry.all::<Language>().len()
        + registry.all::<LanguageServer>().len()
        + registry.all::<DecorationSource>().len();
    assert_eq!(in_tables, lock(&registry.state).contributions.len());
    in_tables
}

/// Whether the contribution has an id of its own.
fn has_id(contribution: &Contribution) -> bool {
    !matches!(
        contribution,
        Contribution::KeyBinding(_)
            | Contribution::MenuItem(_)
            | Contribution::DocumentListener(_)
            | Contribution::ProjectListener(_)
    )
}

/// Whether the contribution shows a text.
fn has_text(contribution: &Contribution) -> bool {
    matches!(
        contribution,
        Contribution::Command(_)
            | Contribution::Setting(_)
            | Contribution::ToolWindow(_)
            | Contribution::Theme(_)
            | Contribution::Notification(_)
            | Contribution::PickList(_)
            | Contribution::TextPrompt(_)
            | Contribution::Confirmation(_)
            | Contribution::Language(_)
            | Contribution::LanguageServer(_)
    )
}

/// AG-6: every field says something.
fn assert_complete(error: &ApiError) {
    for text in [&error.place, &error.message, &error.expected, &error.fix] {
        assert!(!text.is_empty(), "{error:?}");
    }
}

#[test]
fn ar3_contributions_of_a_registered_plugin_are_found_in_every_point() {
    let registry = Registry::new();
    let plugin = register(&registry, full_plugin("a", everything("a"))).unwrap();

    let found = registry.find::<Command>("a.command").unwrap();
    assert_eq!(found.plugin, plugin);
    assert_eq!(found.value, the_command("a"));
    assert_eq!(
        registry.get::<Command>(found.id).unwrap().value,
        found.value
    );
    let binding = registry.all::<KeyBinding>().remove(0);
    assert_eq!(binding.value, key_binding("a.command"));
    assert_eq!(
        registry.find::<Setting>("a.setting").unwrap().value.default,
        Value::Integer(1)
    );
    assert!(registry.find::<ToolWindow>("a.window").is_some());
    assert!(registry.find::<Theme>("a.theme").is_some());
    let item = registry.all::<MenuItem>().remove(0);
    assert_eq!(item.value, menu_item("a.command", Menu::Editor));
    let listener = registry.all::<DocumentListener>().remove(0);
    assert_eq!(listener.value.languages, ["typescript"]);
    assert!(
        registry
            .all::<ProjectListener>()
            .remove(0)
            .value
            .file_changes
    );
    let provider = registry.find::<LanguageProvider>("a.language").unwrap();
    assert_eq!(provider.value, language_provider("a.language"));
    assert!(registry.find::<SearchSource>("a.search").is_some());
    assert!(registry.find::<StatusItem>("a.status").is_some());
    assert!(registry.find::<Notification>("a.notification").is_some());
    assert!(registry.find::<BackgroundTask>("a.background").is_some());
    assert!(registry.find::<Process>("a.process").is_some());
    assert!(registry.find::<Download>("a.download").is_some());
    assert!(registry.find::<EditorView>("a.view").is_some());
    assert!(registry.find::<VcsProvider>("a.vcs").is_some());
    assert!(registry.find::<PickList>("a.list").is_some());
    assert!(registry.find::<TextPrompt>("a.prompt").is_some());
    assert!(registry.find::<TerminalProvider>("a.terminal").is_some());

    assert!(registry.find::<Command>("a.theme").is_none());
    assert!(registry.find::<KeyBinding>("a.command").is_none());
    let mut points: Vec<_> = registry
        .contributions("a")
        .into_iter()
        .unzip::<_, _, Vec<_>, _>()
        .1;
    points.sort();
    assert_eq!(points, ExtensionPoint::ALL);
    assert!(registry.contributions("b").is_empty());
}

#[test]
fn ar3_contributions_are_listed_in_the_order_they_were_added() {
    let registry = Registry::new();
    let ids = ["b.z", "b.a"].map(|id| command(id).into());
    register(&registry, full_plugin("b", ids.into())).unwrap();
    register(&registry, full_plugin("a", vec![command("a.x").into()])).unwrap();
    registry.contribute("b", command("b.m")).unwrap();

    let commands = registry.all::<Command>();
    let ids: Vec<_> = commands.iter().map(|entry| &entry.value.id).collect();
    assert_eq!(ids, ["b.z", "b.a", "a.x", "b.m"]);
}

#[test]
fn pl2_a_registered_plugin_is_described() {
    let registry = Registry::new();
    registry
        .register(plugin("b", Vec::new()), TrustLevel::BuiltIn)
        .unwrap();
    register(&registry, plugin("a", Vec::new())).unwrap();

    let info = registry.plugin("b").unwrap();
    assert_eq!(info.id.as_str(), "b");
    assert_eq!(info.version.to_string(), "1.0.0");
    assert_eq!(info.api_version.to_string(), crate::api::VERSION);
    assert_eq!(info.trust, TrustLevel::BuiltIn);
    let ids: Vec<_> = registry.plugins().into_iter().map(|info| info.id).collect();
    assert_eq!(ids, [PluginId::new("a"), PluginId::new("b")]);
    assert_eq!(registry.plugin("c"), None);
    assert_eq!(registry.stats("b"), Some(PluginStats::default()));
    assert_eq!(registry.stats("c"), None);
}

#[test]
fn ag6_a_plugin_id_can_be_registered_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();
    let error = register(&registry, plugin("a", Vec::new())).unwrap_err();
    assert_eq!(error.code, "plugin.duplicate");
    assert_eq!(error.place, "plugin a");
    assert_complete(&error);
    assert_eq!(contribution_count(&registry), POINTS);

    registry.unregister("a").unwrap();
    register(&registry, plugin("a", Vec::new())).unwrap();
}

#[test]
fn ag6_an_id_in_a_point_can_be_taken_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();

    for contribution in everything("a") {
        let has_id = has_id(&contribution);
        let contribution_is_language = matches!(contribution, Contribution::Language(_));
        let result = registry.contribute("a", contribution);
        if !has_id {
            result.unwrap();
        } else {
            let error = result.unwrap_err();
            let code = match contribution_is_language {
                // Its name, its extensions and the names of its files are its own (docs/decisions/0070).
                true => "languages.taken",
                false => "contribution.duplicate",
            };
            assert_eq!(error.code, code);
            assert_complete(&error);
        }
    }
    let error = registry.contribute("a", command("a.command")).unwrap_err();
    assert_eq!(error.place, "plugin a, command a.command");
    assert_eq!(error.message, "the plugin a already contributes this id");

    // In one manifest.
    let twice = vec![command("c.x").into(), command("c.x").into()];
    let error = register(&registry, full_plugin("c", twice)).unwrap_err();
    assert_eq!(error.code, "contribution.duplicate");
    assert_eq!(error.message, "the plugin c already contributes this id");
    // The same id in different points is not a duplicate.
    let points = vec![command("d.x").into(), theme("d.x").into()];
    register(&registry, full_plugin("d", points)).unwrap();
}

/// `ui` and `ui.window` would share the ids that start with `ui.window.`.
#[test]
fn ag6_the_id_of_a_plugin_does_not_continue_the_id_of_another_one() {
    let built_in = [TrustLevel::BuiltIn].as_slice();
    let both = [TrustLevel::ThirdParty, TrustLevel::BuiltIn].as_slice();
    // A third-party plugin has two segments and not `ui` first: `plugin.short-id`, `plugin.reserved-id`.
    for (first, second, trusts) in [
        ("ui", "ui.window", built_in),
        ("ui.window", "ui", built_in),
        ("acme", "acme.window", both),
        ("a.b", "a.b.c.d", both),
    ] {
        let registry = Registry::new();
        register(&registry, plugin(first, Vec::new())).unwrap();
        let mut changes = registry.subscribe();
        for &trust in trusts {
            let error = registry
                .register(full_plugin(second, everything(second)), trust)
                .unwrap_err();
            assert_eq!(error.code, "plugin.namespace");
            assert_eq!(error.place, format!("plugin {second}"));
            assert!(error.fix.contains(&format!("the plugin {first}")));
            assert_complete(&error);
        }
        assert_eq!(registry.plugin(second), None);
        assert_eq!(changes.try_next(), None);

        registry.unregister(first).unwrap();
        register(&registry, full_plugin(second, everything(second))).unwrap();
    }

    // A dot makes the difference.
    let registry = Registry::new();
    for id in [
        "ui",
        "ui2",
        "ui-kit",
        "u",
        "acme.hello",
        "acme.bye",
        "other.ui",
    ] {
        register(&registry, full_plugin(id, shared(id))).unwrap();
    }
}

/// The ids of plugins may start with the same letters.
#[test]
fn ar3_a_plugin_is_not_mixed_up_with_one_whose_id_starts_the_same_way() {
    let registry = Registry::new();
    for id in ["a", "ab", "a-b"] {
        register(&registry, full_plugin(id, shared(id))).unwrap();
    }
    for id in ["a", "ab", "a-b"] {
        assert_eq!(registry.contributions(id).len(), SHARED);
    }
    registry.withdraw_all("a").unwrap();
    assert!(registry.contributions("a").is_empty());
    assert_eq!(contribution_count(&registry), 2 * SHARED);
    registry.unregister("a").unwrap();
    for id in ["ab", "a-b"] {
        assert_eq!(registry.contributions(id).len(), SHARED);
        assert!(registry.find::<Command>(&format!("{id}.command")).is_some());
    }
}

/// A contribution that is added later must be what one in a manifest must be.
#[test]
fn ag6_a_contribution_that_is_added_later_is_checked_too() {
    let registry = Registry::new();
    register(&registry, plugin("a", Vec::new())).unwrap();
    let mut no_text = setting("a.setting", 1);
    no_text.description_key = "missing".into();
    let wrong_default = Setting {
        kind: ValueKind::Text,
        ..setting("a.setting", 1)
    };
    let cases: Vec<(&str, Contribution)> = vec![
        ("contribution.invalid-id", setting("a.X", 1).into()),
        ("contribution.foreign-id", setting("b.setting", 1).into()),
        ("contribution.invalid-id", key_binding("").into()),
        ("strings.missing-text", no_text.into()),
        ("plugin.missing-handler", command("a.command").into()),
        ("settings.default-kind", wrong_default.into()),
    ];
    let mut changes = registry.subscribe();
    for (code, contribution) in cases {
        let error = registry.contribute("a", contribution).unwrap_err();
        assert_eq!(error.code, code);
        assert_complete(&error);
    }
    assert_eq!(contribution_count(&registry), 0);
    assert_eq!(changes.try_next(), None);
}

/// What a contribution needs a handler for, and the handler.
#[test]
fn ag6_a_contribution_without_its_handler_is_refused() {
    let handler = |contribution: &Contribution| match contribution {
        Contribution::Command(_) => Some("command-handler"),
        Contribution::ToolWindow(_) => Some("tool-window-handler"),
        Contribution::DocumentListener(_) => Some("document-handler"),
        Contribution::ProjectListener(_) => Some("project-handler"),
        Contribution::LanguageProvider(_) => Some("language-handler"),
        Contribution::SearchSource(_) => Some("search-handler"),
        Contribution::BackgroundTask(_) => Some("background-handler"),
        Contribution::VcsProvider(_) => Some("vcs-handler"),
        Contribution::PickList(_) => Some("pick-list-handler"),
        Contribution::TerminalProvider(_) => Some("terminal-handler"),
        // Not of their own: the one of their command.
        Contribution::TextPrompt(_) | Contribution::Confirmation(_) => Some("command-handler"),
        _ => None,
    };
    for contribution in everything("a") {
        let expected = handler(&contribution);
        let contributions = match contribution {
            Contribution::TextPrompt(_) | Contribution::Confirmation(_) => {
                with_command(contribution)
            }
            contribution => vec![contribution],
        };
        let registered = register(&Registry::new(), plugin("a", contributions));
        let Some(handler) = expected else {
            registered.unwrap();
            continue;
        };
        let error = registered.expect_err(handler);
        assert_eq!(error.code, "plugin.missing-handler");
        assert_eq!(error.message, format!("the plugin has no {handler}"));
        assert_complete(&error);
    }
    // A provider that only publishes diagnostics is never asked.
    let provider = LanguageProvider {
        features: Vec::new(),
        ..language_provider("a.language")
    };
    register(&Registry::new(), plugin("a", vec![provider.into()])).unwrap();
}

#[test]
fn ag6_a_language_provider_says_which_languages_and_characters() {
    let provider = |change: fn(&mut LanguageProvider)| {
        let mut provider = language_provider("a.language");
        change(&mut provider);
        let plugin = full_plugin("a", vec![provider.into()]);
        register(&Registry::new(), plugin)
    };
    provider(|provider| provider.completion_triggers = vec!["й".into(), "\"".into()]).unwrap();
    // Without languages: for all of them (PL-8, 0.4).
    provider(|provider| provider.languages.clear()).unwrap();
    for (code, change) in [
        (
            "languages.unknown",
            (|provider| provider.languages = vec!["cobol".into()]) as fn(&mut LanguageProvider),
        ),
        ("languages.unknown", |provider| {
            provider.languages = vec!["typescript".into(), "TypeScript".into()];
        }),
        ("languages.invalid-provider", |provider| {
            provider.completion_triggers = vec![".".into(), "=>".into()];
        }),
        ("languages.invalid-provider", |provider| {
            provider.signature_triggers = vec!["".into()];
        }),
    ] {
        let error = provider(change).expect_err(code);
        assert_eq!(error.code, code);
        assert_eq!(error.place, "plugin a, language provider a.language");
        assert_complete(&error);
    }

    let listener = DocumentListener {
        languages: vec!["cobol".into()],
        selections: false,
    };
    let error = register(&Registry::new(), full_plugin("a", vec![listener.into()])).unwrap_err();
    assert_eq!(error.code, "languages.unknown");
    assert!(error.expected.contains("typescriptreact"), "{error}");
}

/// The questions of the contract that only built-in plugins have need a handler of their own: a provider that names such a
/// feature has it, one without the feature needs none.
#[test]
fn api_a_provider_of_highlights_has_their_handler() {
    let registered = |features: Vec<Feature>, has_the_handler: bool| {
        let provider = LanguageProvider {
            features,
            ..language_provider("a.language")
        };
        let mut plugin = full_plugin("a", vec![provider.into()]);
        if !has_the_handler {
            plugin.handlers.code_insight_handler = None;
        }
        register(&Registry::new(), plugin)
    };
    registered(vec![Feature::DocumentHighlights], true).unwrap();
    registered(vec![Feature::Hover], false).unwrap();
    let error = registered(vec![Feature::Hover, Feature::DocumentHighlights], false).unwrap_err();
    assert_eq!(error.code, "plugin.missing-handler");
    assert_eq!(error.message, "the plugin has no code-insight-handler");
    assert_complete(&error);
}

/// NAV-8: a click on a mark of what is below asks for the implementations, so a provider of marks has
/// them; without the marks it needs none.
#[test]
fn nav8_a_provider_of_line_marks_has_the_implementations() {
    let provider = |features: Vec<Feature>| {
        let provider = LanguageProvider {
            features,
            ..language_provider("a.language")
        };
        register(&Registry::new(), full_plugin("a", vec![provider.into()]))
    };
    provider(vec![Feature::LineMarks, Feature::Implementation]).unwrap();
    provider(vec![Feature::Usages]).unwrap();
    let error = provider(vec![Feature::Usages, Feature::LineMarks]).unwrap_err();
    assert_eq!(error.code, "languages.invalid-provider");
    assert_eq!(error.place, "plugin a, language provider a.language");
    assert!(error.message.contains("line-marks"), "{error}");
    assert_complete(&error);
}

/// What is not a command id can never be run by the button.
#[test]
fn ag6_a_button_of_a_notification_runs_a_command() {
    let error = register(
        &Registry::new(),
        full_plugin("a", vec![notification("a.notification", "Install").into()]),
    )
    .unwrap_err();
    assert_eq!(error.code, "contribution.invalid-id");
    assert_eq!(error.place, "plugin a, notification a.notification");
}

/// SEC-3: the place and the content are pinned in the manifest.
#[test]
fn sec3_a_download_has_a_secure_address_and_a_checksum() {
    let sha512 = |digits: &str| format!("{digits}==");
    let register = |url: &str, sha512: &str| {
        let download = Download {
            url: url.into(),
            sha512: sha512.into(),
            ..download("a.download")
        };
        register(&Registry::new(), full_plugin("a", vec![download.into()]))
    };
    let good = sha512(&"aB3+/".repeat(18)[..86]);
    register("https://registry.npmjs.org/a.tgz", &good).unwrap();
    for (url, sha512) in [
        ("http://registry.npmjs.org/a.tgz", good.as_str()),
        ("file:///a.tgz", &good),
        ("", &good),
        ("https://a.org/a", ""),
        ("https://a.org/a", &good[1..]),
        ("https://a.org/a", &format!("sha512-{good}")),
        ("https://a.org/a", &sha512(&"*".repeat(86))),
        ("https://a.org/a", &"a".repeat(88)),
        ("https://a.org/a", &sha512(&"a".repeat(90))),
    ] {
        let error = register(url, sha512).expect_err(&format!("{url} {sha512}"));
        assert_eq!(error.code, "downloads.invalid", "{url} {sha512}");
        assert_eq!(error.place, "plugin a, download a.download");
        assert_complete(&error);
    }
}

#[test]
fn qa4_a_message_of_a_plugin_is_put_together_in_its_language() {
    let registry = Registry::new();
    let mut translated = plugin("a", Vec::new());
    translated.manifest.strings[0].toml = "title = \"A\"\nfound = \"%{count} in %{file}\"".into();
    translated.manifest.strings.push(StringResource {
        locale: "ru".into(),
        toml: "found = \"в %{file}: %{count}\"".into(),
    });
    register(&registry, translated).unwrap();
    let message = Message::new("found")
        .with("count", "3")
        .with("file", "a.ts");
    assert_eq!(registry.message("a", &message, "en"), "3 in a.ts");
    assert_eq!(registry.message("a", &message, "ru"), "в a.ts: 3");
    assert_eq!(registry.message("b", &message, "en"), "found");
}

/// UI-4: what the button of a window does is an action.
#[test]
fn ui4_a_tool_window_names_the_command_that_shows_it() {
    let window = |toggle: &str| -> Contribution {
        ToolWindow {
            toggle_command: toggle.into(),
            ..tool_window("a.window", ContentKind::Tree)
        }
        .into()
    };
    let with_parameter: Contribution = Command {
        parameters: vec![Parameter {
            name: "window".into(),
            kind: ValueKind::Text,
            required: true,
        }],
        ..command("a.needs")
    }
    .into();
    let registry = Registry::new();
    register(
        &registry,
        full_plugin("b", vec![command("b.command").into()]),
    )
    .unwrap();
    for (toggle, message) in [
        ("a.absent", "the plugin contributes no command `a.absent`"),
        ("b.command", "the plugin contributes no command `b.command`"),
        ("a.needs", "the command `a.needs` has required parameters"),
    ] {
        let listed = vec![window(toggle), with_parameter.clone()];
        let error = register(&registry, full_plugin("a", listed)).expect_err(toggle);
        assert_eq!(error.code, "tool-windows.toggle-command");
        assert_eq!(error.place, "plugin a, tool window a.window");
        assert_eq!(error.message, message);
        assert_complete(&error);
    }
    // In any order, and later too.
    let listed = vec![window("a.command"), command("a.command").into()];
    register(&registry, full_plugin("a", listed)).unwrap();
    let second = ToolWindow {
        toggle_command: "a.command".into(),
        ..tool_window("a.second", ContentKind::Tree)
    };
    registry.contribute("a", second.clone()).unwrap();
    let third = ToolWindow {
        id: "a.third".into(),
        toggle_command: "b.command".into(),
        ..second
    };
    let error = registry.contribute("a", third).unwrap_err();
    assert_eq!(error.code, "tool-windows.toggle-command");
}

#[test]
fn ui6_the_choices_of_a_setting_are_values_of_it() {
    let choice = |value: Value| SettingChoice {
        value,
        title_key: "title".into(),
    };
    let register = |default: Value, choices: Vec<Value>| {
        let setting = Setting {
            choices: choices.into_iter().map(choice).collect(),
            ..setting("a.setting", default)
        };
        register(&Registry::new(), full_plugin("a", vec![setting.into()]))
    };
    register("b".into(), vec!["a".into(), "b".into()]).unwrap();
    register(2.into(), vec![1.into(), 2.into()]).unwrap();
    for (default, choices, message) in [
        (
            Value::from("c"),
            vec!["a".into(), "b".into()],
            "is not one of the choices",
        ),
        (
            "a".into(),
            vec!["a".into(), 1.into()],
            "a choice has the kind integer",
        ),
        ("a".into(), vec!["a".into(), "a".into()], "is listed twice"),
    ] {
        let error = register(default, choices).expect_err(message);
        assert_eq!(error.code, "settings.invalid-choices");
        assert_eq!(error.place, "plugin a, setting a.setting");
        assert!(error.message.contains(message), "{error}");
        assert_complete(&error);
    }
    // A choice is shown.
    let nameless = Setting {
        choices: vec![SettingChoice {
            value: "a".into(),
            title_key: "absent".into(),
        }],
        ..setting("a.setting", "a")
    };
    let plugin = full_plugin("a", vec![nameless.into()]);
    let error = super::tests::register(&Registry::new(), plugin).unwrap_err();
    assert_eq!(error.code, "strings.missing-text");
}

/// PL-5: open to third-party plugins.
#[test]
fn pl5_a_menu_item_names_a_command_and_a_menu() {
    let registry = Registry::new();
    let window = || Menu::ToolWindow("b.window".into());
    let items = vec![
        menu_item("absent.command", Menu::Editor).into(),
        menu_item("b.command", window()).into(),
        // The same command may be in several menus.
        menu_item("b.command", Menu::Editor).into(),
    ];
    let plugin = plugin("a", items);
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    for item in [
        menu_item("Open", Menu::Editor),
        menu_item("b.command", Menu::ToolWindow("Window".into())),
        menu_item(
            "b.command",
            Menu::ToolWindowTitle(TitleItem {
                window: "Window".into(),
                setting: None,
                value: None,
            }),
        ),
    ] {
        let error = registry.contribute("a", item).unwrap_err();
        assert_eq!(error.code, "contribution.invalid-id");
        assert_complete(&error);
    }
}

#[test]
fn ag6_a_plugin_is_registered_with_all_its_contributions_or_not_at_all() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let mut contributions = everything("a");
    contributions.push(command("other.command").into());
    register(&registry, full_plugin("a", contributions)).unwrap_err();

    assert_eq!(registry.plugin("a"), None);
    assert_eq!(contribution_count(&registry), 0);
    assert_eq!(changes.try_next(), None);
}

#[test]
fn ar3_a_contribution_is_removed_alone() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();
    let id = registry.find::<Command>("a.command").unwrap().id;

    registry.withdraw(id).unwrap();
    assert!(registry.find::<Command>("a.command").is_none());
    assert!(registry.get::<Command>(id).is_none());
    assert_eq!(contribution_count(&registry), POINTS - 1);
    let error = registry.withdraw(id).unwrap_err();
    assert_eq!(error.code, "contribution.unknown");
    assert_complete(&error);

    // The id is free again; the old handle stays dead.
    let again = registry.contribute("a", command("a.command")).unwrap();
    assert_ne!(again, id);
    registry.withdraw(id).unwrap_err();
    // Of the contribution added last too.
    registry.withdraw(again).unwrap();
    let last = registry.contribute("a", command("a.command")).unwrap();
    assert_ne!(last, again);
    for (id, _) in registry.contributions("a") {
        registry.withdraw(id).unwrap();
    }
    assert_eq!(contribution_count(&registry), 0);
}

#[test]
fn ar3_all_contributions_of_a_plugin_are_removed_at_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", shared("a"))).unwrap();
    register(&registry, full_plugin("b", shared("b"))).unwrap();

    registry.withdraw_all("a").unwrap();
    assert_eq!(contribution_count(&registry), SHARED);
    assert!(registry.contributions("a").is_empty());
    assert_eq!(registry.contributions("b").len(), SHARED);
    registry.contribute("a", command("a.command")).unwrap();

    registry.unregister("b").unwrap();
    assert_eq!(registry.plugin("b"), None);
    assert_eq!(contribution_count(&registry), 1);

    for error in [
        registry.unregister("b").unwrap_err(),
        registry.withdraw_all("b").unwrap_err(),
        registry.contribute("b", command("b.command")).unwrap_err(),
    ] {
        assert_eq!(error.code, "plugin.unknown");
        assert_eq!(error.place, "plugin b");
        assert_complete(&error);
    }
}

#[test]
fn ar5_a_point_can_require_a_trust_level() {
    let registry = Registry::with_required_trust(|point| match point {
        ExtensionPoint::ToolWindows => TrustLevel::BuiltIn,
        _ => TrustLevel::ThirdParty,
    });
    let window = || {
        let window = tool_window("acme.a.window", ContentKind::Tree);
        vec![command("acme.a.command").into(), window.into()]
    };

    let error = registry
        .register(full_plugin("acme.a", window()), TrustLevel::ThirdParty)
        .unwrap_err();
    assert_eq!(error.code, "contribution.trust");
    assert_eq!(error.place, "plugin acme.a, tool window acme.a.window");
    assert_eq!(error.expected, "a built-in plugin");
    assert_complete(&error);

    let other = vec![command("acme.a.command").into()];
    registry
        .register(full_plugin("acme.a", other), TrustLevel::ThirdParty)
        .unwrap();
    let error = registry
        .contribute("acme.a", tool_window("acme.a.window", ContentKind::Tree))
        .unwrap_err();
    assert_eq!(error.code, "contribution.trust");

    registry.unregister("acme.a").unwrap();
    registry
        .register(full_plugin("acme.a", window()), TrustLevel::BuiltIn)
        .unwrap();
}

/// AR-5, SEC-1: what is open to third-party plugins in 0.4 (docs/decisions/0069, 0070): each open point takes a
/// third-party plugin, each closed one refuses it. A language provider is open with quick fixes only
/// (`pl8_a_third_party_language_provider_gives_quick_fixes_only`).
#[test]
fn ar5_the_points_that_are_not_in_the_specification_are_for_built_in_plugins_only() {
    let closed = [
        ExtensionPoint::BackgroundTasks,
        ExtensionPoint::Downloads,
        ExtensionPoint::EditorViews,
        ExtensionPoint::VcsProviders,
        ExtensionPoint::TerminalProviders,
    ];
    for point in ExtensionPoint::ALL {
        let expected = match closed.contains(&point) {
            true => TrustLevel::BuiltIn,
            false => TrustLevel::ThirdParty,
        };
        assert_eq!(point.required_trust(), expected, "{point}");
    }

    let registry = Registry::new();
    let mut refused = Vec::new();
    for contribution in everything("acme.a") {
        let point = ExtensionPoint::of(&contribution);
        let plugin = full_plugin("acme.a", with_command(contribution));
        match registry.register(plugin, TrustLevel::ThirdParty) {
            Ok(_) => registry.unregister("acme.a").unwrap(),
            Err(error) => {
                assert_eq!(error.code, "contribution.trust", "{point}: {error}");
                assert_eq!(error.expected, "a built-in plugin");
                let what = match point {
                    // The one of `everything` has completion and the rest.
                    ExtensionPoint::LanguageProviders => {
                        "a language provider with features other than code-actions".to_owned()
                    }
                    point => format!("to the point \"{point}\""),
                };
                assert!(error.message.contains(&what), "{error}");
                assert_complete(&error);
                refused.push(point);
            }
        }
    }
    let mut expected = closed.to_vec();
    expected.push(ExtensionPoint::LanguageProviders);
    expected.sort();
    refused.sort();
    assert_eq!(
        refused, expected,
        "the points that refuse a third-party plugin"
    );

    let open = full_plugin("acme.a", everything_open("acme.a"));
    registry.register(open, TrustLevel::ThirdParty).unwrap();
    let points: BTreeSet<_> = registry
        .contributions("acme.a")
        .into_iter()
        .map(|(_, point)| point)
        .collect();
    assert_eq!(points.len(), POINTS - expected.len());
    for contribution in [
        Contribution::from(process("acme.a.other-process")),
        background_task("acme.a.task", false).into(),
    ] {
        let error = registry.contribute("acme.a", contribution.clone());
        let point = ExtensionPoint::of(&contribution);
        match closed.contains(&point) {
            true => assert_eq!(error.unwrap_err().code, "contribution.trust"),
            false => assert!(error.is_ok(), "{point}: {error:?}"),
        }
    }
}

#[test]
fn pl4_a_plugin_for_another_api_version_is_rejected() {
    let with_api_version = |api_version: &str| {
        let mut plugin = plugin("a", Vec::new());
        plugin.manifest.api_version = api_version.into();
        register(&Registry::new(), plugin)
    };
    with_api_version("0.4.0").unwrap();
    // 0.4.1 added a function (UI-10, docs/decisions/0115): a plugin for 0.4.0 is registered still.
    with_api_version("0.4.1").unwrap();
    // 0.4.2 added two icons (UI-18, docs/decisions/0143): plugins for 0.4.0 and 0.4.1 are registered still.
    with_api_version("0.4.2").unwrap();
    // 0.4.3 added the pictures of a plugin, its author and two queries of a grammar (docs/decisions/0216, section 5).
    with_api_version("0.4.3").unwrap();
    // A plugin for 0.3 is not registered by the core of 0.4, as one for 0.2 was not by 0.3
    // (docs/decisions/0070): before 1.0 a minor version breaks, the rule of Cargo's `^`.
    for version in [
        "0.0.1", "0.1.0", "0.2.0", "0.3.0", "0.3.9", "0.4.4", "0.5.0", "1.0.0",
    ] {
        let error = with_api_version(version).unwrap_err();
        assert_eq!(error.code, "plugin.incompatible-api");
        assert_eq!(error.place, "plugin a, api-version");
        assert_eq!(
            error.expected,
            format!("a version that the API 0.4.3 is compatible with: `^{version}` holds for it")
        );
        assert_complete(&error);
        // Older: migrate the plugin, as the changelog says; newer: update the application.
        let older = version < "0.4.0";
        assert_eq!(error.fix.contains("changelog"), older, "{version}: {error}");
        assert_eq!(
            error.message.contains("breaks it"),
            older,
            "{version}: {error}"
        );
        assert_eq!(
            error.fix == "update the application",
            !older,
            "{version}: {error}"
        );
    }
    for version in ["", "0.1", "^0.1.0", "latest"] {
        let error = with_api_version(version).unwrap_err();
        assert_eq!(error.code, "plugin.invalid-version");
        assert_complete(&error);
    }
}

fn nameless_parameter(name: &str) -> Plugin {
    let command = Command {
        parameters: vec![Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: false,
        }],
        ..command("a.command")
    };
    full_plugin("a", vec![command.into()])
}

#[test]
fn ag6_a_broken_manifest_is_reported_with_the_place() {
    let cases: Vec<(&str, &str, Plugin)> = vec![
        ("plugin.invalid-id", "plugin A b", plugin("A b", Vec::new())),
        ("plugin.invalid-version", "plugin a, version", {
            let mut plugin = plugin("a", Vec::new());
            plugin.manifest.version = "one".into();
            plugin
        }),
        ("strings.invalid-resource", "plugin a, strings `ru`", {
            let mut plugin = plugin("a", Vec::new());
            plugin.manifest.strings.push(StringResource {
                locale: "ru".into(),
                toml: "=".into(),
            });
            plugin
        }),
        (
            "contribution.invalid-id",
            "plugin a, command a.X",
            full_plugin("a", vec![command("a.X").into()]),
        ),
        (
            "contribution.foreign-id",
            "plugin a, theme b.theme",
            plugin("a", vec![theme("b.theme").into()]),
        ),
        (
            "contribution.invalid-id",
            "plugin a, key binding cmd-1 of ",
            plugin("a", vec![key_binding("").into()]),
        ),
        (
            "plugin.missing-handler",
            "plugin a, command a.command",
            plugin("a", vec![command("a.command").into()]),
        ),
        (
            "plugin.missing-handler",
            "plugin a, tool window a.window",
            plugin("a", vec![tool_window("a.window", ContentKind::Text).into()]),
        ),
        (
            "commands.duplicate-parameter",
            "plugin a, command a.command",
            {
                let parameter = Parameter {
                    name: "path".into(),
                    kind: ValueKind::Text,
                    required: true,
                };
                let command = Command {
                    parameters: vec![parameter.clone(), parameter],
                    ..command("a.command")
                };
                full_plugin("a", vec![command.into()])
            },
        ),
        (
            "commands.invalid-parameter",
            "plugin a, command a.command",
            nameless_parameter(""),
        ),
        (
            "commands.invalid-parameter",
            "plugin a, command a.command",
            nameless_parameter(" \t"),
        ),
        ("strings.invalid-resource", "plugin a, strings `en`", {
            let mut plugin = plugin("a", Vec::new());
            let toml = &mut plugin.manifest.strings[0].toml;
            toml.push_str("\n\"x.y\" = \"first\"\n[x]\ny = \"second\"");
            plugin
        }),
        ("settings.default-kind", "plugin a, setting a.setting", {
            let setting = Setting {
                kind: ValueKind::Text,
                ..setting("a.setting", 1)
            };
            plugin("a", vec![setting.into()])
        }),
    ];
    for (code, place, plugin) in cases {
        let error = register(&Registry::new(), plugin).unwrap_err();
        assert_eq!((error.code.as_str(), error.place.as_str()), (code, place));
        assert_complete(&error);
    }
}

#[test]
fn qa4_every_text_of_a_contribution_must_be_in_english() {
    for contribution in everything("a") {
        let has_text = has_text(&contribution);
        let mut plugin = full_plugin("a", with_named_command(contribution));
        plugin.manifest.name_key = "name".into();
        plugin.manifest.strings = vec![
            StringResource {
                locale: "en".into(),
                toml: "name = \"A\"".into(),
            },
            StringResource {
                locale: "ru".into(),
                toml: "name = \"A\"\ntitle = \"Заголовок\"".into(),
            },
        ];
        match register(&Registry::new(), plugin) {
            Ok(_) => assert!(!has_text),
            Err(error) => {
                assert!(has_text, "{error}");
                assert_eq!(error.code, "strings.missing-text");
                assert_complete(&error);
            }
        }
    }
}

/// The command that a tool window names has another text.
fn with_named_command(contribution: Contribution) -> Vec<Contribution> {
    let mut contributions = with_command(contribution);
    if let [Contribution::Command(command), _] = contributions.as_mut_slice() {
        command.title_key = "name".into();
    }
    contributions
}

/// The name of the plugin is a text too.
#[test]
fn ui6_a_plugin_has_a_name() {
    let registry = Registry::new();
    let mut named = plugin("a", Vec::new());
    named.manifest.strings.push(StringResource {
        locale: "ru".into(),
        toml: "title = \"Имя\"".into(),
    });
    register(&registry, named).unwrap();
    assert_eq!(registry.plugin_name("a", "ru").as_deref(), Some("Имя"));
    assert_eq!(registry.plugin_name("a", "de").as_deref(), Some("Title"));
    assert_eq!(registry.plugin_name("b", "en"), None);

    for (key, toml) in [
        ("absent", "title = \"A\""),
        ("title", "title = \" \""),
        ("title", ""),
    ] {
        let mut nameless = plugin("b", Vec::new());
        nameless.manifest.name_key = key.into();
        nameless.manifest.strings[0].toml = toml.into();
        let error = register(&registry, nameless).expect_err(toml);
        assert_eq!(error.code, "strings.missing-text");
        assert!(error.place.starts_with("plugin b, name-key"), "{error}");
        assert_complete(&error);
    }
}

/// An action without a title is an empty row of the palette.
#[test]
fn qa4_every_text_of_a_contribution_has_something_to_see() {
    for contribution in everything("a") {
        for blank in ["", " ", "\\t \\n\u{a0}"] {
            let mut plugin = full_plugin("a", with_named_command(contribution.clone()));
            plugin.manifest.name_key = "name".into();
            plugin.manifest.strings[0].toml = format!("name = \"A\"\ntitle = \"{blank}\"");
            let registered = register(&Registry::new(), plugin);
            if !has_text(&contribution) {
                registered.unwrap();
                continue;
            }
            let error = registered.unwrap_err();
            assert_eq!(error.code, "strings.missing-text");
            assert!(error.place.ends_with(", strings `en`"), "{}", error.place);
            assert!(error.place.starts_with("plugin a, "), "{}", error.place);
            assert_eq!(error.message, "the text `title` is empty");
            assert_complete(&error);
        }
    }

    // A text that no contribution shows may be anything.
    let mut plugin = full_plugin("a", vec![command("a.command").into()]);
    plugin.manifest.strings[0].toml = "title = \"Title\"\nother = \"\"".into();
    plugin.manifest.strings.push(StringResource {
        locale: "de".into(),
        toml: "other = \"\"".into(),
    });
    register(&Registry::new(), plugin).unwrap();

    // Another language.
    let mut plugin = full_plugin("a", vec![command("a.command").into()]);
    plugin.manifest.name_key = "name".into();
    plugin.manifest.strings[0].toml = "name = \"A\"\ntitle = \"Title\"".into();
    plugin.manifest.strings.push(StringResource {
        locale: "ru".into(),
        toml: "title = \" \"".into(),
    });
    let error = register(&Registry::new(), plugin).unwrap_err();
    assert_eq!(error.code, "strings.missing-text");
    assert_eq!(error.place, "plugin a, command a.command, strings `ru`");
}

#[test]
fn qa4_a_text_comes_from_the_resources_of_the_plugin() {
    let registry = Registry::new();
    let mut translated = plugin("a", Vec::new());
    translated.manifest.strings.push(StringResource {
        locale: "ru".into(),
        toml: "title = \"Заголовок\"".into(),
    });
    register(&registry, translated).unwrap();

    assert_eq!(registry.text("a", "title", "ru"), "Заголовок");
    assert_eq!(registry.text("a", "title", "de"), "Title");
    assert_eq!(registry.text("a", "missing", "en"), "missing");
    assert_eq!(registry.text("b", "title", "en"), "title");
}

#[test]
fn ar3_subscribers_see_the_changes_in_order() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let mut dropped = registry.subscribe();
    let plugin = register(&registry, full_plugin("a", everything("a"))).unwrap();
    let mut late = registry.subscribe();
    let contributions = registry.contributions("a");
    registry.unregister("a").unwrap();

    assert_eq!(
        changes.try_next(),
        Some(Change::PluginRegistered(plugin.clone()))
    );
    for &(id, point) in &contributions {
        let plugin = plugin.clone();
        assert_eq!(
            changes.try_next(),
            Some(Change::Added { point, id, plugin })
        );
    }
    for changes in [&mut changes, &mut late] {
        for &(id, point) in &contributions {
            let plugin = plugin.clone();
            assert_eq!(
                changes.try_next(),
                Some(Change::Removed { point, id, plugin })
            );
        }
        let unregistered = Some(Change::PluginUnregistered(plugin.clone()));
        assert_eq!(changes.try_next(), unregistered);
        assert_eq!(changes.try_next(), None);
    }

    assert!(dropped.try_next().is_some());
    drop(dropped);
    register(&registry, full_plugin("b", everything("b"))).unwrap();
    assert_eq!(lock(&registry.state).subscribers.len(), 2);
    let next = block_on(changes.next());
    assert_eq!(next, Some(Change::PluginRegistered(PluginId::new("b"))));

    drop(registry);
    while late.try_next().is_some() {}
    assert_eq!(block_on(late.next()), None);
}

#[test]
fn rel1_dropped_subscriptions_are_not_collected() {
    let registry = Registry::new();
    let _changes = registry.subscribe();
    for _ in 0..10 {
        drop(registry.subscribe());
    }
    assert_eq!(lock(&registry.state).subscribers.len(), 2);
}

#[test]
fn ar4_a_waiting_subscriber_is_woken_by_a_change_on_another_thread() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let thread = std::thread::spawn({
        let registry = registry.clone();
        move || register(&registry, plugin("a", Vec::new()))
    });
    assert!(matches!(
        block_on(changes.next()),
        Some(Change::PluginRegistered(_))
    ));
    thread.join().unwrap().unwrap();
}

/// Whoever does not read its changes for long loses none of them.
#[test]
fn ar3_a_subscriber_gets_every_change_however_late_it_reads() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    register(&registry, full_plugin("a", Vec::new())).unwrap();
    for n in 0..1_000 {
        let theme = theme(&format!("a.theme-{n}"));
        registry.contribute("a", theme).unwrap();
    }
    registry.unregister("a").unwrap();
    let registered = Change::PluginRegistered(PluginId::new("a"));
    assert_eq!(changes.try_next(), Some(registered));
    let (mut added, mut removed) = (0, 0);
    loop {
        match changes.try_next() {
            Some(Change::Added { .. }) => added += 1,
            Some(Change::Removed { .. }) => removed += 1,
            last => {
                let plugin = PluginId::new("a");
                assert_eq!(last, Some(Change::PluginUnregistered(plugin)));
                break;
            }
        }
    }
    assert_eq!((added, removed), (1_000, 1_000));
    assert_eq!(changes.try_next(), None);
}

/// How many handlers a plugin may have.
const HANDLERS: usize = 12;

/// Handlers whose `drop` does what the test says. One value per handler, as in a plugin with a type for
/// each of them.
fn with_drop(plugin: Plugin, on_drop: impl Fn() + Clone + Send + Sync + 'static) -> Plugin {
    struct OnDrop<F: Fn()>(F);

    impl<F: Fn()> Drop for OnDrop<F> {
        fn drop(&mut self) {
            (self.0)();
        }
    }

    let handlers = || {
        let on_drop = OnDrop(on_drop.clone());
        handlers(move |_| {
            let _captured = &on_drop;
            ready(Ok(()))
        })
    };
    Plugin {
        handlers: Handlers {
            command_handler: handlers().command_handler,
            settings_handler: handlers().settings_handler,
            tool_window_handler: handlers().tool_window_handler,
            document_handler: handlers().document_handler,
            project_handler: handlers().project_handler,
            language_handler: handlers().language_handler,
            search_handler: handlers().search_handler,
            background_handler: handlers().background_handler,
            vcs_handler: handlers().vcs_handler,
            pick_list_handler: handlers().pick_list_handler,
            terminal_handler: handlers().terminal_handler,
            code_insight_handler: handlers().code_insight_handler,
        },
        ..plugin
    }
}

/// Plugins that are refused, for every reason there is.
fn refused(on_drop: impl Fn() + Clone + Send + Sync + 'static) -> Vec<(&'static str, Plugin)> {
    let changed = |change: fn(&mut Plugin)| {
        let mut plugin = plugin("a", Vec::new());
        change(&mut plugin);
        with_drop(plugin, on_drop.clone())
    };
    vec![
        ("plugin.invalid-id", changed(|a| a.manifest.id = "A".into())),
        (
            "plugin.invalid-version",
            changed(|a| a.manifest.version = "one".into()),
        ),
        (
            "plugin.incompatible-api",
            changed(|a| a.manifest.api_version = "9.0.0".into()),
        ),
        (
            "strings.invalid-resource",
            changed(|a| a.manifest.strings[0].toml = "=".into()),
        ),
        ("plugin.duplicate", changed(|a| a.manifest.id = "b".into())),
        (
            "plugin.namespace",
            changed(|a| a.manifest.id = "b.c".into()),
        ),
        (
            "contribution.foreign-id",
            changed(|a| a.manifest.contributions = vec![theme("c.theme").into()]),
        ),
        (
            "contribution.duplicate",
            changed(|a| {
                a.manifest.contributions = vec![theme("a.x").into(), theme("a.x").into()];
            }),
        ),
    ]
}

/// REL-1: the handlers are foreign code when they are dropped too. Every one is dropped on its own: a
/// panic of one of them while another one unwinds would end the process.
#[test]
fn rel1_handlers_that_panic_in_their_drop_harm_nobody() {
    let dropped = Arc::new(AtomicUsize::new(0));
    let on_drop = {
        let dropped = dropped.clone();
        move || {
            dropped.fetch_add(1, Ordering::SeqCst);
            panic!("dropped");
        }
    };
    for with_runtime in [false, true] {
        dropped.store(0, Ordering::SeqCst);
        let registry = Registry::new();
        let runtime = ManualRuntime::new();
        if with_runtime {
            Calls::new(registry.clone(), runtime.clone());
        }
        register(&registry, plugin("b", Vec::new())).unwrap();
        let refused = refused(on_drop.clone());
        let mut count = refused.len();
        for (code, plugin) in refused {
            assert_eq!(register(&registry, plugin).unwrap_err().code, code);
        }
        let plugin = with_drop(plugin("a", Vec::new()), on_drop.clone());
        register(&registry, plugin).unwrap();
        registry.unregister("a").unwrap();
        count += 1;

        runtime.run();
        eventually(|| dropped.load(Ordering::SeqCst) == HANDLERS * count);
        let error = registry.unregister("a").unwrap_err();
        assert_eq!(error.code, "plugin.unknown", "the registry goes on");
    }
}

/// AR-4: the thread that draws may remove a plugin, and the plugin decides what its `drop` does.
#[test]
fn ar4_nobody_waits_for_the_drop_of_handlers() {
    let (gate, dropping) = (Gate::new(), Arc::new(AtomicUsize::new(0)));
    let on_drop = {
        let (gate, dropping) = (gate.clone(), dropping.clone());
        move || {
            dropping.fetch_add(1, Ordering::SeqCst);
            gate.block();
        }
    };
    let registry = Registry::new();
    register(&registry, plugin("b", Vec::new())).unwrap();
    let refused = refused(on_drop.clone());
    let count = refused.len() + 1;
    let removed = with_drop(plugin("a", Vec::new()), on_drop);
    let thread = thread::spawn(move || {
        for (_, plugin) in refused {
            register(&registry, plugin).unwrap_err();
        }
        register(&registry, removed).unwrap();
        registry.unregister("a").unwrap();
    });
    eventually(|| thread.is_finished());
    thread.join().unwrap();
    // Every `drop` is at its first handler.
    eventually(|| dropping.load(Ordering::SeqCst) == count);
    gate.open();
    eventually(|| dropping.load(Ordering::SeqCst) == HANDLERS * count);
}

/// With a runtime its tasks drop the handlers, whoever removed the plugin.
#[test]
fn ar4_handlers_are_dropped_by_a_task_of_the_runtime() {
    let registry = Registry::new();
    let runtime = ManualRuntime::new();
    Calls::new(registry.clone(), runtime.clone());
    let threads = Arc::new(Mutex::new(Vec::new()));
    let on_drop = {
        let threads = threads.clone();
        move || lock(&threads).push(thread::current().id())
    };
    register(
        &registry,
        with_drop(plugin("a", Vec::new()), on_drop.clone()),
    )
    .unwrap();
    register(&registry, with_drop(plugin("a", Vec::new()), on_drop)).unwrap_err();
    let remover = registry.clone();
    let removed = thread::spawn(move || remover.unregister("a"));
    removed.join().unwrap().unwrap();
    assert!(lock(&threads).is_empty());
    runtime.run();
    assert_eq!(*lock(&threads), [thread::current().id(); 2 * HANDLERS]);
}

#[test]
fn rel1_dropping_a_plugin_may_use_the_registry() {
    let registry = Registry::new();
    let plugins = Arc::new(AtomicUsize::new(usize::MAX));
    let on_drop = {
        let (registry, plugins) = (registry.clone(), plugins.clone());
        move || plugins.store(registry.plugins().len(), Ordering::SeqCst)
    };
    register(&registry, with_drop(plugin("a", Vec::new()), on_drop)).unwrap();
    registry.unregister("a").unwrap();
    eventually(|| plugins.load(Ordering::SeqCst) == 0);
}

/// REL-1: what makes a plugin is its code as well.
#[test]
fn rel1_a_plugin_that_panics_while_it_is_created_is_refused() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let create = || -> Plugin { panic!("no {}", "luck") };
    let error = registry
        .register_created("themes", create, TrustLevel::BuiltIn)
        .unwrap_err();
    assert_eq!(error.code, "plugin.panic");
    assert_eq!(error.place, "plugin themes");
    assert_eq!(
        error.message,
        "the plugin panicked while it was created: no luck"
    );
    assert_complete(&error);
    assert_eq!(changes.try_next(), None);

    // The same as `register` otherwise.
    let create = || full_plugin("themes", everything("themes"));
    let id = registry
        .register_created("themes", create, TrustLevel::BuiltIn)
        .unwrap();
    assert_eq!(
        registry.plugin("themes").unwrap().trust,
        TrustLevel::BuiltIn
    );
    assert_eq!(id.as_str(), "themes");
    let error = registry
        .register_created("themes", create, TrustLevel::BuiltIn)
        .unwrap_err();
    assert_eq!(error.code, "plugin.duplicate");
}

/// RS-4, SEC-1: what a plugin drew is kept from an agent when the plugin asks to read the secrets or the clipboard, or
/// was allowed to before it stopped asking; writing the clipboard shows nothing of it, a built-in plugin is trusted, and
/// one that is gone may have left its window on the screen.
#[test]
fn rs4_sec1_a_plugin_that_reads_the_secrets_or_the_clipboard_may_show_them() {
    let registry = Registry::new();
    let of = |id: &str, permissions: Permissions, trust| {
        let mut plugin = plugin(id, Vec::new());
        plugin.manifest.permissions = Some(permissions);
        registry.register(plugin, trust).unwrap();
        registry.may_show_private(id)
    };
    let clipboard = |access| Permissions {
        clipboard: vec![access],
        ..Permissions::default()
    };
    let secrets = Permissions {
        secrets: true,
        ..Permissions::default()
    };
    let third = TrustLevel::ThirdParty;
    assert!(of("acme.secrets", secrets.clone(), third));
    assert!(of("acme.reads", clipboard(ClipboardAccess::Read), third));
    assert!(!of("acme.writes", clipboard(ClipboardAccess::Write), third));
    assert!(!of("acme.nothing", Permissions::default(), third));
    registry.set_granted("acme.nothing", secrets.clone());
    assert!(
        registry.may_show_private("acme.nothing"),
        "allowed, not asked any more"
    );
    registry
        .register(plugin("own", Vec::new()), TrustLevel::BuiltIn)
        .unwrap();
    registry.set_granted("own", secrets);
    assert!(!registry.may_show_private("own"));
    assert!(registry.may_show_private("acme.gone"));
}

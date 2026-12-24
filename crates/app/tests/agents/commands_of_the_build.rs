//! RS-13 (docs/decisions/0174): a built-in plugin names a command of another one as a text, and nothing says at the build
//! that there is no such command: the window Project asked for `editor.create-file` and `editor.delete-file`, which nobody
//! registered. Here every command that the built-in plugins of this build name is looked for in the registry of the
//! running program, whose own commands are there too (`app.port-plugin`): the ones of their contributions — items of
//! menus, keys, buttons of the tool windows, fields, questions, notifications — and the ones their code runs.
//!
//! The keys of the default keymap whose command comes with a later stage have a list of their own
//! (`tests/palettes/places.rs`, `golden/keys-without-an-action.txt`).

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        commands::Command,
        dialogs::{Confirmation, TextPrompt},
        keymap::KeyBinding,
        menus::MenuItem,
        notifications::Notification,
        tool_windows::ToolWindow,
        vcs::VcsProvider,
    },
};

use super::control_actions::start;

/// What a plugin names, as `<plugin> names <command> in <where>`, and is not registered.
fn missing<'a>(
    registry: &Registry,
    named: impl IntoIterator<Item = (String, &'a str, String)>,
) -> BTreeSet<String> {
    let named = named.into_iter();
    let missing = named.filter(|(_, _, command)| registry.find::<Command>(command).is_none());
    missing
        .map(|(plugin, place, command)| format!("{plugin} names {command} in {place}"))
        .collect()
}

/// RS-13: every command of a menu, a key, a button, a field, a question or a notification of the built-in plugins is
/// there.
#[test]
fn rs13_every_command_of_the_contributions_is_registered() {
    let (_profile, running) = start(|_| {});
    let registry = running.app.registry.clone();
    let mut named: Vec<(String, &str, String)> = Vec::new();
    for item in registry.all::<MenuItem>() {
        named.push((
            item.plugin.to_string(),
            "a menu",
            item.value.command.clone(),
        ));
    }
    for binding in registry.all::<KeyBinding>() {
        let command = binding.value.command.clone();
        named.push((binding.plugin.to_string(), "a key", command));
    }
    for prompt in registry.all::<TextPrompt>() {
        let command = prompt.value.command.clone();
        named.push((prompt.plugin.to_string(), "a field", command));
    }
    for question in registry.all::<Confirmation>() {
        let command = question.value.command.clone();
        named.push((question.plugin.to_string(), "a question", command));
    }
    for notification in registry.all::<Notification>() {
        for action in &notification.value.actions {
            let plugin = notification.plugin.to_string();
            named.push((plugin, "a notification", action.command.clone()));
        }
    }
    for tool_window in registry.all::<ToolWindow>() {
        let plugin = tool_window.plugin.to_string();
        let toggle = tool_window.value.toggle_command.clone();
        named.push((plugin.clone(), "a tool window", toggle));
        for action in &tool_window.value.actions {
            named.push((plugin.clone(), "a tool window", action.command.clone()));
        }
    }
    for provider in registry.all::<VcsProvider>() {
        let commands = [
            &provider.value.annotation_command,
            &provider.value.diff_command,
        ];
        for command in commands.into_iter().flatten() {
            let plugin = provider.plugin.to_string();
            named.push((plugin, "version control", command.clone()));
        }
    }
    // The test sees what it is about: the menu, the keys and the fields of the window Project.
    #[cfg(feature = "builtin-project-tree")]
    for place in ["a menu", "a key", "a field", "a tool window"] {
        let mut named = named.iter();
        assert!(
            named.any(|(plugin, of, _)| plugin == "project-tree" && *of == place),
            "{place}"
        );
    }
    assert_eq!(missing(&registry, named), BTreeSet::new());
}

/// The files of Rust below a directory, without the ones of tests.
fn sources(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in
        std::fs::read_dir(directory).unwrap_or_else(|error| panic!("{directory:?}: {error}"))
    {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let is_of_tests = matches!(&*name, "tests" | "tests.rs" | "testing" | "testing.rs");
        if is_of_tests || name.ends_with("_tests.rs") {
            continue;
        }
        if path.is_dir() {
            found.extend(sources(&path));
        } else if name.ends_with(".rs") {
            found.push(path);
        }
    }
    found
}

/// The texts of a source that are an id of two parts, as a command is: `"editor.create-file"`. Not the ones of its comments
/// and of its tests, which are the end of the file.
fn ids(source: &str) -> BTreeSet<&str> {
    let code = source.split("#[cfg(test)]\nmod ").next().unwrap_or(source);
    let lines = code
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    // Each second part of a line is between quotes.
    let quoted = lines.flat_map(|line| line.split('"').skip(1).step_by(2));
    let is_part = |part: &str| {
        let mut signs = part.chars();
        signs.next().is_some_and(|sign| sign.is_ascii_lowercase())
            && signs.all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == '-')
    };
    quoted
        .filter(|text| {
            let parts = text.split_once('.');
            parts.is_some_and(|(plugin, name)| is_part(plugin) && is_part(name))
        })
        .collect()
}

/// RS-13: a text of the code of a built-in plugin that is an id of another plugin of this build — `"editor.create-file"`
/// in the window Project — is an id that plugin has.
#[test]
fn rs13_the_code_of_the_plugins_names_only_what_the_others_have() {
    let (_profile, running) = start(|_| {});
    let registry = running.app.registry.clone();
    let plugins: BTreeSet<String> = registry
        .plugins()
        .into_iter()
        .map(|plugin| plugin.id.to_string())
        .collect();
    let codes: BTreeSet<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut names = 0;
    let mut unknown = BTreeSet::new();
    for entry in std::fs::read_dir(crates.join("builtin")).unwrap() {
        let directory = entry.unwrap().path();
        if !directory.join("src").is_dir() {
            continue;
        }
        let own = directory
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace('_', "-");
        for file in sources(&directory.join("src")) {
            let source = std::fs::read_to_string(&file).unwrap();
            for id in ids(&source) {
                let plugin = id.split('.').next().unwrap();
                if plugin == own || !plugins.contains(plugin) || codes.contains(id) {
                    continue;
                }
                names += 1;
                if !has(&registry, id) {
                    unknown.insert(format!("{own} names {id}"));
                }
            }
        }
    }
    assert!(names > 0, "the code of the plugins is read");
    assert_eq!(unknown, BTreeSet::new());
}

/// RS-13: a command of the window that is registered and that the window on Rune does not do yet answers `ui.no-window`:
/// the splits of the editor and Find in Files, of the stage S6. No built-in plugin names one, in its menus or in its code:
/// an item that cannot work is not shown.
#[test]
fn rs13_no_plugin_names_what_the_window_does_not_do_yet() {
    let (_profile, running) = start(|_| {});
    let not_yet: BTreeSet<String> = OF_THE_STAGE_S6.iter().map(|id| (*id).to_owned()).collect();
    let mut found = BTreeSet::new();
    for id in running.app.registry.all::<Command>() {
        let id = id.value.id.clone();
        // The choice of a theme is not a command of the window: the plugin `ui` does it on a thread of the core.
        if !id.starts_with("ui.") || id == webcyclone_ui::plugin::SELECT_THEME {
            continue;
        }
        let mut answer = Ok(());
        running.rt.borrow_mut().update(|s, tx| {
            answer = webcyclone_ui::window::run_command(s, &id, Vec::new(), tx);
        });
        if answer.is_err_and(|error| error.code == "ui.no-window") {
            found.insert(id);
        }
    }
    assert_eq!(found, not_yet);
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for entry in std::fs::read_dir(crates.join("builtin")).unwrap() {
        let directory = entry.unwrap().path().join("src");
        if !directory.is_dir() {
            continue;
        }
        for file in sources(&directory) {
            let source = std::fs::read_to_string(&file).unwrap();
            let mut named = ids(&source).into_iter();
            let named = named.find(|id| not_yet.contains(*id));
            assert_eq!(named, None, "{}", file.display());
        }
    }
}

/// The commands of the window that the station S6 brings (docs/plans/stage-s.md). It takes them from here.
const OF_THE_STAGE_S6: &[&str] = &[
    "ui.find-in-files",
    "ui.move-to-next-split",
    "ui.next-split",
    "ui.open-in-find-window",
    "ui.previous-split",
    "ui.split-and-move-down",
    "ui.split-and-move-left",
    "ui.split-and-move-right",
    "ui.split-and-move-up",
];

/// Whether a plugin contributes something with this id.
fn has(registry: &Registry, id: &str) -> bool {
    use webcyclone_core::api::settings::Setting;
    registry.find::<Command>(id).is_some()
        || registry.find::<Setting>(id).is_some()
        || registry.find::<ToolWindow>(id).is_some()
        || registry.find::<Notification>(id).is_some()
}

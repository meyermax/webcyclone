//! RS-13 (docs/decisions/0174): a built-in plugin names a command of another one as a text, and nothing says at the build
//! that there is no such command: the window Project asked for `editor.create-file` and `editor.delete-file`, which nobody
//! registered. Here every command that the built-in plugins of this build name is looked for in the registry of the
//! running program, whose own commands are there too (`app.port-plugin`): the ones of their contributions — items of
//! menus, keys, buttons of the tool windows, fields, questions, notifications — and the ones their code runs.
//!
//! The keys of the default keymap whose command comes with a later stage have a list of their own
//! (`tests/palettes/places.rs`, `tests/support/waiting.rs`).

use std::{
    collections::{BTreeMap, BTreeSet},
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

use webcyclone_ui::palettes::is_window_command;

use super::{
    control_actions::{first_frame, start},
    support::Profile,
};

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
    // The name of a file looks the same: `biome.json` is no command of the plugin `biome`.
    let is_a_file = |text: &str| text.ends_with(".json") || text.ends_with(".jsonc");
    quoted
        .filter(|text| !is_a_file(text))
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

/// The plugins whose handlers pass a command on to the window: the only ones that hear from it that nobody does it.
const PASS_ON: [&str; 11] = [
    "app",
    "bookmarks",
    "debugger",
    "endpoints",
    "navigation",
    "runs",
    "scratches",
    "service-tree",
    "tests",
    "todo",
    "ui",
];

/// The commands that end the window or the program: the last ones to be tried.
const ENDING: [&str; 4] = [
    "app.close-all-projects",
    "app.close-other-projects",
    "app.close-project",
    "app.quit",
];

/// RS-13: [`PASS_ON`] has every plugin of the windows whose code passes a command on.
#[test]
fn rs13_the_plugins_that_pass_a_command_on_are_known() {
    let sources = sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src"));
    let mut found = BTreeSet::new();
    for file in sources {
        let source = std::fs::read_to_string(&file).unwrap();
        // What the handler asks the window with, however it is written over the lines.
        let joined: String = source.split_whitespace().collect();
        let asks = [":MainThreadCommands,", "(MainThreadCommands)"];
        if !asks.iter().any(|field| joined.contains(field)) {
            continue;
        }
        let id = |before: &str| {
            let (_, after) = joined.split_once(before)?;
            Some(after.split('"').next()?.to_owned())
        };
        let id = id("constPLUGIN:&str=\"").or_else(|| id("id:\""));
        found.insert(id.unwrap_or_else(|| panic!("{} has no id", file.display())));
    }
    let known: BTreeSet<String> = PASS_ON.map(str::to_owned).into();
    assert_eq!(found, known);
}

/// RS-13, UI-1: the window does each command that comes to it — from Find Action, the menus, the keys, the buttons and the
/// notifications alike — : none answers `ui.no-window`. A person met one that did: Answer Plugin Permission Requests of
/// the plugin `app`, whose commands nobody looked at here.
#[test]
fn rs13_the_window_does_each_command_that_comes_to_it() {
    let home = tempfile::tempdir().unwrap();
    let profile = Profile::new();
    let mut startup = profile.startup();
    startup.plugins.home = Some(home.path().to_owned());
    let running = profile.start_with(startup);
    first_frame(&running);
    let commands = running.app.registry.all::<Command>().into_iter();
    let mut commands: Vec<_> = commands
        .map(|command| {
            let mut parameters = command.value.parameters.iter();
            let takes = parameters.any(|parameter| parameter.required);
            (command.value.id.clone(), command.plugin.to_string(), takes)
        })
        .collect();
    commands.sort_by_key(|(id, ..)| (ENDING.contains(&&**id), id.clone()));
    let mut found = BTreeSet::new();
    let mut without_a_file = BTreeMap::new();
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for (id, plugin, takes_an_argument) in commands {
        let answer = if is_window_command(&id) {
            let mut answer = Ok(());
            running.rt.borrow_mut().update(|s, tx| {
                answer = webcyclone_ui::window::run_command(s, &id, Vec::new(), tx);
            });
            answer
        } else if PASS_ON.contains(&&*plugin) && !takes_an_argument {
            let ran = running.app.calls.run_command_by_person(&id, Vec::new());
            let ran = ran.unwrap_or_else(|error| panic!("{id}: {error:?}"));
            running.wait(ran)
        } else {
            continue;
        };
        asked.insert(plugin);
        match answer {
            Err(error) if error.code == "ui.no-window" => {
                found.insert(id);
            }
            Err(error) => {
                without_a_file.insert(id, error.code);
            }
            Ok(()) => {}
        }
    }
    assert_eq!(found, BTreeSet::new());
    // The project has no open file: what is about the text says so.
    let no_editor = without_a_file.get("editor.go-to-declaration");
    assert_eq!(no_editor.map(String::as_str), Some("documents.not-open"));
    // The test sees what it is about.
    for plugin in PASS_ON {
        assert!(asked.contains(plugin), "{plugin}: {asked:?}");
    }
}

/// Whether a plugin contributes something with this id.
fn has(registry: &Registry, id: &str) -> bool {
    use webcyclone_core::api::settings::Setting;
    registry.find::<Command>(id).is_some()
        || registry.find::<Setting>(id).is_some()
        || registry.find::<ToolWindow>(id).is_some()
        || registry.find::<Notification>(id).is_some()
}

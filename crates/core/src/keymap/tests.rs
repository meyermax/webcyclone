mod parts;

use super::{
    file::{KeymapFile, ParsedFile},
    resolve::{Layers, default_keymap, resolve},
    *,
};
use crate::{
    api::{
        commands::{Command, Parameter},
        keymap::KeyBinding,
        manifest::Contribution,
        values::ValueKind,
    },
    point::TrustLevel,
    registry::Registry,
    testing,
};

const PLATFORMS: [Platform; 3] = [Platform::Macos, Platform::Windows, Platform::Linux];

/// A registry with the plugin `a`, its commands `a.one`…`a.four`, and the plugin `b` without
/// contributions.
pub(super) fn registry() -> Registry {
    let registry = Registry::new();
    let commands = ["a.one", "a.two", "a.three", "a.four"];
    register(&registry, "a", commands.map(|id| command(id, None)).into());
    register(&registry, "b", Vec::new());
    registry
}

pub(super) fn register(registry: &Registry, id: &str, contributions: Vec<Contribution>) {
    let mut plugin = testing::plugin(id, contributions);
    plugin.handlers = testing::handlers(|_| std::future::ready(Ok(())));
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
}

pub(super) fn command(id: &str, condition: Option<&str>) -> Contribution {
    Command {
        condition: condition.map(str::to_owned),
        ..testing::command(id)
    }
    .into()
}

pub(super) fn binding(keys: &str, command: &str) -> KeyBinding {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: None,
    }
}

pub(super) fn binding_in(context: &str, keys: &str, command: &str) -> KeyBinding {
    KeyBinding {
        context: Some(context.into()),
        ..binding(keys, command)
    }
}

/// A file without errors.
fn file(text: &str) -> KeymapFile {
    let ParsedFile { file, errors } = file::parse(text, "test.toml");
    assert_eq!(errors, []);
    file.expect("the file is TOML")
}

fn entry(list: &str, keys: &str, command: &str) -> String {
    format!("[[{list}]]\nkeys = \"{keys}\"\ncommand = \"{command}\"\n")
}

pub(super) fn bind(keys: &str, command: &str) -> String {
    entry("bindings", keys, command)
}

pub(super) fn unbind(keys: &str, command: &str) -> String {
    entry("unbind", keys, command)
}

/// The keymap of the default layer, the registry and the user.
fn resolved(default: &str, registry: &Registry, user: &str) -> Keymap {
    resolved_on(Platform::Macos, default, registry, user)
}

fn resolved_on(platform: Platform, default: &str, registry: &Registry, user: &str) -> Keymap {
    let layers = Layers {
        platform,
        default: &file(default),
        scheme: &KeymapFile::default(),
        user: &file(user),
        user_file: "test.toml",
    };
    resolve(&layers, registry)
}

/// `"cmd-1 a.one"`, the highest priority last.
pub(super) fn list(keymap: &Keymap) -> Vec<String> {
    let bindings = keymap.bindings().iter();
    bindings
        .map(|binding| format!("{} {}", binding.keys, binding.command))
        .collect()
}

fn conflicts(keymap: &Keymap) -> Vec<String> {
    keymap.conflicts().iter().map(Conflict::to_string).collect()
}

fn shortcuts(keymap: &Keymap, command: &str) -> Vec<String> {
    let keys = keymap.shortcuts(command).iter();
    keys.map(Keys::to_string).collect()
}

pub(super) fn codes(errors: &[ApiError]) -> Vec<&str> {
    errors.iter().map(|error| error.code.as_str()).collect()
}

// The layers.

#[test]
fn ui1_layers_follow_each_other_default_plugins_user() {
    let registry = registry();
    registry.contribute("b", binding("cmd-2", "a.two")).unwrap();
    registry.contribute("a", binding("cmd-3", "a.two")).unwrap();
    let user = bind("cmd-4", "a.three");
    let keymap = resolved(&bind("cmd-1", "a.one"), &registry, &user);

    assert_eq!(
        list(&keymap),
        ["cmd-1 a.one", "cmd-2 a.two", "cmd-3 a.two", "cmd-4 a.three"]
    );
    let sources = keymap.bindings().iter();
    let sources: Vec<_> = sources.map(|binding| binding.source.to_string()).collect();
    assert_eq!(
        sources,
        [
            "default keymap",
            "plugin b",
            "plugin a",
            "keymap file, line 1"
        ]
    );
    assert_eq!(keymap.problems(), []);
    assert_eq!(keymap.conflicts(), []);
}

#[test]
fn ui1_a_binding_works_on_its_platforms() {
    let registry = registry();
    let on = |platforms: &[Platform], keys: &str| KeyBinding {
        platforms: platforms.to_vec(),
        ..binding(keys, "a.one")
    };
    for (platforms, keys) in [
        (&[Platform::Macos][..], "cmd-1"),
        (&[Platform::Windows, Platform::Linux], "alt-1"),
        (&[], "f1"),
    ] {
        registry.contribute("a", on(platforms, keys)).unwrap();
    }
    let user = "[[bindings]]\nkeys = \"f2\"\ncommand = \"a.one\"\nplatforms = [\"linux\"]\n\
                [[unbind]]\nkeys = \"f1\"\ncommand = \"a.one\"\nplatforms = [\"windows\"]\n";
    for (platform, expected) in [
        (Platform::Macos, &["cmd-1 a.one", "f1 a.one"][..]),
        (Platform::Windows, &["alt-1 a.one"]),
        (Platform::Linux, &["alt-1 a.one", "f1 a.one", "f2 a.one"]),
    ] {
        let keymap = resolved_on(platform, "", &registry, user);
        assert_eq!(list(&keymap), expected, "{platform:?}");
    }
}

#[test]
fn ui1_the_user_removes_bindings_of_lower_layers() {
    let registry = registry();
    let default = bind("cmd-1", "a.one") + &bind("cmd-1", "a.two") + &bind("cmd-2", "a.one");
    registry
        .contribute("b", binding("cmd-3", "a.three"))
        .unwrap();
    registry
        .contribute("b", binding_in("x", "cmd-3", "a.three"))
        .unwrap();

    let user = unbind("cmd-1", "a.one") + &unbind("cmd-3", "a.three");
    let keymap = resolved(&default, &registry, &user);
    assert_eq!(list(&keymap), ["cmd-1 a.two", "cmd-2 a.one"]);
    assert_eq!(shortcuts(&keymap, "a.three"), [""; 0]);

    // The order of modifiers does not matter, the own bindings of the user stay, what is not there
    // is not an error.
    let default = bind("cmd-shift-1", "a.one");
    let user = unbind("shift-cmd-1", "a.one")
        + &unbind("cmd-9", "a.one")
        + &unbind("cmd-9", "none.such")
        + &bind("cmd-shift-1", "a.one");
    let keymap = resolved(&default, &registry, &user);
    let own = keymap.bindings().last().expect("the binding of the user");
    assert_eq!(own.source, Source::User { line: 10 });
    assert_eq!(
        list(&keymap),
        ["cmd-3 a.three", "cmd-3 a.three", "cmd-shift-1 a.one"]
    );
    assert_eq!(keymap.problems(), []);
}

/// The plugin that has the command may be absent.
#[test]
fn ui1_a_binding_of_a_command_that_does_not_exist_waits_for_it() {
    let registry = registry();
    registry
        .contribute("b", binding("cmd-1", "c.later"))
        .unwrap();
    let (default, user) = (bind("cmd-2", "c.later"), bind("cmd-3", "c.later"));
    let keymap = resolved(&default, &registry, &user);
    assert_eq!(list(&keymap), [""; 0]);
    assert_eq!(keymap.problems(), []);

    register(&registry, "c", vec![command("c.later", None)]);
    let keymap = resolved(&default, &registry, &user);
    assert_eq!(
        list(&keymap),
        ["cmd-2 c.later", "cmd-1 c.later", "cmd-3 c.later"]
    );
}

#[test]
fn ag6_keys_are_bound_to_actions_only() {
    let registry = registry();
    let mut open = testing::command("a.open");
    open.parameters = vec![Parameter {
        name: "path".into(),
        kind: ValueKind::Text,
        required: true,
    }];
    registry.contribute("a", open).unwrap();
    registry
        .contribute("a", binding("cmd-1", "a.open"))
        .unwrap();
    let keymap = resolved("", &registry, &format!("\n{}", bind("cmd-2", "a.open")));

    assert_eq!(list(&keymap), [""; 0]);
    assert_eq!(codes(keymap.problems()), ["keymap.not-an-action"; 2]);
    let places: Vec<_> = keymap
        .problems()
        .iter()
        .map(|it| it.place.as_str())
        .collect();
    assert_eq!(
        places,
        [
            "plugin a, key binding cmd-1 of a.open",
            "file test.toml, line 2"
        ]
    );
}

/// REL-1: a wrong contribution concerns itself and nothing else.
#[test]
fn rel1_a_wrong_contribution_is_reported_and_left_out() {
    let registry = registry();
    for wrong in [
        binding("cmd-A", "a.one"),
        binding("", "a.one"),
        binding_in("x &", "cmd-1", "a.one"),
    ] {
        registry.contribute("a", wrong).unwrap();
    }
    registry
        .contribute("a", command("a.broken", Some("(")))
        .unwrap();
    registry
        .contribute("a", binding("cmd-2", "a.broken"))
        .unwrap();
    registry.contribute("a", binding("cmd-3", "a.one")).unwrap();
    let keymap = resolved("", &registry, "");

    assert_eq!(list(&keymap), ["cmd-3 a.one"]);
    let places: Vec<_> = keymap
        .problems()
        .iter()
        .map(|it| it.place.as_str())
        .collect();
    assert_eq!(
        places,
        [
            "plugin a, key binding cmd-A of a.one, keys, column 5",
            "plugin a, key binding  of a.one, keys, column 1",
            "plugin a, key binding cmd-1 of a.one, context, column 3",
        ]
    );
    assert_eq!(
        codes(keymap.problems()),
        [
            "keymap.invalid-keys",
            "keymap.invalid-keys",
            "conditions.syntax"
        ]
    );
}

#[test]
fn ui1_a_binding_works_when_its_context_holds_and_the_command_is_available() {
    let registry = registry();
    registry
        .contribute("a", command("a.five", Some("editor")))
        .unwrap();
    for contributed in [
        binding("cmd-1", "a.one"),
        binding_in("x || y", "cmd-2", "a.one"),
        binding("cmd-3", "a.five"),
        binding_in("x || y", "cmd-4", "a.five"),
    ] {
        registry.contribute("a", contributed).unwrap();
    }
    let keymap = resolved("", &registry, "");
    let when = keymap.bindings().iter().map(|binding| {
        let when = binding.when.as_ref().map(Condition::to_string);
        let context = binding.context.as_ref().map(Condition::to_string);
        (when.unwrap_or_default(), context.unwrap_or_default())
    });
    let when: Vec<_> = when.collect();
    let row = |when: &str, context: &str| (when.to_owned(), context.to_owned());
    assert_eq!(
        when,
        [
            row("", ""),
            row("x || y", "x || y"),
            row("editor", ""),
            row("(x || y) && editor", "x || y")
        ]
    );
}

// Conflicts.

#[test]
fn ui1_the_same_keys_of_different_commands_are_a_conflict() {
    let registry = registry();
    registry.contribute("b", binding("cmd-1", "a.two")).unwrap();
    let keymap = resolved(&bind("cmd-1", "a.one"), &registry, "");
    assert_eq!(
        conflicts(&keymap),
        ["cmd-1: a.two (plugin b) wins over a.one (default keymap): its layer has priority"]
    );
    let [conflict] = keymap.conflicts() else {
        panic!("one conflict");
    };
    assert_eq!(conflict.reason, Reason::HigherLayer);
    assert_eq!(conflict.winner.command, "a.two");
    assert_eq!(conflict.loser.source, Source::Default);

    // Two bindings of the same layer.
    let user = bind("cmd-2", "a.one") + &bind("cmd-2", "a.two");
    let keymap = resolved("", &self::registry(), &user);
    assert_eq!(
        conflicts(&keymap),
        [
            "cmd-2: a.two (keymap file, line 4) wins over a.one (keymap file, line 1): \
          it comes later in the same layer"
        ]
    );
    assert_eq!(keymap.conflicts()[0].reason, Reason::LaterInLayer);

    // The same for a chord, in any spelling.
    let user = bind("ctrl-shift-k s", "a.one") + &bind("shift-ctrl-k  s", "a.two");
    assert_eq!(resolved("", &self::registry(), &user).conflicts().len(), 1);
}

#[test]
fn ui1_bindings_that_never_meet_are_not_a_conflict() {
    let registry = || {
        let registry = registry();
        for (id, condition) in [("a.in-editor", "editor"), ("a.elsewhere", "!editor")] {
            registry
                .contribute("a", command(id, Some(condition)))
                .unwrap();
        }
        registry
    };
    for (first, second, is_conflict) in [
        (binding("cmd-1", "a.one"), binding("cmd-2", "a.two"), false),
        (binding("cmd-1", "a.one"), binding("cmd-1", "a.one"), false),
        (
            binding("cmd-1", "a.one"),
            binding("cmd-1", "none.such"),
            false,
        ),
        (
            binding("cmd-1", "a.one"),
            binding_in("x", "cmd-1", "a.two"),
            true,
        ),
        (
            binding_in("x", "cmd-1", "a.one"),
            binding("cmd-1", "a.two"),
            true,
        ),
        (
            binding_in("x", "cmd-1", "a.one"),
            binding_in("y", "cmd-1", "a.two"),
            true,
        ),
        (
            binding_in("x", "cmd-1", "a.one"),
            binding_in("!x", "cmd-1", "a.two"),
            false,
        ),
        (
            binding_in("panel == left", "cmd-1", "a.one"),
            binding_in("panel == right", "cmd-1", "a.two"),
            false,
        ),
        // The conditions of the commands count too.
        (
            binding("cmd-1", "a.in-editor"),
            binding("cmd-1", "a.elsewhere"),
            false,
        ),
        (
            binding("cmd-1", "a.in-editor"),
            binding("cmd-1", "a.one"),
            true,
        ),
        (
            binding_in("!editor", "cmd-1", "a.in-editor"),
            binding("cmd-1", "a.one"),
            false,
        ),
    ] {
        let registry = registry();
        let name = format!("{first:?} {second:?}");
        registry.contribute("b", first).unwrap();
        registry.contribute("b", second).unwrap();
        let keymap = resolved("", &registry, "");
        assert_eq!(!keymap.conflicts().is_empty(), is_conflict, "{name}");
    }

    let on = |platform| KeyBinding {
        platforms: vec![platform],
        ..binding("cmd-1", "a.two")
    };
    let registry = registry();
    registry.contribute("b", binding("cmd-1", "a.one")).unwrap();
    registry.contribute("b", on(Platform::Linux)).unwrap();
    assert!(resolved("", &registry, "").conflicts().is_empty());
    let linux = resolved_on(Platform::Linux, "", &registry, "");
    assert_eq!(linux.conflicts().len(), 1);
}

#[test]
fn ui1_the_winner_of_a_conflict_is_what_the_keys_run() {
    // `a.two` never runs, so it is not the winner over `a.one`.
    let user = bind("cmd-1", "a.one") + &bind("cmd-1", "a.two") + &bind("cmd-1", "a.three");
    let keymap = resolved("", &registry(), &user);
    let pairs = keymap.conflicts().iter();
    let pairs: Vec<_> = pairs
        .map(|it| (it.winner.command.as_str(), it.loser.command.as_str()))
        .collect();
    assert_eq!(pairs, [("a.three", "a.one"), ("a.three", "a.two")]);

    // With contexts each of them wins somewhere.
    let in_context = |context: &str, command: &str| {
        format!("{}context = \"{context}\"\n", bind("cmd-1", command))
    };
    let user = bind("cmd-1", "a.one") + &in_context("x", "a.two") + &in_context("y", "a.three");
    let keymap = resolved("", &registry(), &user);
    let pairs = keymap.conflicts().iter();
    let pairs: Vec<_> = pairs
        .map(|it| (it.winner.command.as_str(), it.loser.command.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("a.two", "a.one"),
            ("a.three", "a.one"),
            ("a.three", "a.two")
        ]
    );
}

#[test]
fn ui1_removing_a_binding_removes_the_conflict() {
    let registry = registry();
    registry.contribute("b", binding("cmd-1", "a.two")).unwrap();
    let default = bind("cmd-1", "a.one");
    let user = unbind("cmd-1", "a.two");
    let keymap = resolved(&default, &registry, &user);
    assert_eq!(keymap.conflicts(), []);
    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-1"]);
}

// From a command to its keys.

#[test]
fn ui1_the_shortcuts_of_a_command_are_the_keys_that_run_it() {
    let registry = registry();
    registry.contribute("b", binding("cmd-2", "a.one")).unwrap();
    registry
        .contribute("b", binding("ctrl-k s", "a.one"))
        .unwrap();
    let default = bind("cmd-1", "a.one") + &bind("cmd-9", "a.two");
    let keymap = resolved(&default, &registry, &bind("cmd-2", "a.one"));

    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-2", "ctrl-k s", "cmd-1"]);
    assert_eq!(shortcuts(&keymap, "a.two"), ["cmd-9"]);
    assert_eq!(shortcuts(&keymap, "a.three"), [""; 0]);
    assert_eq!(shortcuts(&keymap, "none.such"), [""; 0]);
}

#[test]
fn ui1_keys_that_always_run_something_else_are_not_a_shortcut() {
    let default = bind("cmd-1", "a.one") + &bind("cmd-2", "a.one");
    let keymap = resolved(&default, &registry(), &bind("cmd-1", "a.two"));
    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-2"]);
    assert_eq!(shortcuts(&keymap, "a.two"), ["cmd-1"]);

    // They still run it where the other binding does not work.
    let in_x = bind("cmd-1", "a.two") + "context = \"x\"\n";
    let keymap = resolved(&default, &registry(), &in_x);
    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-2", "cmd-1"]);

    // Unless another one takes the rest.
    let rest = bind("cmd-1", "a.three") + "context = \"!x\"\n";
    let keymap = resolved(&default, &registry(), &(in_x + &rest));
    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-2"]);
}

/// Both bindings run the command somewhere, the keys are the same.
#[test]
fn ui1_a_shortcut_is_listed_once() {
    let in_x = bind("cmd-1", "a.one") + "context = \"x\"\n";
    let keymap = resolved(&bind("cmd-1", "a.one"), &registry(), &in_x);
    assert_eq!(list(&keymap), ["cmd-1 a.one", "cmd-1 a.one"]);
    assert_eq!(shortcuts(&keymap, "a.one"), ["cmd-1"]);
    assert_eq!(keymap.conflicts(), []);
}

/// GPUI waits for the rest of a chord unless a binding of higher priority takes its start.
#[test]
fn ui1_a_chord_whose_start_is_taken_is_not_a_shortcut() {
    let chord = bind("ctrl-k s", "a.one");
    let start = bind("ctrl-k", "a.two");
    let taken = resolved("", &registry(), &(chord.clone() + &start));
    assert_eq!(shortcuts(&taken, "a.one"), [""; 0]);
    assert_eq!(shortcuts(&taken, "a.two"), ["ctrl-k"]);

    let waits = resolved("", &registry(), &(start + &chord));
    assert_eq!(shortcuts(&waits, "a.one"), ["ctrl-k s"]);
    assert_eq!(shortcuts(&waits, "a.two"), ["ctrl-k"]);
}

// Keymap files.

#[test]
fn ui1_a_file_adds_and_removes_bindings() {
    let file = file(
        r#"
# A comment.
[[bindings]]
keys = "cmd-k s"
command = "a.one"
context = "editor && !x"
platforms = ["macos", "linux"]

[[unbind]]
keys = 'cmd-1'
command = "a.two"

[[bindings]]
keys = "cmd-2"
command = "a.two"
"#,
    );
    let [first, second] = file.bindings.as_slice() else {
        panic!("{file:?}");
    };
    assert_eq!(first.command, "a.one");
    assert_eq!(first.keys, Keys::parse("cmd-k s").unwrap());
    let context = first.context.as_ref().expect("a context");
    assert_eq!(context.to_string(), "editor && !x");
    assert_eq!(first.platforms, [Platform::Macos, Platform::Linux]);
    assert_eq!((first.line, second.line), (3, 13));
    assert_eq!((second.context.as_ref(), second.platforms.len()), (None, 0));
    let [unbind] = file.unbind.as_slice() else {
        panic!("{file:?}");
    };
    assert_eq!(
        (unbind.command.as_str(), unbind.platforms.len()),
        ("a.two", 0)
    );
    assert_eq!(unbind.keys, Keys::parse("cmd-1").unwrap());

    assert_eq!(self::file(""), KeymapFile::default());
    // The other ways to write the same.
    let inline = self::file("bindings = [{ keys = \"f1\", command = \"a.one\" }]");
    assert_eq!(inline.bindings.len(), 1);
}

/// AG-6: every error says the file and the line.
#[test]
fn ag6_every_error_of_a_file_has_its_place() {
    for (text, place, message) in [
        ("[[bindings]\n", "line 1, column 12", ""),
        ("\n\nkeys = ", "line 3, column 8", ""),
        (
            "\n[[binding]]\n",
            "line 2, column 3",
            "unknown name `binding`",
        ),
        ("a = 1\n", "line 1, column 1", "unknown name `a`"),
        (
            "bindings = 1\n",
            "line 1, column 12",
            "`bindings` is a integer",
        ),
        ("[unbind]\n", "line 1, column 1", "`unbind` is a table"),
        (
            "bindings = [\n  1]\n",
            "line 2, column 3",
            "an entry of `bindings` is a integer",
        ),
        (
            "\n[[bindings]]\ncommand = \"a.b\"\n",
            "line 2, column 1",
            "there is no `keys`",
        ),
        (
            "[[unbind]]\nkeys = \"f1\"\n",
            "line 1, column 1",
            "there is no `command` in [[unbind]]",
        ),
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"a.b\"\nwhen = \"x\"\n",
            "line 4, column 1",
            "unknown name `when` in [[bindings]]",
        ),
        (
            "[[unbind]]\nkeys = \"f1\"\ncommand = \"a.b\"\ncontext = \"x\"\n",
            "line 4, column 1",
            "unknown name `context` in [[unbind]]",
        ),
        (
            "[[bindings]]\nkeys = 1\ncommand = \"a.b\"\n",
            "line 2, column 8",
            "a value of `keys` is a integer",
        ),
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"A\"\n",
            "line 3, column 11",
            "`A` is not an id of a command",
        ),
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"a.b\"\nplatforms = [\"linux\",\n  \"mac\"]\n",
            "line 5, column 3",
            "unknown platform `mac`",
        ),
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"a.b\"\nplatforms = \"macos\"\n",
            "line 4, column 13",
            "`platforms` is a string",
        ),
        (
            "[[bindings]]\nkeys = \"cmd-k  ctrl-B\"\ncommand = \"a.b\"\n",
            "line 2, column 21, keys",
            "`B` is not lowercase",
        ),
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"a.b\"\ncontext = '''x && '''\n",
            "line 4, column 19, context",
            "the condition ends too early",
        ),
        // With an escape in the text the column is the one in the text.
        (
            "[[bindings]]\nkeys = \"f1\"\ncommand = \"a.b\"\ncontext = \"\\u0078 & y\"\n",
            "line 4, column 11, context, column 3",
            "unexpected `&`",
        ),
    ] {
        let ParsedFile { errors, .. } = file::parse(text, "/home/keymap.toml");
        let [error] = errors.as_slice() else {
            panic!("{text:?}: {errors:?}");
        };
        let expected = format!("file /home/keymap.toml, {place}");
        assert_eq!(error.place, expected, "{text:?}: {error:?}");
        assert!(error.message.contains(message), "{text:?}: {error:?}");
        assert!(
            !error.message.is_empty() && !error.fix.is_empty(),
            "{text:?}"
        );
    }
}

#[test]
fn ag6_all_errors_of_a_file_are_reported_at_once() {
    let text = "[[bindings]]\nkeys = \"A\"\ncommand = \"B\"\ncontext = \"&\"\nx = 1\n\
                [[unbind]]\n[[bindings]]\nkeys = \"f1\"\ncommand = \"a.one\"\n";
    let ParsedFile { file, errors } = file::parse(text, "x");
    let lines: Vec<_> = errors
        .iter()
        .map(|error| error.place.split(", ").nth(1).unwrap())
        .collect();
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        ["line 2", "line 3", "line 4", "line 5", "line 6", "line 6"],
        "{errors:?}"
    );
    // The entry without errors is there.
    let file = file.expect("the file is TOML");
    assert_eq!(file.bindings.len(), 1);
    assert_eq!(file.unbind.len(), 0);
}

/// Without its wrong part an entry would do more than it says: work in every context, for example.
#[test]
fn rel1_an_entry_with_an_error_in_any_part_is_not_used() {
    for wrong in [
        "context = \"x &\"",
        "platforms = [\"mac\"]",
        "platforms = \"macos\"",
        "when = \"x\"",
    ] {
        let text = bind("cmd-1", "a.one") + wrong + "\n" + &bind("cmd-2", "a.two");
        let ParsedFile { file, errors } = file::parse(&text, "x");
        assert_eq!(errors.len(), 1, "{wrong}: {errors:?}");
        let commands = file.expect("the file is TOML").bindings.into_iter();
        let commands: Vec<_> = commands.map(|binding| binding.command).collect();
        assert_eq!(commands, ["a.two"], "{wrong}");
    }
}

// The default keymaps.

#[test]
fn ui1_the_default_keymaps_have_no_errors() {
    for platform in PLATFORMS {
        let ParsedFile { file, errors } = default_keymap(platform);
        assert_eq!(errors, [], "{platform:?}");
        let file = file.expect("the keymap is TOML");
        assert_eq!(file.unbind, [], "there is nothing below");
        for binding in &file.bindings {
            assert_eq!(
                binding.platforms,
                [],
                "each platform has its file: {binding:?}"
            );
        }
    }
}

/// The names the steps of stage 1 agreed on: only commands of the core are here.
#[test]
fn ui1_the_default_keymaps_have_the_agreed_commands() {
    let registry = Registry::new();
    let ui = [
        "ui.find-action",
        "ui.open-settings",
        // Search (step 8 of stage 2).
        "ui.search-everywhere",
        "ui.go-to-file",
        "ui.go-to-symbol",
        "ui.find-in-files",
        // Open in Find Window of Find in Files (UI-21, docs/decisions/0145).
        "ui.open-in-find-window",
    ]
    .map(|id| command(id, None));
    let mut ui: Vec<_> = ui.into();
    // The tool windows and the splits (step 10 of stage 2).
    let in_tool_windows = [
        "ui.focus-editor",
        "ui.stretch-tool-window",
        "ui.shrink-tool-window",
    ];
    ui.extend(in_tool_windows.map(|id| command(id, Some("tool-window"))));
    ui.push(command("ui.split-and-move-right", Some("editor")));
    // The tabs and the tool windows by the keyboard (step 13 of stage 2).
    ui.push(command("ui.next-tab", Some("editor")));
    ui.push(command("ui.previous-tab", Some("editor")));
    // The splits (E26, docs/decisions/0177).
    ui.push(command("ui.next-split", Some("editor")));
    ui.push(command("ui.previous-split", Some("editor")));
    ui.push(command("ui.hide-active-tool-window", None));
    ui.push(command("ui.hide-all-tool-windows", None));
    ui.push(command("ui.jump-to-last-tool-window", Some("!tool-window")));
    // The trees of the tool windows (UI-13, docs/decisions/0140).
    for id in ["ui.expand-selected", "ui.collapse-all"] {
        ui.push(command(id, Some("tool-window-content == tree")));
    }
    // The tabs of the content of a tool window (UI-25, docs/decisions/0150).
    for id in ["ui.next-tool-window-tab", "ui.previous-tool-window-tab"] {
        ui.push(command(id, Some("tool-window-tab")));
    }
    // The commands of the parts, each in the plugin its id names.
    let of_the_parts = |plugin: &'static str| {
        let commands = parts::PARTS.iter().flat_map(|part| part.commands);
        let own = move |id: &&str| id.split('.').next() == Some(plugin);
        commands.copied().filter(own)
    };
    ui.extend(of_the_parts("ui").map(|id| command(id, None)));
    register(&registry, "ui", ui);
    // The projects (step 2 of stage 2a): the plugin `app` of the application.
    let app = [
        "app.quit",
        "app.open-project",
        "app.next-project",
        "app.previous-project",
    ];
    register(&registry, "app", app.map(|id| command(id, None)).into());
    // The documents (step 3 of stage 2): the editor is a part of the core.
    let editor = [
        "editor.save-all",
        "editor.close-tab",
        "editor.reload-from-disk",
        // What the language providers say (step 6 of stage 2).
        "editor.complete",
        "editor.parameter-info",
        "editor.quick-documentation",
        // The navigation and the edits (step 7 of stage 2).
        "editor.go-to-declaration",
        "editor.go-to-implementation",
        "editor.go-to-type-declaration",
        // The marks of inheritance (NAV-8, stage 2a).
        "editor.go-to-super-method",
        "editor.find-usages",
        "editor.show-usages",
        "editor.rename",
        "editor.show-intentions",
        "editor.optimize-imports",
        "editor.reformat",
        "editor.next-error",
        "editor.previous-error",
        "editor.show-error-description",
        "editor.toggle-problems",
        "editor.toggle-find",
        // The window Problems has the keys (N13, docs/decisions/0184).
        "editor.show-problem-fixes",
        "editor.copy-problems",
    ];
    // The actions of the editor (step 4 of stage 2).
    let actions = [
        "editor.undo",
        "editor.redo",
        "editor.cut",
        "editor.copy",
        "editor.paste",
        "editor.select-all",
        "editor.find",
        "editor.replace",
        "editor.find-next",
        "editor.find-previous",
        "editor.extend-selection",
        "editor.shrink-selection",
        "editor.toggle-column-selection",
        "editor.select-next-occurrence",
        "editor.select-all-occurrences",
        "editor.unselect-occurrence",
        "editor.fold",
        "editor.unfold",
        "editor.fold-all",
        "editor.unfold-all",
        "editor.fold-recursively",
        "editor.unfold-recursively",
        "editor.comment-line",
        "editor.comment-block",
        "editor.duplicate-line",
        "editor.delete-line",
        "editor.move-line-up",
        "editor.move-line-down",
        "editor.move-statement-up",
        "editor.move-statement-down",
        "editor.join-lines",
        "editor.toggle-case",
        "editor.start-new-line-before",
        "editor.split-line",
        "editor.go-to-line",
        "editor.match-brace",
        // Version control (step 4 of stage 3, docs/decisions/0054).
        "editor.next-change",
        "editor.previous-change",
        "editor.revert-change",
    ];
    // The actions of the editor have the condition `editor` (docs/decisions/0029): the keys of the trees are the
    // same where the focus is not in an editor (docs/decisions/0140).
    let editor = editor.into_iter().map(|id| command(id, None));
    let actions = actions.into_iter().chain(of_the_parts("editor"));
    let actions = actions.map(|id| command(id, Some("editor")));
    register(&registry, "editor", editor.chain(actions).collect());
    // Navigation (step 9 of stage 2): a plugin of the core.
    let navigation = [
        "navigation.recent-files",
        "navigation.back",
        "navigation.forward",
        "navigation.file-structure",
        "navigation.toggle-structure",
        "navigation.switcher",
    ];
    let navigation = navigation.into_iter().chain(of_the_parts("navigation"));
    let navigation = navigation.map(|id| command(id, None)).collect();
    register(&registry, "navigation", navigation);
    // The bookmarks (N39, docs/decisions/0185): another plugin of the core.
    let bookmarks = of_the_parts("bookmarks").map(|id| command(id, None));
    register(&registry, "bookmarks", bookmarks.collect());
    // The scratch files (U47, docs/decisions/0193): one more.
    let scratches = of_the_parts("scratches").map(|id| command(id, None));
    register(&registry, "scratches", scratches.collect());
    // The local history (U18, docs/decisions/0193): and one more.
    let history = of_the_parts("local-history").map(|id| command(id, None));
    register(&registry, "local-history", history.collect());
    let windows_linux = &[
        "ctrl-shift-a ui.find-action",
        "ctrl-alt-s ui.open-settings",
        "ctrl-alt-] app.next-project",
        "ctrl-alt-[ app.previous-project",
        "ctrl-s editor.save-all",
        "ctrl-f4 editor.close-tab",
        "ctrl-alt-y editor.reload-from-disk",
        "shift shift ui.search-everywhere",
        "ctrl-shift-n ui.go-to-file",
        "ctrl-alt-shift-n ui.go-to-symbol",
        "ctrl-shift-f ui.find-in-files",
        "alt-f7 ui.open-in-find-window",
        "ctrl-enter ui.open-in-find-window",
        "ctrl-space editor.complete",
        "ctrl-p editor.parameter-info",
        "ctrl-q editor.quick-documentation",
        "escape ui.focus-editor",
        "ctrl-alt-shift-right ui.stretch-tool-window",
        "ctrl-alt-shift-up ui.stretch-tool-window",
        "ctrl-alt-shift-left ui.shrink-tool-window",
        "ctrl-alt-shift-down ui.shrink-tool-window",
        "ctrl-z editor.undo",
        "ctrl-shift-z editor.redo",
        "ctrl-x editor.cut",
        "ctrl-c editor.copy",
        "ctrl-v editor.paste",
        "ctrl-a editor.select-all",
        "ctrl-f editor.find",
        "ctrl-r editor.replace",
        "f3 editor.find-next",
        "ctrl-l editor.find-next",
        "shift-f3 editor.find-previous",
        "ctrl-shift-l editor.find-previous",
        "ctrl-w editor.extend-selection",
        "ctrl-shift-w editor.shrink-selection",
        "alt-shift-insert editor.toggle-column-selection",
        "alt-j editor.select-next-occurrence",
        "ctrl-alt-shift-j editor.select-all-occurrences",
        "alt-shift-j editor.unselect-occurrence",
        "ctrl-= ui.expand-selected",
        "ctrl-- ui.collapse-all",
        "ctrl-- editor.fold",
        "ctrl-= editor.unfold",
        "ctrl-shift-- editor.fold-all",
        "ctrl-shift-= editor.unfold-all",
        "ctrl-alt-- editor.fold-recursively",
        "ctrl-alt-= editor.unfold-recursively",
        "ctrl-/ editor.comment-line",
        "ctrl-shift-/ editor.comment-block",
        "ctrl-d editor.duplicate-line",
        "ctrl-y editor.delete-line",
        "alt-shift-up editor.move-line-up",
        "alt-shift-down editor.move-line-down",
        "ctrl-shift-up editor.move-statement-up",
        "ctrl-shift-down editor.move-statement-down",
        "ctrl-shift-j editor.join-lines",
        "ctrl-shift-u editor.toggle-case",
        "ctrl-alt-enter editor.start-new-line-before",
        "ctrl-enter editor.split-line",
        "ctrl-g editor.go-to-line",
        "ctrl-shift-m editor.match-brace",
        "ctrl-e navigation.recent-files",
        "ctrl-alt-left navigation.back",
        "ctrl-alt-right navigation.forward",
        "ctrl-f12 navigation.file-structure",
        "alt-7 navigation.toggle-structure",
        "ctrl-tab navigation.switcher",
        "ctrl-shift-tab navigation.switcher",
        "alt-right ui.next-tab",
        "alt-left ui.previous-tab",
        "alt-right ui.next-tool-window-tab",
        "alt-left ui.previous-tool-window-tab",
        "shift-escape ui.hide-active-tool-window",
        "ctrl-shift-f12 ui.hide-all-tool-windows",
        "f12 ui.jump-to-last-tool-window",
        "ctrl-b editor.go-to-declaration",
        "ctrl-alt-b editor.go-to-implementation",
        "ctrl-u editor.go-to-super-method",
        "ctrl-shift-b editor.go-to-type-declaration",
        "alt-f7 editor.find-usages",
        "ctrl-alt-f7 editor.show-usages",
        "shift-f6 editor.rename",
        "alt-enter editor.show-intentions",
        "ctrl-alt-o editor.optimize-imports",
        "ctrl-alt-l editor.reformat",
        "f2 editor.next-error",
        "shift-f2 editor.previous-error",
        "ctrl-f1 editor.show-error-description",
        "alt-6 editor.toggle-problems",
        "alt-3 editor.toggle-find",
        "ctrl-alt-shift-down editor.next-change",
        "ctrl-alt-shift-up editor.previous-change",
        "ctrl-alt-z editor.revert-change",
    ];
    for (platform, expected) in [
        (
            Platform::Macos,
            &[
                "cmd-shift-a ui.find-action",
                "cmd-, ui.open-settings",
                "cmd-q app.quit",
                "alt-cmd-shift-o app.open-project",
                "alt-cmd-` app.next-project",
                "alt-cmd-~ app.previous-project",
                "cmd-s editor.save-all",
                "cmd-w editor.close-tab",
                "alt-cmd-y editor.reload-from-disk",
                "shift shift ui.search-everywhere",
                "cmd-shift-o ui.go-to-file",
                "alt-cmd-o ui.go-to-symbol",
                "cmd-shift-f ui.find-in-files",
                "alt-f7 ui.open-in-find-window",
                "cmd-enter ui.open-in-find-window",
                "ctrl-shift-space editor.complete",
                "cmd-p editor.parameter-info",
                "f1 editor.quick-documentation",
                "ctrl-j editor.quick-documentation",
                "escape ui.focus-editor",
                "ctrl-alt-right ui.stretch-tool-window",
                "ctrl-alt-up ui.stretch-tool-window",
                "ctrl-alt-left ui.shrink-tool-window",
                "ctrl-alt-down ui.shrink-tool-window",
                "cmd-z editor.undo",
                "cmd-shift-z editor.redo",
                "cmd-x editor.cut",
                "cmd-c editor.copy",
                "cmd-v editor.paste",
                "cmd-a editor.select-all",
                "cmd-f editor.find",
                "cmd-r editor.replace",
                "cmd-g editor.find-next",
                "cmd-shift-g editor.find-previous",
                "alt-up editor.extend-selection",
                "alt-down editor.shrink-selection",
                "cmd-* editor.toggle-column-selection",
                "ctrl-g editor.select-next-occurrence",
                "ctrl-cmd-g editor.select-all-occurrences",
                "ctrl-shift-g editor.unselect-occurrence",
                "cmd-= ui.expand-selected",
                "cmd-- ui.collapse-all",
                "cmd-- editor.fold",
                "cmd-= editor.unfold",
                "cmd-_ editor.fold-all",
                "cmd-+ editor.unfold-all",
                "alt-cmd-- editor.fold-recursively",
                "alt-cmd-= editor.unfold-recursively",
                "cmd-/ editor.comment-line",
                "alt-cmd-/ editor.comment-block",
                "ctrl-? editor.comment-block",
                "cmd-d editor.duplicate-line",
                "cmd-backspace editor.delete-line",
                "alt-shift-up editor.move-line-up",
                "alt-shift-down editor.move-line-down",
                "cmd-shift-up editor.move-statement-up",
                "cmd-shift-down editor.move-statement-down",
                "ctrl-shift-j editor.join-lines",
                "cmd-shift-u editor.toggle-case",
                "alt-cmd-enter editor.start-new-line-before",
                "cmd-enter editor.split-line",
                "cmd-l editor.go-to-line",
                "ctrl-m editor.match-brace",
                "cmd-e navigation.recent-files",
                "cmd-[ navigation.back",
                "alt-cmd-left navigation.back",
                "cmd-] navigation.forward",
                "alt-cmd-right navigation.forward",
                "cmd-f12 navigation.file-structure",
                "cmd-7 navigation.toggle-structure",
                "ctrl-tab navigation.switcher",
                "ctrl-shift-tab navigation.switcher",
                "ctrl-right ui.next-tab",
                "cmd-} ui.next-tab",
                "ctrl-left ui.previous-tab",
                "cmd-{ ui.previous-tab",
                "ctrl-right ui.next-tool-window-tab",
                "cmd-} ui.next-tool-window-tab",
                "ctrl-left ui.previous-tool-window-tab",
                "cmd-{ ui.previous-tool-window-tab",
                "shift-escape ui.hide-active-tool-window",
                "cmd-shift-f12 ui.hide-all-tool-windows",
                "f12 ui.jump-to-last-tool-window",
                "cmd-b editor.go-to-declaration",
                "alt-cmd-b editor.go-to-implementation",
                "cmd-u editor.go-to-super-method",
                "cmd-shift-b editor.go-to-type-declaration",
                "ctrl-shift-b editor.go-to-type-declaration",
                "alt-f7 editor.find-usages",
                "alt-cmd-f7 editor.show-usages",
                "shift-f6 editor.rename",
                "alt-enter editor.show-intentions",
                "ctrl-alt-o editor.optimize-imports",
                "alt-cmd-l editor.reformat",
                "f2 editor.next-error",
                "shift-f2 editor.previous-error",
                "cmd-f1 editor.show-error-description",
                "cmd-6 editor.toggle-problems",
                "cmd-3 editor.toggle-find",
                "ctrl-alt-shift-down editor.next-change",
                "ctrl-alt-shift-up editor.previous-change",
                "alt-cmd-z editor.revert-change",
            ][..],
        ),
        (Platform::Windows, windows_linux),
        (Platform::Linux, windows_linux),
    ] {
        let default = default_keymap(platform).file.expect("the keymap is TOML");
        let layers = Layers {
            platform,
            default: &default,
            scheme: &KeymapFile::default(),
            user: &KeymapFile::default(),
            user_file: "",
        };
        let keymap = resolve(&layers, &registry);
        let of_the_parts = parts::PARTS.iter().flat_map(|part| match platform {
            Platform::Macos => part.macos,
            Platform::Windows | Platform::Linux => part.windows_linux,
        });
        let expected: Vec<&str> = expected.iter().chain(of_the_parts).copied().collect();
        assert_eq!(list(&keymap), expected, "{platform:?}");
        assert_eq!(keymap.bindings().len(), default.bindings.len());
        assert_eq!(keymap.conflicts(), []);
        assert_eq!(keymap.problems(), []);
    }
}

/// Decision 0004: the data name neither the products they resemble nor their vendor.
#[test]
fn ui1_the_default_keymaps_have_no_foreign_names() {
    for text in [
        include_str!("../../keymaps/default-macos.toml"),
        include_str!("../../keymaps/default-windows-linux.toml"),
    ] {
        let text = text.to_lowercase();
        for name in ["intellij", "jetbrains", "webstorm"] {
            assert!(!text.contains(name), "{name}");
        }
    }
}

// What else takes the keys.

fn clashes(keymap: &Keymap) -> Vec<String> {
    let clashes = keymap.clashes().iter();
    clashes
        .map(|clash| format!("{} {:?}", clash.binding.keys, clash.reserved))
        .collect()
}

/// UI-1: a binding of a shortcut of the system is shown as a clash, on its platform only.
#[test]
fn ui1_a_shortcut_of_the_system_is_a_clash() {
    use SystemShortcut::*;

    let registry = registry();
    let user = [
        bind("cmd-h", "a.one"),
        bind("ctrl-k cmd-tab", "a.two"),
        bind("alt-f4", "a.three"),
        bind("cmd-shift-a", "a.four"),
    ]
    .concat();
    let macos = resolved_on(Platform::Macos, "", &registry, &user);
    assert_eq!(
        clashes(&macos),
        [
            "cmd-h System(HideApplication)",
            "ctrl-k cmd-tab System(SwitchApplication)"
        ]
    );
    assert_eq!(macos.clashes()[0].binding.command, "a.one");
    assert_eq!(
        macos.clashes()[0].to_string(),
        "cmd-h: a.one (keymap file, line 1) takes a shortcut of the system: HideApplication"
    );
    for platform in [Platform::Windows, Platform::Linux] {
        let keymap = resolved_on(platform, "", &registry, &user);
        assert_eq!(
            clashes(&keymap),
            [
                "cmd-h System(SystemKey)",
                "ctrl-k cmd-tab System(SystemKey)",
                "alt-f4 System(CloseWindow)",
                "cmd-shift-a System(SystemKey)",
            ],
            "{platform:?}"
        );
    }
    let linux = resolved_on(Platform::Linux, "", &registry, &bind("ctrl-alt-l", "a.one"));
    assert_eq!(clashes(&linux), ["ctrl-alt-l System(LockScreen)"]);
    let windows = resolved_on(
        Platform::Windows,
        "",
        &registry,
        &bind("ctrl-alt-l", "a.one"),
    );
    assert_eq!(clashes(&windows), [""; 0]);
    // macOS sends the character for Shift with a digit; either way it is the screenshot.
    for keys in ["cmd-#", "cmd-shift-3"] {
        let keymap = resolved(&bind(keys, "a.one"), &registry, "");
        assert_eq!(
            clashes(&keymap),
            [format!("{keys} {:?}", Reserved::System(Screenshot))]
        );
    }
}

/// UI-1: keys that type text take them from typing where the binding works in a text field.
#[test]
fn ui1_keys_that_type_text_are_a_clash_where_text_is_typed() {
    let registry = registry();
    for (platform, keys, clashes_with_typing) in [
        (Platform::Macos, "a", true),
        (Platform::Macos, "shift-a", true),
        (Platform::Macos, "ж", true),
        (Platform::Macos, "space", true),
        (Platform::Macos, "shift-enter", true),
        (Platform::Macos, "backspace", true),
        (Platform::Macos, "tab", true),
        (Platform::Macos, "alt-a", true),
        (Platform::Linux, "alt-a", false),
        (Platform::Windows, "alt-a", false),
        (Platform::Windows, "shift-1", true),
        (Platform::Macos, "cmd-a", false),
        (Platform::Linux, "ctrl-a", false),
        (Platform::Macos, "fn-a", false),
        (Platform::Macos, "f5", false),
        (Platform::Macos, "up", false),
        (Platform::Macos, "escape", false),
        (Platform::Macos, "shift shift", false),
        (Platform::Macos, "ctrl-k a", false),
        (Platform::Macos, "a ctrl-k", true),
    ] {
        let keymap = resolved_on(platform, "", &registry, &bind(keys, "a.one"));
        let expected: &[&str] = match clashes_with_typing {
            true => &["Typing"],
            false => &[],
        };
        let found: Vec<_> = keymap
            .clashes()
            .iter()
            .map(|clash| format!("{:?}", clash.reserved))
            .collect();
        assert_eq!(found, expected, "{platform:?} {keys}");
    }
}

/// A binding that works only where nothing is typed does not take keys from typing.
#[test]
fn ui1_typing_counts_only_in_an_editor_and_in_the_field_of_a_palette() {
    let registry = registry();
    for (context, clashes_with_typing) in [
        ("editor", true),
        ("editor && editor-language == typescript", true),
        ("!tool-window", true),
        ("!editor", true),
        ("main-window", true),
        ("main-window && !editor", false),
        ("tool-window-content == tree", false),
        ("tool-window == project-tree.project", false),
        ("main-window && tool-window", false),
    ] {
        let user = format!("{}context = \"{context}\"\n", bind("delete", "a.one"));
        let keymap = resolved("", &registry, &user);
        assert_eq!(keymap.problems(), []);
        assert_eq!(
            keymap.clashes().len(),
            usize::from(clashes_with_typing),
            "{context}"
        );
    }
    // The condition of the command counts too.
    let registry = Registry::new();
    register(&registry, "a", vec![command("a.one", Some("tool-window"))]);
    let keymap = resolved("", &registry, &bind("delete", "a.one"));
    assert_eq!(keymap.clashes(), []);
}

/// Only bindings that run their command somewhere clash.
#[test]
fn ui1_a_binding_that_never_works_does_not_clash() {
    let registry = registry();
    let user = [bind("cmd-h", "a.one"), bind("cmd-h", "a.two")].concat();
    let keymap = resolved("", &registry, &user);
    assert_eq!(clashes(&keymap), ["cmd-h System(HideApplication)"]);
    assert_eq!(keymap.clashes()[0].binding.command, "a.two");
}

/// The list of the platforms parses, and the check of typing knows the context keys of `keymap.wit`.
#[test]
fn ui1_the_shortcuts_of_the_systems_are_known() {
    for platform in PLATFORMS {
        let shortcuts = system_shortcuts(platform);
        assert!(shortcuts.len() > 5, "{platform:?}");
        for (keys, _) in shortcuts {
            assert_eq!(keys.keystrokes().len(), 1, "{keys}");
        }
    }
    let wit = include_str!("../../../plugin_api/wit/keymap.wit");
    for key in typing_context_keys() {
        assert!(wit.contains(&format!("`{key}`")), "{key}");
    }
}

/// The keys of the system or of typing that the default keymaps take as the source does: the owner keeps
/// them, and the Keymap page of the settings window says so (docs/decisions/0031, the shortcuts taken on
/// Linux; 0033). The ones of the parts of the editors are in `parts::CLASHES`, a list for each.
const ACCEPTED_CLASHES: &[(Platform, &str)] = &[
    (Platform::Macos, "ctrl-right System(SwitchDesktop)"),
    (Platform::Macos, "ctrl-left System(SwitchDesktop)"),
    // The same keys of the tabs of a tool window (UI-25, docs/decisions/0150).
    (Platform::Macos, "ctrl-right System(SwitchDesktop)"),
    (Platform::Macos, "ctrl-left System(SwitchDesktop)"),
    (Platform::Macos, "alt-enter Typing"),
    (Platform::Linux, "ctrl-alt-left System(SwitchDesktop)"),
    (Platform::Linux, "ctrl-alt-right System(SwitchDesktop)"),
    (Platform::Linux, "ctrl-alt-f7 System(VirtualConsole)"),
    (Platform::Linux, "ctrl-alt-l System(LockScreen)"),
];

/// The default keymaps take no keys from the system or from typing, except the accepted ones.
#[test]
fn ui1_the_default_keymaps_do_not_clash() {
    for platform in PLATFORMS {
        let default = default_keymap(platform).file.expect("the keymap is TOML");
        // Every command of the keymap, each in the plugin its id names.
        let registry = Registry::new();
        for binding in &default.bindings {
            let plugin = binding.command.split('.').next().unwrap();
            if registry.plugin(plugin).is_none() {
                register(&registry, plugin, Vec::new());
            }
            if registry.find::<Command>(&binding.command).is_none() {
                registry
                    .contribute(plugin, command(&binding.command, None))
                    .unwrap();
            }
        }
        let layers = Layers {
            platform,
            default: &default,
            scheme: &KeymapFile::default(),
            user: &KeymapFile::default(),
            user_file: "",
        };
        let keymap = resolve(&layers, &registry);
        assert_eq!(
            keymap.bindings().len(),
            default.bindings.len(),
            "{platform:?}"
        );
        // The blocks of the parts are at the end of the keymaps, in the order of the parts.
        let of_the_parts = parts::CLASHES.iter().copied().flatten();
        let accepted = ACCEPTED_CLASHES.iter().chain(of_the_parts);
        let accepted = accepted.filter(|(on, _)| *on == platform);
        let accepted: Vec<_> = accepted.map(|(_, clash)| clash.to_string()).collect();
        assert_eq!(clashes(&keymap), accepted, "{platform:?}");
    }
}

// The ready keymaps (U59, UI-134, docs/decisions/0191).

/// The keymap with a ready one over the default layer and the plugins.
fn resolved_over(default: &str, scheme: &str, registry: &Registry, user: &str) -> Keymap {
    let layers = Layers {
        platform: Platform::Macos,
        default: &file(default),
        scheme: &file(scheme),
        user: &file(user),
        user_file: "test.toml",
    };
    resolve(&layers, registry)
}

fn bind_in(context: &str, keys: &str, command: &str) -> String {
    bind(keys, command) + &format!("context = \"{context}\"\n")
}

/// UI-134: a ready keymap takes its keys away from the layers below where both work, a chord takes its first keys too; the
/// person takes a key of it away or binds over it as over any other.
#[test]
fn u59_ui134_a_ready_keymap_takes_its_keys() {
    let registry = registry();
    let in_a_window = binding_in("tool-window && !editor", "cmd-d", "a.two");
    registry.contribute("b", in_a_window).unwrap();
    registry.contribute("b", binding("cmd-k", "a.two")).unwrap();
    let default = [
        bind("cmd-d", "a.one"),
        bind("cmd-e", "a.one"),
        bind("cmd-p", "a.two"),
    ]
    .concat();
    let scheme = [
        bind_in("editor", "cmd-d", "a.three"),
        bind("cmd-k cmd-s", "a.three"),
        bind("cmd-p", "a.absent"),
    ]
    .concat();
    let keymap = resolved_over(&default, &scheme, &registry, "");
    let kept = [
        "cmd-e a.one",
        "cmd-p a.two",
        "cmd-d a.two",
        "cmd-d a.three",
        "cmd-k cmd-s a.three",
    ];
    assert_eq!(list(&keymap), kept);
    assert_eq!(conflicts(&keymap), Vec::<String>::new());
    assert!(keymap.is_below("a.one", &Keys::parse("cmd-d").unwrap()));
    let user = unbind("cmd-k cmd-s", "a.three") + &bind("cmd-p", "a.four");
    let keymap = resolved_over(&default, &scheme, &registry, &user);
    let mut expected = kept[..4].to_vec();
    expected.push("cmd-p a.four");
    assert_eq!(list(&keymap), expected);
    // Taken away, they are still the ones the person may have back.
    assert!(keymap.is_below("a.three", &Keys::parse("cmd-k cmd-s").unwrap()));
}

/// UI-134: the ready keymaps are read whole, and none of their bindings takes the keys of another one of its own.
#[test]
fn u59_ui134_the_ready_keymaps_have_no_errors() {
    assert_eq!(Scheme::of("nobody's"), Scheme::Default);
    for scheme in Scheme::ALL {
        assert_eq!(Scheme::of(scheme.id()), scheme);
        let ParsedFile { file, errors } = scheme.file();
        assert_eq!(errors, [], "{scheme:?}");
        let file = file.expect("the keymap is TOML");
        assert_eq!(file.unbind, []);
        assert_eq!(file.bindings.is_empty(), scheme == Scheme::Default);
        for platform in PLATFORMS {
            let registry = Registry::new();
            for binding in &file.bindings {
                let plugin = binding.command.split('.').next().unwrap();
                if registry.plugin(plugin).is_none() {
                    register(&registry, plugin, Vec::new());
                }
                if registry.find::<Command>(&binding.command).is_none() {
                    let command = command(&binding.command, None);
                    registry.contribute(plugin, command).unwrap();
                }
            }
            let layers = Layers {
                platform,
                default: &KeymapFile::default(),
                scheme: &file,
                user: &KeymapFile::default(),
                user_file: "",
            };
            let keymap = resolve(&layers, &registry);
            assert_eq!(conflicts(&keymap), Vec::<String>::new(), "{scheme:?}");
            assert_eq!(keymap.problems(), []);
        }
    }
}

// Keys of a command only a person runs (AG-5, review A of stage 5, docs/decisions/0102).

/// A registry with the commands of [`registry`] and `app.trust-project`, which only a person runs.
fn with_person_only() -> Registry {
    let registry = registry();
    register(&registry, "app", vec![command("app.trust-project", None)]);
    registry
}

#[test]
fn ag5_keys_a_lower_layer_binds_stay_occupied_when_the_user_takes_them_away() {
    let registry = with_person_only();
    registry.contribute("b", binding("cmd-2", "a.two")).unwrap();
    let default = bind("cmd-1", "a.one") + &bind("cmd-k cmd-9", "a.three");
    let user = unbind("cmd-1", "a.one") + &unbind("cmd-2", "a.two") + &bind("cmd-4", "a.four");
    let keymap = resolved(&default, &registry, &user);
    assert_eq!(list(&keymap), ["cmd-k cmd-9 a.three", "cmd-4 a.four"]);
    for keys in [
        "cmd-1",
        "cmd-2",
        "cmd-4",
        "cmd-k",
        "cmd-k cmd-9",
        "cmd-k cmd-9 cmd-8",
    ] {
        assert!(keymap.is_occupied(&Keys::parse(keys).unwrap()), "{keys}");
    }
    for keys in ["cmd-3", "cmd-k cmd-8", "ctrl-1"] {
        assert!(!keymap.is_occupied(&Keys::parse(keys).unwrap()), "{keys}");
    }
}

#[test]
fn ag5_a_command_only_a_person_runs_does_not_take_keys_a_lower_layer_binds_in_force() {
    let registry = with_person_only();
    // Bound while the keys were free; then a plugin binds them.
    let user = bind("cmd-5", "app.trust-project") + &bind("cmd-6", "app.trust-project");
    registry.contribute("b", binding("cmd-5", "a.two")).unwrap();
    let keymap = resolved(&bind("cmd-6 cmd-7", "a.one"), &registry, &user);
    assert_eq!(list(&keymap), ["cmd-6 cmd-7 a.one", "cmd-5 a.two"]);
    assert_eq!(codes(keymap.problems()), ["keymap.invalid-keys"; 2]);
    let problem = &keymap.problems()[0];
    assert_eq!(problem.place, "file test.toml, line 1");
    assert!(
        problem.message.contains("bound to a.two by the plugin b"),
        "{problem}"
    );
    // Once the person unbinds the lower binding, the command has the keys; other commands of the user take keys
    // of lower layers as before.
    let user = unbind("cmd-5", "a.two") + &user + &bind("cmd-6 cmd-7", "a.three");
    let keymap = resolved(&bind("cmd-6 cmd-7", "a.one"), &registry, &user);
    assert_eq!(
        list(&keymap),
        [
            "cmd-6 cmd-7 a.one",
            "cmd-5 app.trust-project",
            "cmd-6 cmd-7 a.three"
        ]
    );
}

/// AG-6 (review B of stage 5): keys written as people write them are refused with a fix whose keys are keys. The fix
/// of `Ctrl+Alt+D` is "write `ctrl+alt+d`", which `keymap.bind` refuses again: an agent that follows the fix of an
/// error must not end in another one.
#[test]
fn ag6_the_fix_of_keys_written_as_people_write_them_names_keys() {
    for written in ["Ctrl+Alt+D", "Cmd+Shift+K", "ctrl+alt+d"] {
        let refused = Keys::parse(written).expect_err(written);
        let proposed = refused.fix.split('`').nth(1);
        let proposed = proposed
            .unwrap_or_else(|| panic!("{written}: the fix names no keys: {:?}", refused.fix));
        let again = Keys::parse(proposed).err().map(|error| error.message);
        assert!(
            again.is_none(),
            "{written}: refused with the fix {:?}; the keys it proposes, `{proposed}`, are refused too: {again:?}",
            refused.fix
        );
    }
}

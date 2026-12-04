use std::{collections::BTreeSet, path::Path};

use wit_parser::{Resolve, WorldItem};

use super::*;

/// `interface.function` of every function of every interface that the world `plugin` imports.
fn functions_of_the_world() -> BTreeSet<String> {
    let wit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin_api/wit");
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(&wit).expect("the WIT files parse");
    let world = resolve.packages[package].worlds["plugin"];
    let mut functions = BTreeSet::new();
    for item in resolve.worlds[world].imports.values() {
        let WorldItem::Interface { id, .. } = item else {
            panic!("the world imports only interfaces");
        };
        let interface = &resolve.interfaces[*id];
        let name = interface.name.as_deref().expect("an interface has a name");
        for function in interface.functions.keys() {
            functions.insert(format!("{name}.{function}"));
        }
    }
    functions
}

/// PL-14: the host, the guide and the window Plugins read one table, and it covers the whole world.
#[test]
fn pl14_every_function_of_the_world_has_a_rule() {
    let functions = functions_of_the_world();
    let rules: BTreeSet<String> = RULES.iter().map(|(name, _)| (*name).to_owned()).collect();
    assert_eq!(rules.len(), RULES.len(), "a function has two rules");
    let missing: Vec<_> = functions.difference(&rules).collect();
    assert!(
        missing.is_empty(),
        "functions without a rule in core::permissions::RULES: {missing:?}"
    );
    let unknown: Vec<_> = rules.difference(&functions).collect();
    assert!(
        unknown.is_empty(),
        "rules of functions that the world does not import: {unknown:?}"
    );
}

/// PL-14: the kinds of the specification and the sixth one, each needed somewhere (docs/decisions/0069).
#[test]
fn pl14_the_rules_use_every_kind_of_permission() {
    let needs: BTreeSet<Need> = RULES.iter().map(|(_, need)| *need).collect();
    for need in [
        Need::ReadFiles,
        Need::WriteFiles,
        Need::Network,
        Need::Process,
        Need::ReadClipboard,
        Need::WriteClipboard,
        Need::Secrets,
        Need::CommandOfOthers,
    ] {
        assert!(needs.contains(&need), "no function needs {need}");
    }
    assert_eq!(need_of("clipboard.write-text"), Some(Need::WriteClipboard));
    assert_eq!(need_of("vcs.watch"), Some(Need::BuiltInOnly));
    assert_eq!(
        need_of("command-handler.run"),
        None,
        "a handler is not called by the plugin"
    );
}

/// The commands that need no permission are commands of the core that `commands.wit` names.
#[test]
fn pl14_the_commands_that_only_show_something_are_the_ones_of_the_contract() {
    let commands = include_str!("../../../plugin_api/wit/commands.wit");
    for command in SHOWING_COMMANDS {
        assert!(commands.contains(&format!("`{command}`")), "{command}");
    }
}

//! AG-5: what an agent may not do through the control API, checked in one place for every face, and a table that
//! cannot get a method closed to an agent without it being seen.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_control_api::{
    Effect, Kind, Runs, Scope, Source,
    policy::{allow, table_problems},
    table::{self, Example, Limits, Method, Types},
    types::Nothing,
};

#[test]
fn ag5_safe_mode_allows_only_the_methods_that_read() {
    for method in table::all() {
        assert_eq!(allow(method, false), Ok(()), "{}", method.name);
        let in_safe_mode = allow(method, true);
        if method.kind.is_read() {
            assert_eq!(in_safe_mode, Ok(()), "{}", method.name);
        } else {
            let Err(error) = in_safe_mode else {
                panic!("{} acts and is allowed in --safe-mode", method.name)
            };
            assert_eq!(error.code, "control.safe-mode");
            assert_eq!(error.place, format!("method {}", method.name));
            assert!(error.fix.contains("without --safe-mode"), "{}", error.fix);
        }
    }
    assert!(table::all().any(|method| !method.kind.is_read()));
}

#[test]
fn ag5_the_table_has_no_method_closed_to_an_agent() {
    let problems = table_problems(table::all());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The closed lists name every variant: a new one fails here — and does not compile in `index` — until it is
/// decided and written down (docs/decisions/0092). None of them gives a permission, trusts a project, turns a
/// plugin on, answers a person, or reads a secret or the clipboard.
#[test]
fn ag5_the_closed_lists_are_the_ones_the_owner_allowed() {
    fn source_index(source: Source) -> usize {
        match source {
            Source::Application => 0,
            Source::Documentation => 1,
            Source::Contract => 2,
            Source::Registry => 3,
            Source::Documents => 4,
            Source::Diagnostics => 5,
            Source::Plugins => 6,
            Source::History => 7,
            Source::Recordings => 8,
        }
    }
    fn effect_index(effect: Effect) -> usize {
        match effect {
            Effect::SettingsFile => 0,
            Effect::KeymapFile => 1,
            Effect::PluginFolder => 2,
            Effect::AgentEdits => 3,
            Effect::Rollback => 4,
            Effect::PluginCode => 5,
            Effect::Command => 6,
            Effect::Recording => 7,
            Effect::Replay => 8,
        }
    }
    for (index, source) in Source::ALL.into_iter().enumerate() {
        assert_eq!(
            source_index(source),
            index,
            "{source:?} is in Source::ALL once"
        );
    }
    for (index, effect) in Effect::ALL.into_iter().enumerate() {
        assert_eq!(
            effect_index(effect),
            index,
            "{effect:?} is in Effect::ALL once"
        );
    }
    let sources: Vec<String> = Source::ALL
        .iter()
        .map(|source| format!("{source:?}"))
        .collect();
    let effects: Vec<String> = Effect::ALL
        .iter()
        .map(|effect| format!("{effect:?}"))
        .collect();
    assert_eq!(
        sources,
        [
            "Application",
            "Documentation",
            "Contract",
            "Registry",
            "Documents",
            "Diagnostics",
            "Plugins",
            "History",
            "Recordings"
        ],
        "a new source of reading is a decision of the owner (AG-5)"
    );
    assert_eq!(
        effects,
        [
            "SettingsFile",
            "KeymapFile",
            "PluginFolder",
            "AgentEdits",
            "Rollback",
            "PluginCode",
            "Command",
            "Recording",
            "Replay"
        ],
        "a new effect is a decision of the owner (AG-5)"
    );
    // What may change on the disk is the configuration: never the directory of data, where the answers about
    // permissions, the trusted projects and the plugins a person turned off are (docs/decisions/0078, 0081).
    for effect in Effect::ALL {
        for path in effect.configuration() {
            let configuration = ["settings.toml", "keymap.toml", "plugins/"]
                .iter()
                .any(|allowed| path.starts_with(allowed));
            assert!(configuration, "{effect:?}: {path}");
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Switch {
    #[allow(dead_code)]
    plugin: String,
    #[allow(dead_code)]
    enabled: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Secret {
    secret: String,
}

fn fake(name: &'static str, kind: Kind, types: Types) -> Method {
    Method {
        name,
        summary: "A method somebody adds.",
        text: "A method somebody adds to the table.",
        kind,
        scope: Scope::Project,
        runs: Runs::Long,
        types,
        limits: Limits {
            time: Duration::from_secs(1),
            ..Limits::SMALL
        },
        example: Example {
            input: "{}",
            output: "{}",
        },
        errors: &[],
        since: "0.1.0",
    }
}

/// The check catches a method added to give what is closed to an agent, whatever it says it changes.
#[test]
fn ag5_a_method_added_to_grant_trust_switch_on_answer_or_read_a_secret_is_caught() {
    let nothing = Types::of::<Nothing, Nothing>();
    let added = [
        (
            fake(
                "plugins.grant-permissions",
                Kind::Act(&[Effect::PluginFolder]),
                nothing,
            ),
            "name `plugins.grant-permissions` speaks of `permission`",
        ),
        (
            fake("projects.trust", Kind::Act(&[Effect::Command]), nothing),
            "speaks of `trust`",
        ),
        (
            fake(
                "plugins.switch",
                Kind::Act(&[Effect::PluginCode]),
                Types::of::<Switch, Nothing>(),
            ),
            "property input.enabled `enabled` speaks of `enable`",
        ),
        (
            fake("dialogs.confirm", Kind::Act(&[Effect::Command]), nothing),
            "speaks of `confirm`",
        ),
        (
            fake(
                "plugins.values",
                Kind::Read(&[Source::Plugins]),
                Types::of::<Nothing, Secret>(),
            ),
            "property answer.secret `secret` speaks of `secret`",
        ),
        (
            fake(
                "editor.clipboard",
                Kind::Read(&[Source::Documents]),
                nothing,
            ),
            "speaks of `clipboard`",
        ),
        (
            fake("plugins.touch", Kind::Act(&[]), nothing),
            "acts, and names nothing it changes",
        ),
        (
            fake("plugins.peek", Kind::Read(&[]), nothing),
            "reads, and names nothing it reads",
        ),
    ];
    for (method, expected) in &added {
        let mut methods: Vec<&Method> = table::all().collect();
        methods.push(method);
        let problems = table_problems(methods);
        assert!(
            problems.iter().any(|problem| problem.contains(expected)),
            "{}: {problems:?}",
            method.name
        );
    }
    // A method that reads may say what a plugin asks for and whether a person allowed it: reading is not granting.
    let reads_permissions = fake("plugins.peek", Kind::Read(&[Source::Plugins]), nothing);
    assert!(table_problems([&reads_permissions]).is_empty());
}

//! AG-5: what an agent may not do through the control API, checked in one place for every face, and a table that
//! cannot get a method closed to an agent without it being seen.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_control_api::{
    Effect, Kind, Runs, Scope, Source,
    policy::{
        CLOSED, CLOSED_SETTINGS, Facts, WHEN_UNSAVED, allow, closed, may_change_setting,
        may_execute, table_problems,
    },
    table::{self, Example, Limits, Method, Types},
    types::Nothing,
};
use webcyclone_core::{ErrorCode, PERSON_ONLY_COMMANDS};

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
            // The task L12 of the list of the owner: an agent asks the program about the code (docs/decisions/0212).
            Source::Code => 6,
            Source::Plugins => 7,
            Source::History => 8,
            Source::Recordings => 9,
            // Decision of the owner 0106, question 5: what the plugins show the person (docs/decisions/0107).
            Source::Shown => 10,
            // The task L13 of the list of the owner, decision of 2026-12-26 (docs/decisions/0212).
            Source::Runs => 11,
            // The requirement RS-4 of stage S: the elements and a picture of the window (docs/decisions/0165), a question
            // to the owner in its report.
            Source::Window => 12,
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
            // The port of a plugin to Rust (stage 6, docs/decisions/0125): a question to the owner in its report.
            Effect::Compile => 9,
            // What a person does in a tool window, told by an agent (review B of stage 6, finding 12).
            Effect::WindowEvent => 10,
            // The task L13 of the list of the owner, decision of 2026-12-26: the person agrees to each call
            // (docs/decisions/0212).
            Effect::ProjectFiles => 11,
            Effect::Program => 12,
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
            "Code",
            "Plugins",
            "History",
            "Recordings",
            "Shown",
            "Runs",
            "Window"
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
            "Replay",
            "Compile",
            // The method the orchestrator asked for after review B of stage 6 (finding 12, decision 0135), a question
            // to the owner in its report.
            "WindowEvent",
            "ProjectFiles",
            "Program"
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PortWithTools {
    #[allow(dead_code)]
    plugin: String,
    #[allow(dead_code)]
    install_tools: bool,
}

/// AG-5, AG-13: the consents of a port to Rust are the person's — the download of the compiler, anything installed on
/// the computer. A method added to give them through the API is caught by its name or its input, whatever it says
/// it changes; the methods of the port in the table are not.
#[test]
fn ag5_ag13_a_method_added_to_download_the_compiler_or_install_tools_is_caught() {
    let nothing = Types::of::<Nothing, Nothing>();
    let added = [
        (
            fake(
                "plugins.download-compiler",
                Kind::Act(&[Effect::Compile]),
                nothing,
            ),
            "speaks of `download`",
        ),
        (
            fake(
                "plugins.port-now",
                Kind::Act(&[Effect::PluginFolder]),
                Types::of::<PortWithTools, Nothing>(),
            ),
            "property input.install_tools `install_tools` speaks of `install`",
        ),
        (
            fake("plugins.allow-port", Kind::Act(&[Effect::Compile]), nothing),
            "speaks of `allow`",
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
    let port: Vec<&Method> = table::all()
        .filter(|method| method.name.starts_with("plugins.port"))
        .collect();
    assert_eq!(port.len(), 4, "the methods of the port");
    assert_eq!(table_problems(port), Vec::<String>::new());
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

/// AG-5: the commands only a person runs are the rows of `policy::CLOSED` with `control.person-only`, and the other
/// way round: a command the core adds to `PERSON_ONLY_COMMANDS` without its row here, or a row the core does not
/// know, fails here (docs/decisions/0097).
#[test]
fn ag5_every_command_only_a_person_runs_has_its_row_and_no_other_does() {
    for command in PERSON_ONLY_COMMANDS.iter().copied() {
        let row = CLOSED.iter().find(|row| row.command == command);
        let Some(row) = row else {
            panic!("{command} is only a person's in the core and has no row in policy::CLOSED")
        };
        assert_eq!(row.code, ErrorCode::ControlPersonOnly, "{command}");
    }
    for row in CLOSED {
        if row.code == ErrorCode::ControlPersonOnly {
            assert!(
                PERSON_ONLY_COMMANDS.contains(&row.command),
                "{} is closed as the person's and the core does not say so",
                row.command
            );
        }
    }
}

/// AG-5 (R32, docs/decisions/0202): a tool of the person has any name, so it has no row: every one is closed.
#[test]
fn ag5_r32_an_agent_runs_no_tool_of_the_person() {
    let command = "external-tools.run-anything";
    let error = may_execute(command, Facts::default()).unwrap_err();
    assert_eq!(error.code, "control.person-only", "{error}");
    assert!(webcyclone_core::is_for_a_person(command));
    assert_eq!(
        may_execute("external-tools-of-others.run", Facts::default()),
        Ok(())
    );
}

/// AG-5: a row is one command with its code, why and what to do instead; the codes are the ones the method names.
#[test]
fn ag5_ag6_a_closed_command_says_why_and_what_to_do_instead() {
    let execute = table::find("commands.execute").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for row in CLOSED {
        assert!(seen.insert(row.command), "{} has two rows", row.command);
        assert!(
            [
                ErrorCode::ControlPersonOnly,
                ErrorCode::ControlClipboard,
                ErrorCode::DialogsNotAsked
            ]
            .contains(&row.code),
            "{}: {:?}",
            row.command,
            row.code
        );
        assert!(execute.errors.contains(&row.code), "{:?}", row.code);
        assert!(
            !row.why.is_empty() && !row.instead.is_empty(),
            "{}",
            row.command
        );
        let error = may_execute(row.command, Facts::default()).unwrap_err();
        assert_eq!(error.code, row.code.as_str(), "{}", row.command);
        assert_eq!(
            error.place,
            format!("commands.execute: command {}", row.command)
        );
        assert!(error.message.contains(row.why), "{error}");
        assert_eq!(error.fix, row.instead);
    }
    for command in [
        "editor.cut",
        "editor.copy",
        "editor.paste",
        "terminal.copy",
        "terminal.paste",
        "terminal.copy-output",
        "terminal.copy-command",
    ] {
        let row = CLOSED.iter().find(|row| row.command == command);
        assert_eq!(
            row.map(|row| row.code),
            Some(ErrorCode::ControlClipboard),
            "{command}"
        );
    }
    assert_eq!(may_execute("editor.select-all", Facts::default()), Ok(()));
}

/// L13 (the decision of the owner of 2026-12-26, docs/decisions/0212, section 11): a command asks the person nothing, so
/// an agent runs none that changes the text or the files, the branch or the commits, or starts a program of the project.
/// The advice names what asks. What only shows, chooses or saves what the person wrote stays open.
#[test]
fn l13_ag5_no_command_changes_the_project_without_a_question() {
    for (command, instead) in [
        ("editor.reformat", "code.format"),
        ("editor.reformat-with-prettier", "code.format"),
        ("editor.optimize-imports", "edit the file yourself"),
        ("editor.undo", "edit the file yourself"),
        ("editor.apply-first-fix", "edit the file yourself"),
        ("editor.markdown-bold", "edit the file yourself"),
        ("editor.reload-from-disk", "ask the person"),
        ("editor.create-file", "make the file"),
        ("project-tree.create", "make the file"),
        ("editor.take-code-style", "ask the person"),
        ("terminal.rerun", "runs.start"),
        ("terminal.stop-program", "ask the person"),
        ("lsp.check-project", "code.check"),
        ("lsp.download", "ask the person"),
        ("git.checkout", "run `git`"),
        ("git.pull", "run `git`"),
        ("git.merge-apply", "resolve the conflict"),
        ("git.commit", "run `git`"),
        ("git.delete-branch", "ask the person"),
        ("git.branch-delete", "ask the person"),
    ] {
        let error = may_execute(command, Facts::default()).unwrap_err();
        assert_eq!(error.code, "dialogs.not-asked", "{command}");
        assert!(error.fix.contains(instead), "{command}: {}", error.fix);
    }
    for command in [
        "editor.open-file",
        "editor.save",
        "editor.save-all",
        "git.fetch",
        "git.push",
        "git.create-tag",
        "git.show-diff",
        "terminal.new-tab",
        "lsp.restart",
    ] {
        assert_eq!(may_execute(command, Facts::default()), Ok(()), "{command}");
    }
}

/// The advice of a closed command names no command that is closed too: a method of the same name is said to be one.
#[test]
fn ag6_the_advice_of_a_closed_command_can_be_followed() {
    for row in CLOSED {
        let is_a_name =
            |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.');
        for word in row.instead.split(|letter| !is_a_name(letter)) {
            let is_closed = CLOSED.iter().any(|closed| closed.command == word);
            let is_a_method = table::find(word).is_some() && row.instead.contains("the method");
            assert!(
                !is_closed || is_a_method,
                "{} is sent to {word}: {}",
                row.command,
                row.instead
            );
        }
    }
}

/// AG-5: the answer of a confirmation is closed whatever its id; closing a tab is closed while a document is not
/// saved, and runs otherwise.
#[test]
fn ag5_the_answers_of_confirmations_and_closing_unsaved_documents_are_closed() {
    let answer = Facts {
        confirmation_answer: true,
        ..Facts::default()
    };
    let Err(error) = may_execute("acme.todo.delete-confirmed", answer) else {
        panic!("an agent may run the answer of a confirmation")
    };
    assert_eq!(error.code, "commands.confirmation-only", "{error}");
    assert_eq!(
        may_execute("acme.todo.delete-confirmed", Facts::default()),
        Ok(())
    );
    let unsaved = Facts {
        unsaved: true,
        ..Facts::default()
    };
    for command in WHEN_UNSAVED {
        assert_eq!(may_execute(command, Facts::default()), Ok(()), "{command}");
        let Err(error) = may_execute(command, unsaved) else {
            panic!("{command} runs while a document is not saved: it would ask the person")
        };
        assert_eq!(error.code, "dialogs.not-asked", "{error}");
        assert!(error.fix.contains("editor.save-all"), "{error}");
    }
    assert_eq!(closed("editor.save", unsaved), None);
}

/// AG-5: the settings only a person changes are refused with what they do; the others pass.
#[test]
fn ag5_the_settings_only_a_person_changes_are_refused() {
    for setting in CLOSED_SETTINGS {
        let Err(error) = may_change_setting(setting.key) else {
            panic!(
                "{} is only a person's and an agent may change it",
                setting.key
            )
        };
        assert_eq!(error.code, "control.person-only", "{error}");
        assert_eq!(error.place, format!("setting {}", setting.key));
        assert!(error.message.contains(setting.why), "{error}");
    }
    for open in [
        "git.path",
        "editor.autosave",
        "ui.theme",
        "acme.hello.greeting",
    ] {
        assert_eq!(may_change_setting(open), Ok(()), "{open}");
    }
}

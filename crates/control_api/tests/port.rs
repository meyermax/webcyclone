//! The port of a plugin to Rust in the control API (stage 6, step 2, docs/decisions/0125): its methods in the table,
//! waiting for the steps that make their handlers and seen by no agent until then; the state of the port every
//! plugin has, as the contract says it; the codes of the port, each with what happened and what to do.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use webcyclone_control_api::{
    Effect, Kind, NOT_YET, Runs, Scope, Source, ctl, documentation,
    errors::unknown_method,
    is_waiting, mcp, pages,
    plugins::{Port, PortState},
    reference, step_of, table,
};
use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, plugins::PortState as Contract},
};

/// AG-12, AG-13, AG-14: the methods of the port are in the table with what they read or change, each waiting for the
/// step of the plan of stage 6 that makes its handler. What a person allows — the compiler, the tools of the system —
/// none of them takes: each has only the plugin as its input.
#[test]
fn ag12_ag13_ag14_the_methods_of_the_port_wait_for_their_steps() {
    let expected: [(&str, Option<u8>, Kind); 4] = [
        // Step 3 gave its handler (docs/decisions/0130).
        ("plugins.port", None, Kind::Act(&[Effect::PluginFolder])),
        // Step 4 made its handler (docs/decisions/0129).
        ("plugins.port-check", None, Kind::Act(&[Effect::Compile])),
        // Step 6 made the handlers of the gate (docs/decisions/0131).
        (
            "plugins.port-activate",
            None,
            Kind::Act(&[
                Effect::Compile,
                Effect::Replay,
                Effect::PluginFolder,
                Effect::PluginCode,
            ]),
        ),
        (
            "plugins.port-info",
            None,
            Kind::Read(&[Source::Application, Source::Plugins, Source::Recordings]),
        ),
    ];
    for (name, step, kind) in expected {
        let method = table::find(name).unwrap_or_else(|| panic!("{name} is not in the table"));
        assert_eq!(step_of(name), step, "{name}: the step of its handler");
        assert_eq!(method.kind, kind, "{name}");
        assert_eq!(method.scope, Scope::Project, "{name}");
        assert_eq!(method.runs, Runs::Long, "{name}");
        let input = method.input_schema();
        let properties: BTreeSet<&str> = input["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            properties,
            BTreeSet::from(["plugin", "project"]),
            "{name}: the plugin, nothing a person answers"
        );
    }
    let in_the_table: Vec<&str> = table::all()
        .map(|method| method.name)
        .filter(|name| name.starts_with("plugins.port"))
        .collect();
    assert_eq!(in_the_table.len(), 4, "{in_the_table:?}");
    // The step that writes the module and the mark answers the change it made (AG-4).
    for name in ["plugins.port", "plugins.port-activate"] {
        let output = table::find(name).unwrap().output_schema();
        assert!(output["properties"].get("change").is_some(), "{name}");
    }
}

/// AG-13 (the addendum to docs/decisions/0124): the build of a port needs no linker of the system, so nothing an agent
/// or a person reads speaks of it — no code that cannot come, no field of the state of the computer that always says
/// the same: the pages for agents, the texts and schemas of every method of the table, those that wait too, the codes,
/// the skill of the session of an agent and the texts of the window Plugins. They come back with the first package of
/// the set of the build that needs the linker.
#[test]
fn ag13_no_text_speaks_of_the_tools_of_the_system() {
    let machine =
        &table::find("plugins.port-info").unwrap().output_schema()["properties"]["machine"];
    let fields: BTreeSet<&str> = machine["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(fields, BTreeSet::from(["compiler", "sandbox"]), "{machine}");
    let mut read: Vec<(String, String)> = documentation::files()
        .map(|(path, text)| (format!("docs/agent/{path}"), text.to_owned()))
        .collect();
    read.push(("the errors".into(), pages::errors_page()));
    read.push((
        "the skill".into(),
        webcyclone_control_api::claude_session::SKILL_TEXT.to_owned(),
    ));
    for method in table::all() {
        let schemas = format!("{} {}", method.input_schema(), method.output_schema());
        read.push((
            method.name.to_owned(),
            format!(
                "{} {} {schemas} {}",
                method.summary, method.text, method.example.output
            ),
        ));
    }
    for code in webcyclone_control_api::codes::every() {
        read.push((
            code.code.to_owned(),
            format!("{} {}", code.meaning, code.fix),
        ));
    }
    let window =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../builtin/plugins/locales/en.toml");
    read.push((
        "the window Plugins".into(),
        std::fs::read_to_string(&window).unwrap(),
    ));
    for (what, text) in &read {
        let lower = text.to_lowercase();
        for words in ["command line tools", "linker", "no-linker"] {
            assert!(!lower.contains(words), "{what} speaks of `{words}`");
        }
    }
}

/// The names of the methods that wait for their handlers.
fn waiting() -> Vec<&'static str> {
    NOT_YET
        .iter()
        .flat_map(|waiting| waiting.methods.iter().copied())
        .collect()
}

/// Whether `text` names `method` as a word: not as the start of a longer name (`plugins.port` in `plugins.port-check`).
fn names(text: &str, method: &str) -> bool {
    text.match_indices(method).any(|(at, _)| {
        let after = text[at + method.len()..].chars().next();
        let before = text[..at].chars().next_back();
        let part =
            |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
        !part(after) && !part(before)
    })
}

/// AG-1, AG-7: a method that waits for its handler is in no face of the API and in no text an agent reads: the
/// socket names only the methods that answer, `ctl` refuses its call and its help as a name of no method, the bridge
/// of MCP lists no tool for it, and neither the pages of `docs/agent` — the reference of the methods, the errors, what
/// is closed —, nor the texts and schemas of the methods that answer, nor the codes, nor the skill of the session of
/// an agent name it.
#[test]
fn ag1_ag7_no_face_and_no_text_names_a_method_that_waits() {
    let waiting = waiting();
    // Stage 6 emptied the list at its step 6 (docs/decisions/0131): nothing waits now; what follows holds for the
    // methods a later stage makes wait.
    assert!(waiting.is_empty(), "{waiting:?}");
    assert!(names("call plugins.port now", "plugins.port"));
    assert!(!names("call plugins.port-check now", "plugins.port"));
    assert!(!names("`plugins.portable`", "plugins.port"));
    let mut read: Vec<(String, String)> = Vec::new();
    for (path, text) in documentation::files() {
        read.push((format!("docs/agent/{path}"), text.to_owned()));
    }
    read.push(("the reference".into(), reference::methods_page()));
    read.push(("the errors".into(), pages::errors_page()));
    read.push(("what is closed".into(), pages::closed_page()));
    read.push((
        "the skill".into(),
        webcyclone_control_api::claude_session::SKILL_TEXT.to_owned(),
    ));
    for method in table::answering() {
        let schemas = format!("{} {}", method.input_schema(), method.output_schema());
        let said = format!("{} {} {schemas}", method.summary, method.text);
        read.push((method.name.to_owned(), said));
    }
    for code in webcyclone_control_api::codes::every() {
        read.push((
            code.code.to_owned(),
            format!("{} {}", code.meaning, code.fix),
        ));
    }
    let tools: Vec<Value> = mcp::tools();
    let unknown = unknown_method("plugins.nothing");
    for method in &waiting {
        assert!(is_waiting(method));
        for (what, text) in &read {
            assert!(!names(text, method), "{what} names {method}, which waits");
        }
        // The socket and the message of a name of no method.
        assert!(!names(&unknown.expected, method), "{}", unknown.expected);
        assert!(table::find_answering(method).is_none(), "{method}");
        // `ctl`: the call and the help are refused as of a name of no method.
        for args in [
            vec![method.to_string()],
            vec![method.to_string(), "--help".into()],
        ] {
            let refused = ctl::parse(&args)
                .err()
                .unwrap_or_else(|| panic!("ctl {args:?} is taken"));
            assert_eq!(refused.code, "control.unknown-method", "ctl {args:?}");
        }
        // MCP: no tool.
        assert!(
            tools.iter().all(|tool| tool["name"] != json!(method)),
            "MCP lists {method}"
        );
    }
}

/// AG-14, AG-16: the state of the port of a plugin is the one of the contract, its reason apart, in the words an agent
/// reads: one definition from the host to the window Plugins and `plugins.list`.
#[test]
fn ag14_ag16_the_port_an_agent_reads_is_the_one_of_the_contract() {
    let trap = ApiError::new(
        "plugin.trap",
        "plugin acme.todo",
        "panicked at rust/src/lib.rs:33:32",
        "a call that returns",
        "return an error",
    );
    let stale = ErrorCode::PortStale.error("plugin acme.todo", "the snapshot changed", "e", "f");
    for (contract, state, reason) in [
        (Contract::None, PortState::None, None),
        (Contract::Suggested, PortState::Suggested, None),
        (Contract::Project, PortState::Project, None),
        (Contract::Active, PortState::Active, None),
        (
            Contract::Stale(stale.clone()),
            PortState::Stale,
            Some(&stale),
        ),
        (
            Contract::FellBack(trap.clone()),
            PortState::FellBack,
            Some(&trap),
        ),
    ] {
        let port = Port::of(contract.clone());
        assert_eq!(port.state, state, "{contract:?}");
        assert_eq!(
            port.reason.as_ref().map(|reason| reason.code.as_str()),
            reason.map(|reason| reason.code.as_str()),
            "{contract:?}"
        );
    }
    let fell_back = serde_json::to_value(Port::of(Contract::FellBack(trap))).unwrap();
    assert_eq!(fell_back["state"], json!("fell-back"));
    assert_eq!(fell_back["reason"]["code"], json!("plugin.trap"));
    assert_eq!(
        serde_json::to_value(Port::of(Contract::Project)).unwrap(),
        json!({"state": "project"}),
        "no reason without one"
    );
}

/// AG-6: every code of the port says what happened and what to do, in the words of an agent: the list is the one of
/// the core, each code is explained once, and the methods of the port name only codes that are.
#[test]
fn ag6_ag12_every_code_of_the_port_says_what_happened_and_what_to_do() {
    let port: BTreeSet<&str> = ErrorCode::ALL
        .iter()
        .map(|code| code.as_str())
        .filter(|code| code.starts_with("port.") || *code == "plugin.module-refused")
        .collect();
    assert_eq!(
        port,
        BTreeSet::from([
            "plugin.module-refused",
            "port.build-failed",
            "port.build-stopped",
            "port.fell-back",
            "port.no-project",
            "port.no-sandbox",
            "port.not-ported",
            "port.other-contract",
            "port.replay-differs",
            "port.stale",
            "port.toolchain-missing",
            "port.uncovered-handlers",
            "port.unwritable",
        ])
    );
    let every = webcyclone_control_api::codes::every();
    for code in &port {
        let explained: Vec<_> = every
            .iter()
            .filter(|explained| explained.code == *code)
            .collect();
        assert_eq!(explained.len(), 1, "{code} is explained once");
        let explained = explained[0];
        for text in [explained.meaning, explained.fix] {
            assert_eq!(
                webcyclone_control_api::codes::text_problem(text),
                None,
                "{code}: {text}"
            );
        }
        assert!(
            explained.meaning.len() > 40 && explained.fix.len() > 20,
            "{code}"
        );
    }
    let explained: BTreeSet<&str> = every.iter().map(|explained| explained.code).collect();
    for method in table::all().filter(|method| method.name.starts_with("plugins.port")) {
        for code in method.errors {
            assert!(
                explained.contains(code.as_str()),
                "{}: {}",
                method.name,
                code.as_str()
            );
        }
    }
}

/// The facts of the task of a plugin of two modules, one recording that calls its command, and a handler none calls.
fn facts() -> webcyclone_control_api::port_task::Facts {
    use webcyclone_control_api::port_task::{Facts, Handler, Recording};
    let folder = std::path::PathBuf::from(
        "/Users/me/Library/Application Support/webcyclone/plugins/acme.todo",
    );
    Facts {
        id: "acme.todo".into(),
        name: "TODO Marks".into(),
        folder: folder.clone(),
        modules: vec!["frozen/src/scan.ts".into(), "frozen/src/main.ts".into()],
        handlers: vec![
            Handler {
                name: "command-handler.run".into(),
                method: "commandHandler.run".into(),
                by: vec!["command acme.todo.refresh".into()],
                required: true,
            },
            Handler {
                name: "tool-window-handler.list-items".into(),
                method: "toolWindowHandler.listItems".into(),
                by: vec!["tool window acme.todo.list".into()],
                required: true,
            },
            Handler {
                name: "settings-handler.changed".into(),
                method: "settingsHandler.changed".into(),
                by: vec!["setting acme.todo.words".into()],
                required: false,
            },
        ],
        recordings: vec![
            Recording {
                name: "every-handler".into(),
                file: folder.join("recordings/every-handler.json"),
                calls: 66,
                handlers: vec!["command-handler.run".into()],
                unreadable: None,
            },
            Recording {
                name: "broken".into(),
                file: folder.join("recordings/broken.json"),
                calls: 0,
                handlers: Vec::new(),
                unreadable: Some("recording.invalid: the file is not JSON".into()),
            },
        ],
    }
}

/// AG-12: the task names the snapshot and its modules, the recordings with their calls, the handlers and the ones no
/// recording calls, where the sources go and the rules — the answer with absolute paths, `rust/TASK.md` with the paths
/// from the folder of the plugin, which it goes with: the same sentences, the same lists, no path of the computer.
#[test]
fn ag12_the_task_names_the_snapshot_the_recordings_and_the_handlers_none_calls() {
    use webcyclone_control_api::port_task::{RULES, task, task_file};
    let facts = facts();
    let folder = facts.folder.display().to_string();
    let task = task(&facts);
    assert_eq!(task.snapshot, format!("{folder}/frozen"));
    assert_eq!(task.modules, ["frozen/src/scan.ts", "frozen/src/main.ts"]);
    assert_eq!(
        task.recordings,
        [
            format!("{folder}/recordings/every-handler.json"),
            format!("{folder}/recordings/broken.json")
        ]
    );
    assert_eq!(
        task.handlers,
        [
            "command-handler.run",
            "tool-window-handler.list-items",
            "settings-handler.changed"
        ]
    );
    // Needed and called by no recording; the event of the setting is not needed.
    assert_eq!(task.uncovered, ["tool-window-handler.list-items"]);
    assert_eq!(task.sources, format!("{folder}/rust/src"));
    assert!(task.written.is_empty(), "the caller says what it wrote");
    assert_eq!(task.rules, RULES);
    for words in [
        "Port the plugin TODO Marks (acme.todo) to Rust",
        &format!("of its folder {folder}"),
        "as its 2 recordings show",
        &format!("is {folder}/rust/TASK.md"),
        "`port.not-ported`",
    ] {
        assert!(task.text.contains(words), "{words}: {}", task.text);
    }
    let file = task_file(&facts);
    assert!(!file.contains(&folder), "no path of the computer:\n{file}");
    assert!(!file.contains("/Users/"), "{file}");
    for words in [
        "# The port of TODO Marks (acme.todo) to Rust",
        "Port the plugin TODO Marks (acme.todo) to Rust: write `rust/src/` of its folder so that",
        "is this file",
        "- `frozen/src/scan.ts`\n- `frozen/src/main.ts`\n",
        "| `command-handler.run` | `commandHandler.run` | command acme.todo.refresh | yes | `every-handler` |",
        "| `tool-window-handler.list-items` | `toolWindowHandler.listItems` | tool window acme.todo.list | yes | none |",
        "| `settings-handler.changed` | `settingsHandler.changed` | setting acme.todo.words | no | none |",
        "No recording calls `tool-window-handler.list-items`: a version in Rust is turned on only when a recording \
         reaches each handler its contributions need",
        "- `recordings/every-handler.json`: 66 calls into the plugin",
        "- `recordings/broken.json`: cannot be replayed: recording.invalid: the file is not JSON",
    ] {
        assert!(file.contains(words), "{words}:\n{file}");
    }
    for rule in RULES {
        assert!(file.contains(&format!("- {rule}\n")), "{rule}");
        assert_eq!(
            webcyclone_control_api::codes::text_problem(rule),
            None,
            "{rule}"
        );
    }
    // Without recordings: record them first.
    let mut none = facts.clone();
    none.recordings.clear();
    let task = webcyclone_control_api::port_task::task(&none);
    assert!(
        task.text
            .contains("record its scenarios first with `recording.start`"),
        "{}",
        task.text
    );
    assert_eq!(
        task.uncovered,
        ["command-handler.run", "tool-window-handler.list-items"]
    );
}

/// AG-1, AG-7, AG-12: the task names a method that comes after the port — compiling the sources, turning the version
/// in Rust on — only once it answers: its line is there when the step of its handler takes it out of `NOT_YET`, and
/// `next` names it; until then the task says that this WebCyclone cannot do it yet. Neither the answer nor
/// `rust/TASK.md` names a method that waits.
#[test]
fn ag1_ag12_the_task_names_a_method_that_comes_after_only_once_it_answers() {
    use webcyclone_control_api::port_task::{
        AFTER, NOT_TURNED_ON, task, task_file, task_file_with, task_with,
    };
    let facts = facts();
    let now = task(&facts);
    let file = task_file(&facts);
    for method in waiting() {
        assert!(!names(&now.text, method), "{method}: {}", now.text);
        assert!(!names(&file, method), "{method}:\n{file}");
        assert!(!now.next.iter().any(|next| next == method), "{method}");
    }
    let answering: Vec<&str> = AFTER
        .iter()
        .map(|(method, _)| *method)
        .filter(|method| !is_waiting(method))
        .collect();
    assert_eq!(
        now.next, answering,
        "`next`: the methods that answer, in order"
    );
    for (method, sentence) in AFTER {
        assert_eq!(now.text.contains(sentence), !is_waiting(method), "{method}");
    }
    // Every method of the lines answers: each line is there, in order, and nothing says it cannot be done.
    let all = task_with(&facts, &|_| true);
    let methods: Vec<&str> = AFTER.iter().map(|(method, _)| *method).collect();
    assert_eq!(all.next, methods);
    let file = task_file_with(&facts, &|_| true);
    for (method, sentence) in AFTER {
        assert!(names(sentence, method), "{method}: its line names it");
        assert!(all.text.contains(sentence), "{method}: {}", all.text);
        assert!(
            file.contains(&format!("- {sentence}\n")),
            "{method}:\n{file}"
        );
    }
    assert!(!all.text.contains("cannot compile a port"), "{}", all.text);
    assert!(!all.text.contains(NOT_TURNED_ON) && !file.contains(NOT_TURNED_ON));
    // The check answers and turning on waits: the task says that the port ends at the check, never a step it cannot
    // take; so does the page of the port.
    let (check, turn_on) = (AFTER[0].0, AFTER[AFTER.len() - 1].0);
    let checks = |method: &str| method == check;
    let partly = task_with(&facts, &checks);
    assert_eq!(partly.next, [check]);
    assert!(!names(&partly.text, turn_on), "{}", partly.text);
    assert!(partly.text.ends_with(NOT_TURNED_ON), "{}", partly.text);
    assert!(task_file_with(&facts, &checks).contains(NOT_TURNED_ON));
    assert_eq!(
        now.text.contains(NOT_TURNED_ON),
        is_waiting(turn_on) && !is_waiting(check)
    );
    // None answers: the task says so.
    let none = task_with(&facts, &|_| false);
    assert!(none.next.is_empty());
    assert!(
        none.text
            .contains("This WebCyclone cannot compile a port or turn it on yet"),
        "{}",
        none.text
    );
    let file = task_file_with(&facts, &|_| false);
    assert!(
        file.contains("This WebCyclone cannot compile a port or turn it on yet"),
        "{file}"
    );
}

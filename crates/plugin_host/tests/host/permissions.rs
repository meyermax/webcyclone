//! The check of every call of a third-party plugin (PL-14, SEC-1, AG-5, docs/decisions/0078), function by function:
//! a plugin of JavaScript (`tests/plugins/probe`) calls one function per question of its tool window and answers
//! with what it got or the code of the error. Every rule of `core::PERMISSION_RULES` has its pair here — without
//! the permission (or with what is not the plugin's own) and with it — and the counter
//! ([`pl14_every_rule_has_its_pair_of_tests`]) fails when a rule has none.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use tempfile::TempDir;
use webcyclone_core::{
    ClipboardRequest, DataStores, LeavingMarks, Need, OwnServices, PERMISSION_RULES, Registry,
    SearchRun, StorageService, TrustLevel,
    api::{
        languages::{Feature, LanguageProvider},
        manifest::{ClipboardAccess, Contribution, FileScope, Permissions},
        processes::ProcessCommand,
        search::{SearchKind, SearchOptions},
        tool_windows::ContentKind,
    },
    testing::{
        self as stubs, confirmation, decoration_source, handlers, notification, pick_list, process,
        search_source, setting, status_item, terminal_provider, text_command, text_prompt,
        tool_window, wait, with_toggle,
    },
};

use super::*;

const PROBE: &str = "acme.probe";
const OTHER: &str = "acme.other";

/// The plugin of JavaScript in a project on the disk, another third-party plugin with the same kinds of
/// contributions, a built-in one with a command and a setting, the settings of the core, a terminal.
struct Probe {
    dir: TempDir,
    /// The real path of the root.
    root: PathBuf,
    test: TestHost,
    plugin: RunningPlugin,
    other: api::Host,
    _own: Arc<OwnServices>,
    /// Kept: a run of a search is the plugin's while it runs.
    _searches: Vec<SearchRun>,
}

fn contributions(id: &str) -> Vec<Contribution> {
    let mut all: Vec<Contribution> =
        with_toggle(tool_window(&format!("{id}.window"), ContentKind::Text)).into();
    all.extend([
        status_item(&format!("{id}.item")).into(),
        notification(&format!("{id}.said"), &format!("{id}.go")).into(),
        process(&format!("{id}.lint")).into(),
        pick_list(&format!("{id}.list")).into(),
        text_command(&format!("{id}.answer"), &[("text", true)]).into(),
        text_prompt(&format!("{id}.prompt"), &format!("{id}.answer")).into(),
        confirmation(&format!("{id}.confirm"), &format!("{id}.go")).into(),
        stubs::command(&format!("{id}.go")).into(),
        decoration_source(&format!("{id}.marks")).into(),
        setting(&format!("{id}.mode"), "split").into(),
        LanguageProvider {
            id: format!("{id}.provider"),
            languages: Vec::new(),
            features: vec![Feature::CodeActions],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
    ]);
    all
}

fn program(program: &str) -> ProcessCommand {
    ProcessCommand {
        program: program.into(),
        arguments: Vec::new(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    }
}

impl Probe {
    fn new(host: &PluginHost) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(dir.path()).unwrap();
        let root = real.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("a.ts"), "let a;\n").unwrap();
        std::fs::write(root.join("src/b.ts"), "let b;\n").unwrap();
        let runtime: Arc<dyn webcyclone_core::Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(&root, runtime.clone());
        test.trust.set(true);
        test.documents.add_file("a.ts", "let a;\n");
        test.documents.add_file("src/b.ts", "let b;\n");
        test.documents.open("a.ts");
        test.processes.add_program("lint");
        // The terminal finds the program of a third-party plugin on the disk, in the PATH of the user
        // (docs/decisions/0090).
        std::fs::create_dir_all(real.join("bin")).unwrap();
        std::fs::write(real.join("bin/lint"), "#!/bin/sh\n").unwrap();
        let path = webcyclone_core::UserPath::given(real.join("bin").display().to_string());
        let _ = test.terminals.clone().with_user_path(path);

        let own = Arc::new(OwnServices {
            storage: StorageService::new(
                DataStores::new(
                    Some(real.join("data/plugin-data")),
                    Arc::new(|_| {}),
                    runtime.clone(),
                ),
                test.paths.clone(),
            ),
            secrets: stubs::secrets_in_memory(),
            leaving: LeavingMarks::new(test.registry.clone()),
            terminals: test.terminals.clone(),
            search: test.services.search.clone(),
            runtime,
        });
        test.registry.set_own_services(&own);
        let (clipboard, requests) = webcyclone_core::clipboard();
        std::thread::spawn(move || {
            block_on(async move {
                let mut text = None;
                while let Some(request) = requests.next().await {
                    match request {
                        ClipboardRequest::Read(answer) => drop(answer.try_send(text.clone())),
                        ClipboardRequest::Write(new, answer) => {
                            text = Some(new);
                            let _ = answer.try_send(());
                        }
                    }
                }
            })
        });
        let mut services = test.host();
        services.clipboard = Arc::new(clipboard);

        // The core and a built-in plugin: their settings and commands.
        let ui = stubs::plugin("ui", vec![setting("ui.zoom", "1").into()]);
        test.registry.register(ui, TrustLevel::BuiltIn).unwrap();
        let mut git = stubs::plugin(
            "git",
            vec![
                stubs::command("git.push").into(),
                setting("git.layout", "split").into(),
            ],
        );
        git.handlers = handlers(|_| async { Ok(()) });
        test.registry.register(git, TrustLevel::BuiltIn).unwrap();
        let mut terminal =
            stubs::plugin("terminal", vec![terminal_provider("terminal.tabs").into()]);
        terminal.handlers = handlers(|_| async { Ok(()) });
        test.registry
            .register(terminal, TrustLevel::BuiltIn)
            .unwrap();

        // Another third-party plugin, whose search never ends while the test runs.
        let mut other = stubs::plugin(OTHER, contributions(OTHER));
        other
            .manifest
            .contributions
            .push(search_source(&format!("{OTHER}.files"), SearchKind::Files).into());
        other.handlers = handlers(|call: String| async move {
            if call.starts_with("search") {
                futures_lite::future::pending::<()>().await;
            }
            Ok(())
        });
        test.registry
            .register(other, TrustLevel::ThirdParty)
            .unwrap();
        let other = test.registry.host_of(&services, OTHER);

        let files = ProjectFiles::new(&root, Some(real.join("data")))
            .unwrap()
            .with_home(real.join("home"));
        let caller = Caller::new(PROBE, test.registry.clone(), Arc::new(files));
        let plugin = host.plugin(
            PROBE,
            source("probe"),
            test.registry.host_of(&services, PROBE),
            caller,
        );
        let mut manifest = stubs::plugin(PROBE, contributions(PROBE));
        manifest
            .manifest
            .contributions
            .push(search_source(&format!("{PROBE}.symbols"), SearchKind::Symbols).into());
        manifest.handlers = plugin.handlers();
        test.registry
            .register(manifest, TrustLevel::ThirdParty)
            .unwrap();
        Self {
            dir,
            root,
            test,
            plugin,
            other,
            _own: own,
            _searches: Vec::new(),
        }
    }

    fn grant(&self, permissions: Permissions) {
        assert!(self.test.registry.set_granted(PROBE, permissions));
    }

    /// What the plugin answered: `ok:<JSON>` or `error:<code>`.
    fn call(&self, question: &str) -> String {
        // A person started a command of the probe a moment ago: it may show its dialogs (docs/decisions/0084).
        let empty = vec![api::commands::Argument::new("text", "")];
        let started = self
            .test
            .calls
            .run_command_by_person(&format!("{PROBE}.answer"), empty);
        started.expect("a command of the probe").detach();
        text(&self.plugin, question).unwrap_or_else(|error| format!("call failed: {error}"))
    }

    /// The number of a process of the other plugin.
    fn foreign_process(&self) -> u32 {
        wait(
            self.other
                .processes
                .start(format!("{OTHER}.lint"), program("lint")),
        )
        .unwrap()
    }

    /// The number of a run of the other plugin in the terminal.
    fn foreign_run(&self) -> u32 {
        wait(self.other.terminals.run("other".into(), program("lint"))).unwrap()
    }

    /// The number of a running search of the other plugin's source: the first search of the project.
    fn foreign_search(&mut self) -> u32 {
        let run = self
            .test
            .services
            .search
            .start(SearchKind::Files, "x", 10, &options())
            .unwrap();
        self._searches.push(run);
        1
    }

    /// A search of the plugin's own source, which it is told the number of.
    fn own_search(&mut self) {
        let run = self
            .test
            .services
            .search
            .start(SearchKind::Symbols, "x", 10, &options())
            .unwrap();
        self._searches.push(run);
        let before = Instant::now();
        while self.call("search.last") == "ok:0" {
            assert!(
                before.elapsed() < Duration::from_secs(30),
                "the source was not asked"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn options() -> SearchOptions {
    SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    }
}

fn nothing() -> Permissions {
    Permissions::default()
}

fn reads_project() -> Permissions {
    let mut permissions = nothing();
    permissions.files.read.push(FileScope::Project);
    permissions
}

fn writes_project() -> Permissions {
    let mut permissions = nothing();
    permissions.files.write.push(FileScope::Project);
    permissions
}

fn runs(program: &str) -> Permissions {
    Permissions {
        processes: vec![program.into()],
        ..nothing()
    }
}

/// Everything a person may allow: a function for built-in plugins only stays refused.
fn everything() -> Permissions {
    let mut permissions = Permissions {
        network: vec!["*.example.com".into(), "example.com".into()],
        processes: vec!["lint".into()],
        clipboard: vec![ClipboardAccess::Read, ClipboardAccess::Write],
        secrets: true,
        commands: vec!["git.push".into()],
        ..nothing()
    };
    permissions.files.write.push(FileScope::Project);
    permissions.files.read.push(FileScope::Path("/".into()));
    permissions
}

/// What an answer is expected to be.
#[derive(Clone, Copy, Debug)]
enum Expect {
    /// Exactly this.
    Is(&'static str),
    /// Not refused by a check: the service answered, whatever it answered.
    Passes,
}

impl Expect {
    fn holds(self, answer: &str) -> bool {
        match self {
            Self::Is(expected) => answer == expected,
            Self::Passes => {
                !answer.starts_with("error:permissions.") && answer.starts_with(['o', 'e'])
            }
        }
    }
}

/// One rule, tried twice.
struct Pair {
    function: &'static str,
    /// What the plugin was granted, the question, the answer: without the permission or with what is not its own.
    without: (fn() -> Permissions, &'static str, Expect),
    /// The same with the permission or with what is its own.
    with: (fn() -> Permissions, &'static str, Expect),
}

const NOT_GRANTED: Expect = Expect::Is("error:permissions.not-granted");
const FOREIGN: Expect = Expect::Is("error:permissions.foreign-contribution");

/// The rules that a permission opens, and the ones no permission opens to a third-party plugin.
fn permission_pairs() -> Vec<Pair> {
    let pair = |function, without, with| Pair {
        function,
        without,
        with,
    };
    let mut pairs = vec![
        pair(
            "commands.execute",
            (nothing, "commands.execute|git.push", NOT_GRANTED),
            (
                || Permissions {
                    commands: vec!["git.push".into()],
                    ..nothing()
                },
                "commands.execute|git.push",
                Expect::Is("ok:null"),
            ),
        ),
        pair(
            "settings.get",
            (
                everything,
                "settings.get|git.layout",
                Expect::Is("error:permissions.foreign-setting"),
            ),
            (
                nothing,
                "settings.get|acme.probe.mode",
                Expect::Is("ok:{\"tag\":\"text\",\"val\":\"split\"}"),
            ),
        ),
        pair(
            "project.read-directory",
            (nothing, "project.read-directory|src", NOT_GRANTED),
            (
                reads_project,
                "project.read-directory|src",
                Expect::Is("ok:[\"b.ts\"]"),
            ),
        ),
        pair(
            "project.read-times",
            (nothing, "project.read-times|src", NOT_GRANTED),
            (
                reads_project,
                "project.read-times|src",
                Expect::Is("ok:[\"b.ts\"]"),
            ),
        ),
        pair(
            "project.absolute-path",
            (nothing, "project.absolute-path|src/b.ts", NOT_GRANTED),
            (
                reads_project,
                "project.absolute-path|src/b.ts",
                Expect::Passes,
            ),
        ),
        pair(
            "documents.open-documents",
            (nothing, "documents.open-documents", Expect::Is("ok:[]")),
            (
                reads_project,
                "documents.open-documents",
                Expect::Is("ok:[\"a.ts\"]"),
            ),
        ),
        pair(
            "documents.active",
            (nothing, "documents.active", Expect::Is("ok:null")),
            (reads_project, "documents.active", Expect::Is("ok:\"a.ts\"")),
        ),
        pair(
            "documents.text",
            (nothing, "documents.text|a.ts", Expect::Is("ok:null")),
            (
                reads_project,
                "documents.text|a.ts",
                Expect::Is("ok:\"let a;\\n\""),
            ),
        ),
        pair(
            "documents.read",
            (nothing, "documents.read|a.ts", NOT_GRANTED),
            (
                reads_project,
                "documents.read|a.ts",
                Expect::Is("ok:\"let a;\\n\""),
            ),
        ),
        pair(
            "documents.apply",
            (reads_project, "documents.apply|src/b.ts", NOT_GRANTED),
            (writes_project, "documents.apply|src/b.ts", Expect::Passes),
        ),
        pair(
            "documents.save",
            (reads_project, "documents.save|a.ts", NOT_GRANTED),
            (writes_project, "documents.save|a.ts", Expect::Passes),
        ),
        pair(
            "processes.start",
            // As written: `lint` is not `/usr/local/bin/lint`.
            (
                || runs("lint"),
                "processes.start|acme.probe.lint|/usr/local/bin/lint",
                NOT_GRANTED,
            ),
            (
                || runs("lint"),
                "processes.start|acme.probe.lint|lint",
                Expect::Is("ok:\"started\""),
            ),
        ),
        pair(
            "terminals.run",
            (|| runs("/usr/bin/lint"), "terminals.run|lint", NOT_GRANTED),
            (
                || runs("lint"),
                "terminals.run|lint",
                Expect::Is("ok:\"ran\""),
            ),
        ),
        pair(
            "system.open-url",
            (
                || Permissions {
                    network: vec!["example.com".into()],
                    ..nothing()
                },
                "system.open-url|https://docs.example.com/x",
                NOT_GRANTED,
            ),
            (
                || Permissions {
                    network: vec!["*.example.com".into()],
                    ..nothing()
                },
                "system.open-url|https://docs.example.com/x",
                Expect::Is("ok:null"),
            ),
        ),
        pair(
            "clipboard.read-text",
            (
                || Permissions {
                    clipboard: vec![ClipboardAccess::Write],
                    ..nothing()
                },
                "clipboard.read-text",
                NOT_GRANTED,
            ),
            (
                || Permissions {
                    clipboard: vec![ClipboardAccess::Read],
                    ..nothing()
                },
                "clipboard.read-text",
                Expect::Passes,
            ),
        ),
        pair(
            "clipboard.write-text",
            (
                || Permissions {
                    clipboard: vec![ClipboardAccess::Read],
                    ..nothing()
                },
                "clipboard.write-text|copied",
                NOT_GRANTED,
            ),
            (
                || Permissions {
                    clipboard: vec![ClipboardAccess::Write],
                    ..nothing()
                },
                "clipboard.write-text|copied",
                Expect::Is("ok:null"),
            ),
        ),
        pair(
            "secrets.get",
            (nothing, "secrets.get|token", NOT_GRANTED),
            (
                || Permissions {
                    secrets: true,
                    ..nothing()
                },
                "secrets.get|token",
                Expect::Is("ok:null"),
            ),
        ),
        pair(
            "secrets.set",
            (nothing, "secrets.set|token|value", NOT_GRANTED),
            (
                || Permissions {
                    secrets: true,
                    ..nothing()
                },
                "secrets.set|token|value",
                Expect::Is("ok:null"),
            ),
        ),
        pair(
            "secrets.delete",
            (nothing, "secrets.delete|token", NOT_GRANTED),
            (
                || Permissions {
                    secrets: true,
                    ..nothing()
                },
                "secrets.delete|token",
                Expect::Is("ok:null"),
            ),
        ),
    ];
    // No permission opens them: refused without any and with all.
    for (function, question) in [
        ("background.start", "background.start|acme.probe.task"),
        (
            "background.finish-before-leaving",
            "background.finish-before-leaving|acme.probe.task",
        ),
        (
            "background.take-turn",
            "background.take-turn|acme.probe.task",
        ),
        ("background.end-turn", "background.end-turn|acme.probe.task"),
        (
            "background.want-turn",
            "background.want-turn|acme.probe.task",
        ),
        ("downloads.fetch", "downloads.fetch|acme.probe.download"),
        ("downloads.find", "downloads.find|acme.probe.download"),
        ("native-views.open", "native-views.open|acme.probe.view"),
        ("native-views.close", "native-views.close|acme.probe.view"),
        ("vcs.set-statuses", "vcs.set-statuses|acme.probe.vcs"),
        ("vcs.bases-changed", "vcs.bases-changed|acme.probe.vcs"),
        ("vcs.watch", "vcs.watch|acme.probe.vcs"),
        ("terminals.ended", "terminals.ended|terminal.tabs"),
        ("plugins.all", "plugins.all"),
        ("plugins.console", "plugins.console|acme.probe"),
        ("plugins.changed", "plugins.changed"),
        ("plugins.reload", "plugins.reload|acme.probe"),
        ("plugins.set-enabled", "plugins.set-enabled|acme.probe"),
        ("plugins.freeze", "plugins.freeze|acme.probe"),
        ("plugins.unfreeze", "plugins.unfreeze|acme.probe"),
        ("plugins.show-folder", "plugins.show-folder|acme.probe"),
        (
            "plugins.start-recording",
            "plugins.start-recording|acme.probe",
        ),
        (
            "plugins.stop-recording",
            "plugins.stop-recording|acme.probe",
        ),
        ("plugins.agent-session", "plugins.agent-session|acme.probe"),
    ] {
        pairs.push(pair(
            function,
            (nothing, question, NOT_GRANTED),
            (everything, question, NOT_GRANTED),
        ));
    }
    pairs
}

/// The rules of what a call names: another plugin's contribution or number, then the plugin's own.
fn own_pairs() -> Vec<Pair> {
    let pair = |function, foreign, own| Pair {
        function,
        without: (|| runs("lint"), foreign, FOREIGN),
        with: (|| runs("lint"), own, Expect::Passes),
    };
    // What adds to what the editor shows about a file is about a file the plugin may read (docs/decisions/0084).
    let reading = |function, foreign, own| Pair {
        function,
        without: (reads_project, foreign, FOREIGN),
        with: (reads_project, own, Expect::Passes),
    };
    vec![
        pair(
            "tool-windows.refresh",
            "tool-windows.refresh|acme.other.window",
            "tool-windows.refresh|acme.probe.window",
        ),
        pair(
            "tool-windows.show",
            "tool-windows.show|acme.other.window",
            "tool-windows.show|acme.probe.window",
        ),
        pair(
            "tool-windows.toggle",
            "tool-windows.toggle|acme.other.window",
            "tool-windows.toggle|acme.probe.window",
        ),
        pair(
            "tool-windows.select",
            "tool-windows.select|acme.other.window",
            "tool-windows.select|acme.probe.window",
        ),
        reading(
            "diagnostics.publish",
            "diagnostics.publish|acme.other.provider",
            "diagnostics.publish|acme.probe.provider",
        ),
        pair("search.add", "search.add|FOREIGN-SEARCH", "search.add|own"),
        pair(
            "status-bar.update",
            "status-bar.update|acme.other.item",
            "status-bar.update|acme.probe.item",
        ),
        pair(
            "notifications.show",
            "notifications.show|acme.other.said",
            "notifications.show|acme.probe.said",
        ),
        pair(
            "notifications.hide",
            "notifications.hide|acme.other.said",
            "notifications.hide|acme.probe.said",
        ),
        pair(
            "processes.write",
            "processes.write|FOREIGN-PROCESS",
            "processes.write|own:acme.probe.lint",
        ),
        pair(
            "processes.close-input",
            "processes.close-input|FOREIGN-PROCESS",
            "processes.close-input|own:acme.probe.lint",
        ),
        pair(
            "processes.read",
            "processes.read|FOREIGN-PROCESS",
            "processes.read|own:acme.probe.lint",
        ),
        pair(
            "processes.kill",
            "processes.kill|FOREIGN-PROCESS",
            "processes.kill|own:acme.probe.lint",
        ),
        pair(
            "processes.finish-before-leaving",
            "processes.finish-before-leaving|FOREIGN-PROCESS",
            "processes.finish-before-leaving|own:acme.probe.lint",
        ),
        pair(
            "processes.resize",
            "processes.resize|FOREIGN-PROCESS",
            "processes.resize|own:acme.probe.lint",
        ),
        pair(
            "processes.foreground",
            "processes.foreground|FOREIGN-PROCESS",
            "processes.foreground|own:acme.probe.lint",
        ),
        pair(
            "pick-lists.show",
            "pick-lists.show|acme.other.list",
            "pick-lists.show|acme.probe.list",
        ),
        pair(
            "dialogs.ask-text",
            "dialogs.ask-text|acme.other.prompt",
            "dialogs.ask-text|acme.probe.prompt",
        ),
        pair(
            "dialogs.confirm",
            "dialogs.confirm|acme.other.confirm",
            "dialogs.confirm|acme.probe.confirm",
        ),
        pair(
            "terminals.wait",
            "terminals.wait|FOREIGN-RUN",
            "terminals.wait|own",
        ),
        pair(
            "terminals.stop",
            "terminals.stop|FOREIGN-RUN",
            "terminals.stop|own",
        ),
        reading(
            "decorations.set",
            "decorations.set|acme.other.marks",
            "decorations.set|acme.probe.marks",
        ),
    ]
}

/// The functions whose call names nothing to check: the store, the secrets and the mark are the plugin's by who
/// calls (docs/decisions/0073); the other plugin's value is not seen.
const OWN_BY_WHO_CALLS: [&str; 5] = [
    "storage.get",
    "storage.keys",
    "storage.set",
    "storage.flush",
    "leaving.mark",
];

/// The functions that need nothing.
const NOTHING: [(&str, &str); 5] = [
    // Of its own call only (UI-10, docs/decisions/0115).
    ("status-bar.progress", "status-bar.progress"),
    ("project.root", "project.root"),
    ("project.is-trusted", "project.is-trusted"),
    ("documents.language-of", "documents.language-of|src/b.ts"),
    ("background.sleep", "background.sleep"),
];

/// PL-14: the counter. Every rule that a permission or the owner of what a call names decides has its pair here;
/// every rule of nothing its one call; no pair names a function that is not one of the world, or a need that is not
/// its rule.
#[test]
fn pl14_every_rule_has_its_pair_of_tests() {
    let mut covered: Vec<(&str, &str)> = Vec::new();
    for pair in permission_pairs() {
        covered.push((pair.function, "permission"));
    }
    for pair in own_pairs() {
        covered.push((pair.function, "own"));
    }
    for function in OWN_BY_WHO_CALLS {
        covered.push((function, "own"));
    }
    for (function, _) in NOTHING {
        covered.push((function, "nothing"));
    }
    let mut missing = Vec::new();
    for (function, need) in PERMISSION_RULES {
        let kind = match need {
            Need::Nothing => "nothing",
            Need::Own => "own",
            _ => "permission",
        };
        let found: Vec<_> = covered
            .iter()
            .filter(|(covered, _)| *covered == function)
            .collect();
        match found.as_slice() {
            [(_, covered_kind)] if *covered_kind == kind => {}
            _ => missing.push(format!("{function} ({need}): {found:?}")),
        }
    }
    let unknown: Vec<_> = covered
        .iter()
        .filter(|(function, _)| webcyclone_core::need_of(function).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "rules without their pair of tests: {missing:#?}"
    );
    assert!(
        unknown.is_empty(),
        "pairs of functions that are not in the world: {unknown:?}"
    );
}

/// PL-14, SEC-1: each rule that a permission decides — without it the call ends with `permissions.not-granted`
/// (the code is in the `catch` of the plugin), with it the service answers; a function for built-in plugins only
/// stays refused with every permission granted.
#[test]
fn pl14_sec1_a_call_without_its_permission_ends_with_an_error_and_with_it_works() {
    let host = new_host();
    let probe = Probe::new(&host);
    let mut failed = Vec::new();
    for pair in permission_pairs() {
        for (side, (granted, question, expected)) in
            [("without", pair.without), ("with", pair.with)]
        {
            probe.grant(granted());
            let answer = probe.call(question);
            if !expected.holds(&answer) {
                failed.push(format!(
                    "{} {side}: {question} → {answer}, expected {expected:?}",
                    pair.function
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    // The error says what is needed and the line of plugin.toml that asks for it.
    probe.grant(nothing());
    let refused = block_on(
        probe
            .plugin
            .handlers()
            .tool_window_handler
            .unwrap()
            .text("documents.read|a.ts".into()),
    );
    assert_eq!(refused.unwrap(), "error:permissions.not-granted");
}

/// PL-14, docs/decisions/0078: what a call names is the plugin's own — another plugin's contribution, process, run in
/// the terminal or run of a search ends with `permissions.foreign-contribution`; its own works.
#[test]
fn pl14_a_call_names_only_what_is_the_plugins_own() {
    let host = new_host();
    let mut probe = Probe::new(&host);
    let process = probe.foreign_process().to_string();
    let run = probe.foreign_run().to_string();
    let search = probe.foreign_search().to_string();
    probe.own_search();
    let mut failed = Vec::new();
    for pair in own_pairs() {
        for (side, (granted, question, expected)) in [("foreign", pair.without), ("own", pair.with)]
        {
            probe.grant(granted());
            let question = question
                .replace("FOREIGN-PROCESS", &process)
                .replace("FOREIGN-RUN", &run)
                .replace("FOREIGN-SEARCH", &search);
            let answer = probe.call(&question);
            if !expected.holds(&answer) {
                failed.push(format!(
                    "{} {side}: {question} → {answer}, expected {expected:?}",
                    pair.function
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");

    // The store and the mark are the plugin's by who calls: the other plugin's value is not seen.
    wait(probe.other.storage.flush(api::storage::Store::Global)).unwrap();
    probe
        .other
        .storage
        .set(
            api::storage::Store::Global,
            "k".into(),
            Some("of the other".into()),
        )
        .unwrap();
    for (question, expected) in [
        ("storage.flush", "ok:null"),
        ("storage.get|k", "ok:null"),
        ("storage.set|k|of the probe", "ok:null"),
        ("storage.get|k", "ok:\"of the probe\""),
        ("storage.keys|", "ok:[\"k\"]"),
        ("leaving.mark|", "ok:null"),
    ] {
        assert_eq!(probe.call(question), expected, "{question}");
    }
    assert_eq!(
        probe
            .other
            .storage
            .get(api::storage::Store::Global, "k".into())
            .unwrap()
            .as_deref(),
        Some("of the other")
    );
    for (function, question) in NOTHING {
        let answer = probe.call(question);
        assert!(answer.starts_with("ok:"), "{function}: {answer}");
    }
}

/// AG-5: no call of a plugin gives permissions — the commands that give or take them back are refused to a plugin
/// that is allowed to run them, and the file of the answers is in the data directory, which no plugin reads or
/// writes whatever it is allowed.
#[test]
fn ag5_no_call_of_a_plugin_gives_permissions() {
    let host = new_host();
    let probe = Probe::new(&host);
    let data = probe.root.parent().unwrap().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("plugin-permissions.toml"), "format = 1\n").unwrap();
    let mut all = everything();
    all.commands.extend(
        webcyclone_core::PERSON_ONLY_COMMANDS
            .iter()
            .map(|it| (*it).to_owned()),
    );
    all.files
        .write
        .push(FileScope::Path(data.display().to_string()));
    probe.grant(all);
    for command in webcyclone_core::PERSON_ONLY_COMMANDS {
        let answer = probe.call(&format!("commands.execute|{command}"));
        assert_eq!(answer, "error:permissions.not-granted", "{command}");
    }
    let file = data.join("plugin-permissions.toml");
    for question in [
        format!("documents.read|{}", file.display()),
        format!("documents.apply|{}", file.display()),
        format!(
            "documents.apply|{}",
            data.join("trusted-projects.toml").display()
        ),
    ] {
        assert_eq!(
            probe.call(&question),
            "error:permissions.not-granted",
            "{question}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "format = 1\n",
        "the answers are as they were"
    );
}

/// The real path of a file in the directory of a probe.
fn at(probe: &Probe, path: &str) -> String {
    probe
        .root
        .parent()
        .unwrap()
        .join(path)
        .display()
        .to_string()
}

/// PL-14, docs/decisions/0012: a file is checked by its real path — twelve cases with real symbolic links (the ones of
/// the probe of step 1, `report-step-1-surface.md`, question 4), a file that a link leads nowhere from, and the data
/// directory.
#[test]
fn pl14_a_file_is_checked_by_its_real_path() {
    use std::os::unix::fs::symlink;

    let host = new_host();
    let probe = Probe::new(&host);
    let real = probe.root.parent().unwrap().to_owned();
    let outside = real.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "s").unwrap();
    symlink(outside.join("secret.txt"), probe.root.join("src/link.txt")).unwrap();
    symlink(&outside, probe.root.join("out")).unwrap();
    symlink(probe.root.join("a.ts"), probe.root.join("inner-link.ts")).unwrap();
    symlink(&probe.root, real.join("project-link")).unwrap();
    symlink(outside.join("gone.txt"), probe.root.join("src/nowhere.txt")).unwrap();
    std::fs::create_dir_all(real.join("home/notes")).unwrap();
    std::fs::write(real.join("home/notes/n.md"), "n").unwrap();
    std::fs::create_dir_all(real.join("data")).unwrap();
    std::fs::write(real.join("data/plugin-permissions.toml"), "format = 1\n").unwrap();

    let mut reads = reads_project();
    reads.files.read.push(FileScope::Path("~/notes".into()));
    let refused = |code: &'static str| Expect::Is(code);
    let cases: Vec<(&str, Permissions, String, Expect)> = vec![
        (
            "a file of the project",
            reads.clone(),
            "documents.read|a.ts".into(),
            Expect::Passes,
        ),
        (
            "through a link to the root",
            reads.clone(),
            format!("documents.read|{}", at(&probe, "project-link/a.ts")),
            Expect::Passes,
        ),
        (
            "a link that stays inside",
            reads.clone(),
            "documents.read|inner-link.ts".into(),
            Expect::Passes,
        ),
        (
            "a link that leads out",
            reads.clone(),
            "documents.read|src/link.txt".into(),
            NOT_GRANTED,
        ),
        (
            "a linked directory",
            reads.clone(),
            "documents.read|out/secret.txt".into(),
            NOT_GRANTED,
        ),
        (
            "`..`",
            reads.clone(),
            "documents.read|src/../../outside/secret.txt".into(),
            refused("error:permissions.unknown-file"),
        ),
        (
            "a file outside",
            reads.clone(),
            format!("documents.read|{}", at(&probe, "outside/secret.txt")),
            NOT_GRANTED,
        ),
        (
            "a named place",
            reads.clone(),
            format!("documents.read|{}", at(&probe, "home/notes/n.md")),
            Expect::Passes,
        ),
        (
            "read is not write",
            reads.clone(),
            "documents.apply|a.ts".into(),
            NOT_GRANTED,
        ),
        (
            "a new file in the project",
            writes_project(),
            "documents.apply|src/new.ts".into(),
            Expect::Passes,
        ),
        (
            "a new file behind a link",
            writes_project(),
            "documents.apply|out/new.txt".into(),
            NOT_GRANTED,
        ),
        (
            "write covers read",
            writes_project(),
            "documents.read|a.ts".into(),
            Expect::Passes,
        ),
        (
            "a link that leads nowhere",
            writes_project(),
            "documents.apply|src/nowhere.txt".into(),
            refused("error:permissions.unknown-file"),
        ),
        (
            "the data directory",
            Permissions {
                files: webcyclone_core::api::manifest::FilePermissions {
                    read: vec![FileScope::Path(real.display().to_string())],
                    write: Vec::new(),
                },
                ..nothing()
            },
            format!(
                "documents.read|{}",
                at(&probe, "data/plugin-permissions.toml")
            ),
            NOT_GRANTED,
        ),
    ];
    let mut failed = Vec::new();
    for (case, granted, question, expected) in cases {
        probe.grant(granted);
        let answer = probe.call(&question);
        if !expected.holds(&answer) {
            failed.push(format!(
                "{case}: {question} → {answer}, expected {expected:?}"
            ));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(
        !outside.join("new.txt").exists(),
        "nothing was written through the link"
    );
    drop(probe.dir);
}

/// AR-4: the check of a path reads the disk on a thread of its own; a slow disk keeps the call that waits for it,
/// not the thread of the plugins: another plugin on the same thread answers meanwhile.
#[test]
fn ar4_a_slow_disk_keeps_the_call_not_the_threads() {
    let host = PluginHost::new(settings(Limits::default(), 1));
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("a.ts"), "let a;\n").unwrap();
    let test = TestHost::at(&root, Arc::new(ThreadRuntime));
    test.documents.add_file("a.ts", "let a;\n");
    let mut manifest = stubs::plugin(PROBE, contributions(PROBE));
    let files = ProjectFiles::new(&root, None)
        .unwrap()
        .with_delay(Duration::from_secs(2));
    let caller = Caller::new(PROBE, test.registry.clone(), Arc::new(files));
    let slow = host.plugin(
        PROBE,
        source("probe"),
        test.registry.host_of(&test.host(), PROBE),
        caller,
    );
    manifest.handlers = slow.handlers();
    test.registry
        .register(manifest, TrustLevel::ThirdParty)
        .unwrap();
    assert!(test.registry.set_granted(PROBE, reads_project()));
    let (_other, neighbour) = plugin(&host, "acme.limits", "limits");
    block_on(neighbour.activate()).unwrap();
    // The root of the project is found once, before a call: what is timed is the check of the file itself.
    assert_eq!(
        text(&slow, "documents.read|a.ts").unwrap(),
        "ok:\"let a;\\n\""
    );

    let reading = std::thread::spawn(move || {
        let answer = text(&slow, "documents.read|a.ts");
        (answer, Instant::now())
    });
    std::thread::sleep(Duration::from_millis(300));
    super::command(&neighbour, "limits.count")
        .expect("the neighbour answers while the disk is slow");
    let answered = Instant::now();
    let (read, read_at) = reading.join().unwrap();
    assert_eq!(read.unwrap(), "ok:\"let a;\\n\"");
    assert!(
        answered < read_at,
        "the neighbour answered before the slow disk did"
    );
}

/// PL-14: a third-party plugin may do nothing until what it was granted is said; a plugin that is not registered
/// may do nothing either.
#[test]
fn pl14_a_plugin_is_granted_nothing_until_it_is_said() {
    let host = new_host();
    let probe = Probe::new(&host);
    assert_eq!(
        probe.call("documents.read|a.ts"),
        "error:permissions.not-granted"
    );
    assert_eq!(probe.call("documents.open-documents"), "ok:[]");
    assert_eq!(Registry::new().allowed(PROBE), None);
}

/// PL-14, docs/decisions/0090: that something was missed, the trust of the project too, is told to a plugin that may read
/// nothing as well; the places of the project are told only when it may read them.
#[test]
fn pl14_a_plugin_that_may_read_nothing_hears_that_it_missed_something() {
    use webcyclone_core::api::project::ProjectEvent;

    let host = new_host();
    let probe = Probe::new(&host);
    let project = probe.plugin.handlers().project_handler.clone().unwrap();
    let tell = |places: &[&str]| {
        let places = places.iter().map(|&place| place.to_owned()).collect();
        block_on(project.event(ProjectEvent::Rescan(places))).unwrap();
        probe.call("events")
    };
    probe.grant(nothing());
    assert_eq!(tell(&["src"]), "ok:[]", "it may not read the place");
    assert_eq!(tell(&[]), "ok:[\"rescan []\"]");
    probe.grant(reads_project());
    assert_eq!(tell(&["src"]), "ok:[\"rescan [\\\"src\\\"]\"]");
}

/// PL-14, PL-6, docs/decisions/0075: the events of documents, of the selection and of the files of the project
/// reach a plugin only about the files it may read, by their real paths; a quick fix of its own is asked only about
/// a document it may read, and its edits are only of files it may write.
#[test]
fn pl14_events_and_questions_are_only_about_what_the_plugin_may_read() {
    use std::os::unix::fs::symlink;

    use webcyclone_core::api::{
        documents::{ActiveEditor, DocumentEvent},
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Position, Range},
    };

    let host = new_host();
    let probe = Probe::new(&host);
    let outside = probe.root.parent().unwrap().join("outside.txt");
    std::fs::write(&outside, "secret\n").unwrap();
    let outside = outside.display().to_string();
    symlink(&outside, probe.root.join("src/link.txt")).unwrap();
    probe.test.documents.add_file(&outside, "secret\n");
    let inside_document = probe.test.documents.open("a.ts");
    let outside_document = probe.test.documents.open(&outside);
    let handlers = probe.plugin.handlers();
    let documents = handlers.document_handler.clone().unwrap();
    let project = handlers.project_handler.clone().unwrap();
    let language = handlers.language_handler.clone().unwrap();
    let active = |path: &str| ActiveEditor {
        path: path.into(),
        version: 1,
        selection: Range::at(Position::new(0, 0)),
        caret: Position::new(0, 0),
    };
    let tell = |probe: &Probe| {
        block_on(documents.event(DocumentEvent::Opened(inside_document.clone()))).unwrap();
        block_on(documents.event(DocumentEvent::Opened(outside_document.clone()))).unwrap();
        block_on(documents.event(DocumentEvent::SelectionChanged(active(&outside)))).unwrap();
        block_on(documents.event(DocumentEvent::SelectionChanged(active("a.ts")))).unwrap();
        let change = |path: &str| FileChange {
            path: path.into(),
            kind: ChangeKind::Changed,
        };
        let files = vec![change("src/b.ts"), change("src/link.txt")];
        block_on(project.event(ProjectEvent::FilesChanged(files))).unwrap();
        block_on(documents.event(DocumentEvent::Closed(outside.clone()))).unwrap();
        probe.call("events")
    };

    probe.grant(nothing());
    assert_eq!(tell(&probe), "ok:[]", "nothing about files it may not read");

    probe.grant(reads_project());
    assert_eq!(
        tell(&probe),
        "ok:[\"opened a.ts\",\"selection-changed a.ts\",\"files-changed [\\\"src/b.ts\\\"]\"]",
        "only about the files of the project, by their real paths"
    );

    let range = Range::at(Position::new(0, 0));
    let actions = |document| {
        block_on(language.code_actions(format!("{PROBE}.provider"), document, range, None)).unwrap()
    };
    assert!(
        actions(outside_document.clone()).is_empty(),
        "not asked about a file it may not read"
    );
    assert_eq!(actions(inside_document.clone()).len(), 1);
    let resolve = |data: &str| {
        block_on(language.resolve_code_action(
            format!("{PROBE}.provider"),
            inside_document.clone(),
            data.into(),
        ))
    };
    let error = resolve("inside").expect_err("it may not write the file");
    assert_eq!(error.code, "permissions.not-granted", "{error:?}");
    probe.grant(writes_project());
    assert_eq!(
        resolve("inside").unwrap().len(),
        1,
        "its own edits of a file it may write"
    );
    let error = resolve("outside").expect_err("an edit of a file outside");
    assert_eq!(error.code, "permissions.not-granted", "{error:?}");
}

/// PL-15, UI-1 (docs/decisions/0216): a link brings the browser over what a person does, so a plugin that may open it
/// opens it only while they wait for the plugin, as a dialog; a host it may not name is refused for that first.
#[test]
fn s7_pl15_a_link_is_opened_only_while_a_person_waits() {
    let host = new_host();
    let probe = Probe::new(&host);
    probe.grant(Permissions {
        network: vec!["example.com".into()],
        ..nothing()
    });
    let link = "system.open-url|https://example.com/x";
    let opened = || {
        let log = probe.test.take_log();
        log.iter()
            .filter(|line| line.starts_with("open-url"))
            .count()
    };
    let alone = |question: &str| text(&probe.plugin, question).unwrap();
    assert_eq!(alone(link), "error:dialogs.not-asked");
    assert_eq!(
        alone("system.open-url|https://other.com/"),
        "error:permissions.not-granted"
    );
    assert_eq!(opened(), 0);
    assert_eq!(probe.call(link), "ok:null");
    assert_eq!(opened(), 1);
}

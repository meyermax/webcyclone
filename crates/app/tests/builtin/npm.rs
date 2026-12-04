//! The built-in plugin `npm` with the core and the services of `core::testing` (RUN-2, SEC-2, AR-1, AR-4;
//! docs/decisions/0060): the packages of a project in memory, the managers of the lock files, the runs through
//! the real service `terminals` with a provider of the test, the events of the project, the limits.
//!
//! On the executor of GPUI: its order of tasks is random, so the scenarios run with several seeds.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use gpui_kit::TestAppContext;
use webcyclone_builtin_npm::{
    ELEMENT, EMPTY, MAX_DEPTH, MAX_PACKAGES, MORE, NO_TERMINAL, REFRESH, RUN, SOURCE, STOP,
    UNTRUSTED, WINDOW, script_id,
};
use webcyclone_core::{
    SearchUpdate, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        commands::Argument,
        errors::ApiError,
        manifest::{Manifest, StringResource},
        processes::ProcessCommand,
        project::{ChangeKind, FileChange, ProjectEvent},
        search::{SearchKind, SearchOptions, SearchTarget},
        terminal_handler::TerminalHandler,
        terminals::{TerminalProvider, Terminals as _},
        texts::{Label, Message},
        tool_windows::{ToolWindowEvent, TreeNode},
        values::Value,
    },
    testing::TestHost,
};

use crate::{gpui_runtime::GpuiRuntime, support::result};

/// What the provider of the terminal of the test was asked to run: the number, the title, the command.
type Runs = Arc<Mutex<Vec<(u32, String, ProcessCommand)>>>;

const PROVIDER: &str = "term.terminal";

/// The provider of the terminal: writes the runs down; the test ends them.
fn terminal(runs: Runs) -> impl FnOnce(Host) -> Plugin {
    struct Term(Runs);

    impl TerminalHandler for Term {
        fn run(
            &self,
            _provider: String,
            run: u32,
            title: String,
            command: ProcessCommand,
        ) -> BoxFuture<'_, Result<(), ApiError>> {
            self.0.lock().unwrap().push((run, title, command));
            Box::pin(std::future::ready(Ok(())))
        }

        fn stop(&self, _provider: String, run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
            self.0
                .lock()
                .unwrap()
                .push((run, "stop".into(), ProcessCommand::new("", [""; 0])));
            Box::pin(std::future::ready(Ok(())))
        }
    }

    move |_| Plugin {
        manifest: Manifest {
            id: "term".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                TerminalProvider {
                    id: PROVIDER.into(),
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Term\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            terminal_handler: Some(Arc::new(Term(runs))),
            ..Handlers::default()
        },
    }
}

struct Npm {
    host: TestHost,
    runs: Runs,
}

impl Npm {
    /// A trusted project with these files, the terminal and the plugin.
    fn new(files: &[(&str, &str)], cx: &mut TestAppContext) -> Self {
        Self::with(files, true, true, cx)
    }

    fn with(
        files: &[(&str, &str)],
        trusted: bool,
        terminal_too: bool,
        cx: &mut TestAppContext,
    ) -> Self {
        let host = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
        for (path, text) in files {
            host.documents.add_file(path, text);
        }
        host.trust.set(trusted);
        let runs = Runs::default();
        if terminal_too {
            let provider = terminal(runs.clone())(host.host());
            host.registry
                .register(provider, TrustLevel::BuiltIn)
                .unwrap();
        }
        let plugin = webcyclone_builtin_npm::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        cx.run_until_parked();
        Self { host, runs }
    }

    fn nodes(&self, parent: Option<&str>, cx: &mut TestAppContext) -> Vec<TreeNode> {
        let call = self.host.calls.tree_children(WINDOW, parent).unwrap();
        result(call, cx).unwrap()
    }

    /// The top level: `label [detail]`, ` busy` when it is.
    fn top(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.nodes(None, cx).iter().map(shown).collect()
    }

    fn scripts(&self, package: &str, cx: &mut TestAppContext) -> Vec<String> {
        self.nodes(Some(package), cx).iter().map(shown).collect()
    }

    fn command(
        &self,
        command: &str,
        element: Option<&str>,
        cx: &mut TestAppContext,
    ) -> Result<(), ApiError> {
        let args = element.map(|element| Argument::new(ELEMENT, element));
        let call = self
            .host
            .calls
            .run_command(command, args.into_iter().collect());
        let done = result(call.unwrap(), cx);
        cx.run_until_parked();
        done
    }

    fn run(&self, package: &str, script: &str, cx: &mut TestAppContext) -> Result<(), ApiError> {
        self.command(RUN, Some(&script_id(package, script)), cx)
    }

    /// What the terminal was asked: the title, the program and its words, the directory.
    fn asked(&self) -> Vec<(String, String, Option<String>)> {
        let runs = std::mem::take(&mut *self.runs.lock().unwrap());
        let runs = runs.into_iter().map(|(_, title, command)| {
            let words = std::iter::once(command.program).chain(command.arguments);
            (
                title,
                words.collect::<Vec<_>>().join(" "),
                command.directory,
            )
        });
        runs.collect()
    }

    /// The program of a run ends with a code, as the provider says.
    fn end(&self, run: u32, code: Option<i32>, cx: &mut TestAppContext) {
        self.host
            .terminals
            .ended(PROVIDER.into(), run, code)
            .unwrap();
        cx.run_until_parked();
    }

    fn changed(&self, changes: &[(&str, ChangeKind)], cx: &mut TestAppContext) {
        let changes = changes.iter().map(|&(path, kind)| FileChange {
            path: path.into(),
            kind,
        });
        self.host
            .calls
            .project_event(ProjectEvent::FilesChanged(changes.collect()));
        cx.run_until_parked();
    }

    fn notifications(&self) -> Vec<String> {
        let shown = self.host.services.notifications.shown("en").into_iter();
        shown
            .map(|shown| format!("{}: {}", shown.id, shown.text))
            .collect()
    }

    fn stats(&self) -> (u64, Option<ApiError>) {
        let stats = self.host.registry.stats("npm").unwrap();
        (stats.errors, stats.last_error)
    }
}

fn shown(node: &TreeNode) -> String {
    let busy = if node.busy { " busy" } else { "" };
    let label = match &node.label {
        Label::Data(data) => data.clone(),
        Label::Message(message) => format!("<{}>", message.key),
    };
    format!(
        "{label} [{}]{busy}",
        node.detail.clone().unwrap_or_default()
    )
}

fn package(name: &str, scripts: &[(&str, &str)]) -> String {
    let scripts: Vec<String> = scripts
        .iter()
        .map(|(name, command)| format!("{name:?}: {command:?}"))
        .collect();
    format!(
        "{{\"name\": {name:?}, \"scripts\": {{{}}}}}",
        scripts.join(", ")
    )
}

/// RUN-2: the packages of the root, of nested directories and of a workspace, the root first; down to
/// `MAX_DEPTH` directories; nothing of `node_modules`, of `.git` and of what a `.gitignore` leaves out, a
/// deeper one taking a directory back.
#[gpui_kit::test(iterations = 3)]
fn run2_nested_packages_and_workspaces_are_found_but_not_the_ones_left_out(
    cx: &mut TestAppContext,
) {
    let deep = "a/b/c/d/e/f/g/h";
    assert_eq!(deep.split('/').count(), MAX_DEPTH);
    let root = package("shop", &[("build", "tsc -b")]);
    let web = package("@shop/web", &[("dev", "vite")]);
    let other = package("x", &[("x", "x")]);
    let files = [
        ("package.json", root.as_str()),
        ("pnpm-workspace.yaml", "packages:\n  - 'packages/*'\n"),
        ("packages/web/package.json", web.as_str()),
        ("tools/gen/package.json", other.as_str()),
        ("node_modules/x/package.json", other.as_str()),
        ("packages/web/node_modules/y/package.json", other.as_str()),
        (".git/x/package.json", other.as_str()),
        (".gitignore", "dist/\n/tools/*\n"),
        ("dist/package.json", other.as_str()),
        ("tools/.gitignore", "!gen\n"),
        ("e2e/dist/package.json", other.as_str()),
        ("e2e/.gitignore", "!dist/\n"),
        (&format!("{deep}/package.json"), other.as_str()),
        (&format!("{deep}/i/package.json"), other.as_str()),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (*path, *text)).collect();
    let npm = Npm::new(&files, cx);
    assert_eq!(
        npm.top(cx),
        [
            "shop [package.json]".to_owned(),
            format!("x [{deep}/package.json]"),
            "x [e2e/dist/package.json]".to_owned(),
            "@shop/web [packages/web/package.json]".to_owned(),
            // `/tools/*` leaves it out, the `.gitignore` of `tools` takes it back, as in git.
            "x [tools/gen/package.json]".to_owned(),
        ]
    );
    assert_eq!(npm.scripts("package.json", cx), ["build [tsc -b]"]);
    assert_eq!(npm.stats(), (0, None));
}

/// RUN-2: a broken `package.json` is a package that says what is wrong, the others work; a package without
/// scripts has no children; without packages the window says so.
#[gpui_kit::test]
fn run2_a_broken_package_and_one_without_scripts_and_none_at_all(cx: &mut TestAppContext) {
    let npm = Npm::new(
        &[
            (
                "package.json",
                "{\"name\": \"root\", \"scripts\": {\"a\": \"b\"},}",
            ),
            ("bare/package.json", "{\"name\": \"bare\"}"),
            ("ok/package.json", &package("ok", &[("t", "vitest")])),
        ],
        cx,
    );
    let nodes = npm.nodes(None, cx);
    let shown: Vec<_> = nodes.iter().map(shown).collect();
    // The root without a name has the name of the directory of the project.
    assert_eq!(
        shown,
        [
            "project [package.json — Not JSON: “}” at line 1, column 40]",
            "bare [bare/package.json]",
            "ok [ok/package.json]",
        ]
    );
    let expandable: Vec<bool> = nodes.iter().map(|node| node.expandable).collect();
    assert_eq!(expandable, [false, false, true]);

    let empty = Npm::new(&[("src/main.ts", "")], cx);
    let nodes = empty.nodes(None, cx);
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].id, EMPTY);
    // A text of the resources of the plugin, in the language of the interface (question 31 of 0050).
    assert_eq!(nodes[0].label, Label::Message(Message::new("tree.empty")));
    assert_eq!(
        empty
            .host
            .registry
            .message("npm", &Message::new("tree.empty"), "en"),
        "No package.json in the project"
    );
}

/// RUN-2: the manager is the one of the lock file of the nearest directory up to the root: pnpm, yarn, bun,
/// otherwise npm; the script runs in the directory of its package, in a tab with its name.
#[gpui_kit::test(iterations = 3)]
fn run2_each_manager_runs_by_its_lock_file(cx: &mut TestAppContext) {
    let build = package("p", &[("build", "x")]);
    let npm = Npm::new(
        &[
            ("package.json", &build),
            ("pnpm/package.json", &build),
            ("pnpm/pnpm-lock.yaml", ""),
            ("yarn/package.json", &build),
            ("yarn/yarn.lock", ""),
            ("bun/package.json", &build),
            ("bun/bun.lockb", ""),
            ("bun-text/package.json", &build),
            ("bun-text/bun.lock", ""),
            ("npm/package.json", &build),
            ("npm/package-lock.json", "{}"),
            ("both/package.json", &build),
            ("both/package-lock.json", "{}"),
            ("both/yarn.lock", ""),
            ("all/package.json", &build),
            ("all/package-lock.json", "{}"),
            ("all/bun.lock", ""),
            ("all/yarn.lock", ""),
            ("all/pnpm-lock.yaml", ""),
            ("yarn-bun/package.json", &build),
            ("yarn-bun/bun.lockb", ""),
            ("yarn-bun/yarn.lock", ""),
            ("bun-npm/package.json", &build),
            ("bun-npm/package-lock.json", "{}"),
            ("bun-npm/bun.lock", ""),
            ("yarn/packages/deep/package.json", &build),
            ("веб сайт/package.json", &build),
        ],
        cx,
    );
    for package in [
        "package.json",
        "pnpm/package.json",
        "yarn/package.json",
        "bun/package.json",
        "bun-text/package.json",
        "npm/package.json",
        "both/package.json",
        "all/package.json",
        "yarn-bun/package.json",
        "bun-npm/package.json",
        "yarn/packages/deep/package.json",
        "веб сайт/package.json",
    ] {
        npm.run(package, "build", cx).unwrap();
    }
    let dir = |path: &str| Some(path.to_owned());
    assert_eq!(
        npm.asked(),
        [
            ("build".into(), "npm run build".into(), None),
            ("build".into(), "pnpm run build".into(), dir("pnpm")),
            ("build".into(), "yarn run build".into(), dir("yarn")),
            ("build".into(), "bun run build".into(), dir("bun")),
            ("build".into(), "bun run build".into(), dir("bun-text")),
            ("build".into(), "npm run build".into(), dir("npm")),
            ("build".into(), "yarn run build".into(), dir("both")),
            // Several in one directory: pnpm, yarn, bun, npm.
            ("build".into(), "pnpm run build".into(), dir("all")),
            ("build".into(), "yarn run build".into(), dir("yarn-bun")),
            ("build".into(), "bun run build".into(), dir("bun-npm")),
            (
                "build".into(),
                "yarn run build".into(),
                dir("yarn/packages/deep")
            ),
            ("build".into(), "npm run build".into(), dir("веб сайт")),
        ]
    );
    // A lock file that comes later: its event is enough.
    npm.host.documents.add_file("pnpm-lock.yaml", "");
    npm.changed(&[("pnpm-lock.yaml", ChangeKind::Created)], cx);
    npm.run("package.json", "build", cx).unwrap();
    // It ran before and has not ended: the first run is stopped too, in any order of the calls.
    let asked = npm.asked();
    let runs: Vec<&str> = asked
        .iter()
        .filter(|(title, _, _)| title != "stop")
        .map(|(_, words, _)| words.as_str())
        .collect();
    assert_eq!(runs, ["pnpm run build"], "{asked:?}");
}

/// RUN-2: the node of a script is busy from its run to its end; Stop asks the terminal to end it; a run of a
/// script that runs ends the first one; Stop on a package ends its scripts.
#[gpui_kit::test(iterations = 5)]
fn run2_a_script_is_busy_until_its_run_ends(cx: &mut TestAppContext) {
    let npm = Npm::new(
        &[(
            "package.json",
            &package("p", &[("dev", "vite"), ("t", "x")]),
        )],
        cx,
    );
    npm.run("package.json", "dev", cx).unwrap();
    assert_eq!(
        npm.scripts("package.json", cx),
        ["dev [vite] busy", "t [x]"]
    );
    assert_eq!(npm.top(cx), ["p [package.json] busy"]);
    assert!(npm.host.take_log().contains(&format!("refresh {WINDOW}")));
    let first = npm.runs.lock().unwrap()[0].0;

    // Its end, with a code.
    npm.end(first, Some(0), cx);
    assert_eq!(npm.scripts("package.json", cx), ["dev [vite]", "t [x]"]);

    // Stop.
    npm.run("package.json", "dev", cx).unwrap();
    let second = npm.runs.lock().unwrap().last().unwrap().0;
    npm.command(STOP, Some(&script_id("package.json", "dev")), cx)
        .unwrap();
    assert_eq!(npm.runs.lock().unwrap().last().unwrap().1, "stop");
    npm.end(second, None, cx);
    assert_eq!(npm.scripts("package.json", cx), ["dev [vite]", "t [x]"]);

    // Again while it runs: the first run ends first.
    npm.asked();
    npm.run("package.json", "t", cx).unwrap();
    npm.run("package.json", "t", cx).unwrap();
    let mut asked: Vec<String> = npm.asked().into_iter().map(|(title, _, _)| title).collect();
    asked.sort();
    assert_eq!(asked, ["stop", "t", "t"]);
    assert_eq!(
        npm.scripts("package.json", cx),
        ["dev [vite]", "t [x] busy"]
    );

    // Stop on the package: its scripts.
    npm.command(STOP, Some("package.json"), cx).unwrap();
    assert_eq!(npm.asked()[0].0, "stop");
    // Nothing to stop, nothing selected: nothing happens.
    npm.command(STOP, Some(&script_id("package.json", "dev")), cx)
        .unwrap();
    npm.command(STOP, None, cx).unwrap();
    assert!(npm.asked().is_empty());
    assert_eq!(npm.stats(), (0, None));
}

/// RUN-2: Run without a script says so; Enter on a script runs it, on a package does nothing.
#[gpui_kit::test]
fn run2_only_a_script_runs(cx: &mut TestAppContext) {
    let npm = Npm::new(&[("package.json", &package("p", &[("dev", "vite")]))], cx);
    for element in [
        None,
        Some("package.json"),
        Some(EMPTY),
        Some("package.json::gone"),
    ] {
        let error = npm.command(RUN, element, cx).unwrap_err();
        assert_eq!(error.code, "npm.no-script", "{element:?}");
    }
    let event = |id: &str| ToolWindowEvent::Activated(id.into());
    for id in ["package.json", &script_id("package.json", "dev")] {
        let call = npm.host.calls.tool_window_event(WINDOW, event(id)).unwrap();
        result(call, cx).unwrap();
        cx.run_until_parked();
    }
    assert_eq!(npm.asked(), [("dev".into(), "npm run dev".into(), None)]);
}

/// SEC-2: in a project that is not trusted the scripts are there and none runs: the terminal is not asked,
/// the notification says why and offers to trust. AR-1: without a terminal the notification says so.
#[gpui_kit::test]
fn sec2_ar1_a_script_runs_only_in_a_trusted_project_with_a_terminal(cx: &mut TestAppContext) {
    let files = [("package.json", package("p", &[("dev", "vite")]))];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    let untrusted = Npm::with(&files, false, true, cx);
    assert_eq!(untrusted.scripts("package.json", cx), ["dev [vite]"]);
    untrusted.run("package.json", "dev", cx).unwrap();
    assert!(untrusted.asked().is_empty(), "the terminal is not asked");
    let shown = untrusted.notifications();
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].starts_with(&format!("{UNTRUSTED}: dev did not run")),
        "{shown:?}"
    );
    let actions = untrusted.host.services.notifications.shown("en")[0]
        .actions
        .clone();
    assert_eq!(actions.len(), 1);
    assert_eq!(
        (actions[0].title.as_str(), actions[0].command.as_str()),
        ("Trust Project…", "app.trust-project")
    );
    untrusted.host.trust.set(true);
    untrusted.run("package.json", "dev", cx).unwrap();
    assert_eq!(untrusted.asked().len(), 1, "trusted now");
    // The trust goes while it runs: a run again is refused, and the one that runs goes on.
    untrusted.host.trust.set(false);
    untrusted.run("package.json", "dev", cx).unwrap();
    assert_eq!(untrusted.asked(), [], "neither a stop nor a run");
    assert_eq!(untrusted.scripts("package.json", cx), ["dev [vite] busy"]);

    let without = Npm::with(&files, true, false, cx);
    without.run("package.json", "dev", cx).unwrap();
    let shown = without.notifications();
    assert!(
        shown[0].starts_with(&format!("{NO_TERMINAL}: dev did not run")),
        "{shown:?}"
    );
}

/// RUN-2: the events of the project change the packages: a `package.json` that changes, comes, goes, a
/// directory with packages that comes and goes, a `.gitignore`; without polling, and nothing of
/// `node_modules` is read.
#[gpui_kit::test(iterations = 5)]
fn run2_the_events_of_the_project_keep_the_packages(cx: &mut TestAppContext) {
    let npm = Npm::new(&[("package.json", &package("p", &[("a", "1")]))], cx);
    npm.host.take_log();
    npm.host
        .documents
        .add_file("package.json", &package("p", &[("a", "1"), ("b", "2")]));
    npm.changed(&[("package.json", ChangeKind::Changed)], cx);
    assert_eq!(npm.scripts("package.json", cx), ["a [1]", "b [2]"]);
    assert!(npm.host.take_log().contains(&format!("refresh {WINDOW}")));

    npm.host
        .documents
        .add_file("apps/web/package.json", &package("web", &[("dev", "vite")]));
    npm.host
        .documents
        .add_file("apps/api/package.json", &package("api", &[]));
    npm.changed(&[("apps", ChangeKind::Created)], cx);
    assert_eq!(
        npm.top(cx),
        [
            "p [package.json]",
            "api [apps/api/package.json]",
            "web [apps/web/package.json]"
        ]
    );

    npm.host.documents.delete_file("apps/api/package.json");
    npm.changed(&[("apps/api/package.json", ChangeKind::Deleted)], cx);
    assert_eq!(
        npm.top(cx),
        ["p [package.json]", "web [apps/web/package.json]"]
    );

    npm.host.documents.add_file(".gitignore", "apps/\n");
    npm.changed(&[(".gitignore", ChangeKind::Created)], cx);
    assert_eq!(npm.top(cx), ["p [package.json]"]);

    npm.host
        .documents
        .add_file("node_modules/z/package.json", &package("z", &[("z", "z")]));
    npm.changed(&[("node_modules/z/package.json", ChangeKind::Created)], cx);
    assert_eq!(npm.top(cx), ["p [package.json]"]);

    npm.host.documents.delete_file("apps/web/package.json");
    npm.changed(&[("apps", ChangeKind::Deleted)], cx);
    npm.host
        .calls
        .project_event(ProjectEvent::Rescan(Vec::new()));
    cx.run_until_parked();
    assert_eq!(npm.top(cx), ["p [package.json]"]);
    assert_eq!(npm.stats(), (0, None));
}

/// RUN-2: Search Everywhere finds a script by its name and the one of its package, the best first; the result
/// runs it.
#[gpui_kit::test(iterations = 3)]
fn run2_the_search_finds_the_scripts(cx: &mut TestAppContext) {
    let npm = Npm::new(
        &[
            (
                "package.json",
                &package("shop", &[("build", "tsc"), ("prebuild", "rm")]),
            ),
            (
                "web/package.json",
                &package("web", &[("build", "vite build"), ("dev", "vite")]),
            ),
        ],
        cx,
    );
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let find = |text: &str, cx: &mut TestAppContext| {
        let search = &npm.host.services.search;
        let mut run = search
            .start(SearchKind::Actions, text, 100, &options)
            .unwrap();
        cx.run_until_parked();
        let mut found = Vec::new();
        while let Some(update) = run.try_next() {
            if let SearchUpdate::Results { source, results } = update {
                assert_eq!(source, SOURCE);
                found.extend(results);
            }
        }
        found
    };
    let found = find("build", cx);
    let labels: Vec<_> = found
        .iter()
        .map(|result| {
            format!(
                "{} [{}]",
                result.label,
                result.detail.clone().unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        labels[..2].iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([&"build [shop]".to_owned(), &"build [web — web]".to_owned()])
    );
    assert_eq!(labels[2], "prebuild [shop]");
    let web = find("web build", cx);
    assert_eq!(web.len(), 1);
    let SearchTarget::Command(target) = &web[0].target else {
        panic!("a command: {:?}", web[0].target);
    };
    assert_eq!(target.command, RUN);
    assert_eq!(
        target.arguments,
        [Argument::new(
            ELEMENT,
            Value::Text("web/package.json::build".into())
        )]
    );
    let call = npm
        .host
        .calls
        .run_command(&target.command, target.arguments.clone())
        .unwrap();
    result(call, cx).unwrap();
    assert_eq!(
        npm.asked(),
        [("build".into(), "npm run build".into(), Some("web".into()))]
    );
}

/// AR-4, RUN-2: thousands of packages: the walk is done in the background; the window gets the top level and
/// a package its scripts, the search its results, from memory; more than [`MAX_PACKAGES`] are cut, the nearer
/// first, and the window says so. Reload Scripts reads them again.
#[gpui_kit::test]
fn ar4_run2_thousands_of_packages(cx: &mut TestAppContext) {
    let count = MAX_PACKAGES + 10;
    let texts: Vec<(String, String)> = (0..count)
        .map(|index| {
            let path = format!("packages/p{index:05}/package.json");
            (
                path,
                package(
                    &format!("p{index}"),
                    &[("build", "tsc"), ("test", "vitest")],
                ),
            )
        })
        .collect();
    let mut files: Vec<(&str, &str)> = texts
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    files.push(("package.json", "{\"name\": \"root\"}"));
    let npm = Npm::new(&files, cx);
    let top = npm.nodes(None, cx);
    assert_eq!(top.len(), MAX_PACKAGES + 1, "the packages and the note");
    assert_eq!(top[0].id, "package.json");
    assert_eq!(top.last().unwrap().id, MORE);
    let more = Message::new("tree.more").with("limit", MAX_PACKAGES.to_string());
    assert_eq!(top.last().unwrap().label, Label::Message(more.clone()));
    assert_eq!(
        npm.host.registry.message("npm", &more, "en"),
        format!("Only the first {MAX_PACKAGES} packages are shown")
    );
    assert!(
        top.iter().all(|node| !node.expanded),
        "collapsed: the core asks for no children"
    );
    assert_eq!(
        npm.scripts("packages/p00001/package.json", cx),
        ["build [tsc]", "test [vitest]"]
    );
    npm.command(REFRESH, None, cx).unwrap();
    assert_eq!(npm.nodes(None, cx).len(), MAX_PACKAGES + 1);
    assert_eq!(npm.stats(), (0, None));
}

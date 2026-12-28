//! The built-in plugin `plugins` on the data of a service of its own (PL-18, PL-19, PL-21, docs/decisions/0081): the
//! rows of the window Plugins and their order, the details of a plugin, the actions and what they ask the service,
//! the lists of Find Action. The application with real plugins is `crates/app/tests/application/plugins_window.rs`.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use webcyclone_builtin_plugins::{Action, DETAILS, LIST, PLUGIN, TOGGLE, plugin};
use webcyclone_core::{
    Runtime, TrustLevel,
    api::{
        BoxFuture, Host,
        commands::Argument,
        errors::{ApiError, SourcePlace},
        plugins::{
            ConsoleEntry, ConsoleLevel, PermissionLine, PluginAccount, PluginOrigin, PluginState,
            PluginSummary, Plugins, PortState,
        },
        processes::ProcessCommand,
        text::Position,
        texts::Label,
        tool_windows::{TableCell, TablePage, TableSort, ToolWindowEvent, TreeNode},
    },
    testing::{TestHost, ThreadRuntime, eventually, wait},
};

/// What the service gives and what it was asked.
#[derive(Clone, Default)]
struct Service(Arc<Mutex<Given>>);

#[derive(Default)]
struct Given {
    plugins: Vec<PluginSummary>,
    console: Vec<ConsoleEntry>,
    mark: u64,
    waiting: Vec<async_channel::Sender<()>>,
    asked: Vec<String>,
}

impl Service {
    fn set(&self, plugins: Vec<PluginSummary>) {
        let mut given = self.0.lock().unwrap();
        given.plugins = plugins;
        given.mark += 1;
        for waiting in std::mem::take(&mut given.waiting) {
            let _ = waiting.try_send(());
        }
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().asked)
    }

    fn ask(&self, what: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().asked.push(what);
        Box::pin(std::future::ready(Ok(())))
    }
}

impl Plugins for Service {
    fn all(&self) -> Result<Vec<PluginSummary>, ApiError> {
        Ok(self.0.lock().unwrap().plugins.clone())
    }

    fn console(&self, plugin: String, count: u32) -> Result<Vec<ConsoleEntry>, ApiError> {
        let mut given = self.0.lock().unwrap();
        given.asked.push(format!("console {plugin} {count}"));
        Ok(given.console.clone())
    }

    fn changed(&self, after: u64) -> BoxFuture<'_, Result<u64, ApiError>> {
        Box::pin(async move {
            loop {
                let waiting = {
                    let mut given = self.0.lock().unwrap();
                    if given.mark > after {
                        return Ok(given.mark);
                    }
                    let (sender, receiver) = async_channel::bounded(1);
                    given.waiting.push(sender);
                    receiver
                };
                let _ = waiting.recv().await;
            }
        })
    }

    fn reload(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.ask(format!("reload {plugin}"))
    }

    fn set_enabled(&self, plugin: String, enabled: bool) -> BoxFuture<'_, Result<(), ApiError>> {
        self.ask(format!("set-enabled {plugin} {enabled}"))
    }

    fn freeze(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.ask(format!("freeze {plugin}"))
    }

    fn unfreeze(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.ask(format!("unfreeze {plugin}"))
    }

    fn show_folder(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.ask(format!("show-folder {plugin}"))
    }

    fn start_recording(&self, plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.ask(format!("start-recording {plugin}")).await?;
            Ok("2026-12-06-102000".to_owned())
        })
    }

    fn stop_recording(&self, plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.ask(format!("stop-recording {plugin}")).await?;
            Ok(format!(
                "/config/plugins/{plugin}/recordings/2026-12-06-102000.json"
            ))
        })
    }

    fn agent_session(
        &self,
        agent: String,
        program: String,
        arguments: Vec<String>,
    ) -> BoxFuture<'_, Result<ProcessCommand, ApiError>> {
        Box::pin(async move {
            self.ask(format!("agent-session {agent}")).await?;
            Ok(ProcessCommand::new(program, arguments))
        })
    }
}

fn account(calls: u64) -> PluginAccount {
    PluginAccount {
        calls,
        errors: 0,
        total_microseconds: calls * 1_500,
        worst_microseconds: calls * 100,
        memory_bytes: None,
        reloads: 0,
        last_error: None,
        code_microseconds: None,
        busiest_code_microseconds: None,
    }
}

fn third_party(id: &str, state: PluginState) -> PluginSummary {
    PluginSummary {
        id: id.into(),
        name: format!("Name of {id}"),
        author: None,
        version: Some("1.0.0".into()),
        origin: PluginOrigin::Global,
        state,
        frozen: false,
        draft_differs: false,
        folder: Some(format!("/user/plugins/{id}")),
        owner: None,
        problems: Vec::new(),
        permissions: Vec::new(),
        asking: false,
        account: account(0),
        recording: None,
        port: PortState::None,
    }
}

fn built_in(id: &str) -> PluginSummary {
    PluginSummary {
        origin: PluginOrigin::BuiltIn,
        folder: None,
        version: Some("0.1.0".into()),
        ..third_party(id, PluginState::Running)
    }
}

/// An error of the code of a plugin, at line 3, character 5 of `src/main.ts`.
fn thrown() -> ApiError {
    ApiError::new(
        "plugin.exception",
        "plugin acme.broken",
        "it threw",
        "a handler that returns",
        "correct the handler",
    )
    .at(SourcePlace::new(
        "src/main.ts",
        Position {
            line: 2,
            character: 4,
        },
    ))
}

/// One plugin of every state, a frozen one and one that asks, a client of a language server made for one.
fn every_state() -> Vec<PluginSummary> {
    let mut frozen = third_party("acme.frozen", PluginState::Running);
    frozen.frozen = true;
    frozen.draft_differs = true;
    frozen.account = account(7);
    let mut asking = third_party("acme.asking", PluginState::WaitsForPermissions);
    asking.asking = true;
    asking.permissions = vec![PermissionLine {
        text: "Read the files of the project".into(),
        granted: false,
        new: true,
        dangerous: false,
    }];
    let mut granted = third_party("acme.granted", PluginState::Sleeping);
    granted.permissions = vec![PermissionLine {
        text: "Run sh, which runs any code it is given, with your rights".into(),
        granted: true,
        new: false,
        dangerous: true,
    }];
    let mut client = built_in("lsp-acme-frozen-server");
    client.owner = Some("acme.frozen".into());
    client.name = "Frozen Server".into();
    client.account = PluginAccount {
        errors: 1,
        ..account(3)
    };
    let mut project = third_party("acme.local", PluginState::UntrustedProject);
    project.origin = PluginOrigin::Project;
    project.version = None;
    project.name = "acme.local".into();
    vec![
        built_in("project-tree"),
        built_in("plugins"),
        client,
        third_party("acme.found", PluginState::Found),
        granted,
        frozen,
        asking,
        third_party("acme.broken", PluginState::Failed(thrown())),
        third_party("acme.off", PluginState::Disabled),
        third_party("acme.safe", PluginState::SafeMode),
        project,
    ]
}

/// The core with the plugin, which gets `service`.
struct World {
    test: TestHost,
    service: Service,
}

impl World {
    fn new(plugins: Vec<PluginSummary>) -> Self {
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::new(runtime);
        let service = Service::default();
        service.set(plugins);
        let host = Host {
            plugins: Arc::new(service.clone()),
            ..test.host()
        };
        let made = plugin(test.registry.host_of(&host, "plugins"));
        test.registry
            .register(made, TrustLevel::BuiltIn)
            .unwrap_or_else(|error| panic!("{error}"));
        // The rows are shown once at the start.
        eventually(|| {
            let log = test.log.lock().unwrap();
            log.contains(&"refresh plugins.list".to_owned())
        });
        test.take_log();
        Self { test, service }
    }

    fn page(&self, sort: Option<TableSort>) -> TablePage {
        let call = self.test.calls.table_rows(LIST, sort, 0, 100).unwrap();
        wait(call).unwrap()
    }

    /// The rows as `<id>: <cell> | <cell> …`, labels and numbers as text, icons by what they say.
    fn rows(&self, sort: Option<TableSort>) -> Vec<String> {
        let page = self.page(sort);
        page.rows
            .iter()
            .map(|row| {
                let cells: Vec<String> = row.cells.iter().map(cell).collect();
                format!("{}: {}", row.id, cells.join(" | "))
            })
            .collect()
    }

    fn ids(&self, sort: Option<TableSort>) -> Vec<String> {
        self.page(sort).rows.into_iter().map(|row| row.id).collect()
    }

    fn event(&self, window: &str, event: ToolWindowEvent) {
        wait(self.test.calls.tool_window_event(window, event).unwrap()).unwrap();
    }

    fn details(&self, parent: Option<&str>) -> Vec<TreeNode> {
        let call = self.test.calls.tree_children(DETAILS, parent).unwrap();
        wait(call).unwrap()
    }

    fn run(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        wait(self.test.calls.run_command(command, args)?)
    }

    /// The button of a question of the core: the one way to run the answer of a confirmation (docs/decisions/0084).
    fn confirmed(&self, confirmation: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        wait(self.test.calls.run_confirmed(confirmation, args)?)
    }

    fn notifications(&self) -> Vec<String> {
        let shown = self.test.services.notifications.shown("en").into_iter();
        shown.map(|shown| shown.text).collect()
    }
}

fn cell(cell: &TableCell) -> String {
    match cell {
        TableCell::Label(Label::Data(text)) => text.clone(),
        TableCell::Label(Label::Message(message)) => format!("<{}>", message.key),
        TableCell::Number(number) => number.to_string(),
        TableCell::Check(checked) => checked.to_string(),
        TableCell::Icon(icon) => match &icon.label {
            Label::Data(text) => format!("[{:?}: {text}]", icon.icon),
            Label::Message(message) => format!("[{:?}: <{}>]", icon.icon, message.key),
        },
    }
}

fn label(node: &TreeNode) -> String {
    match &node.label {
        Label::Data(text) => text.clone(),
        Label::Message(message) => format!("<{}>", message.key),
    }
}

/// PL-18, PL-19: a row for each plugin, the third-party ones first: the icon and the words of its state, its name,
/// id, version, where it is from, what its code is made of, its account. A client of a language server is not a
/// row: its calls are in the row of its owner.
#[test]
fn pl18_a_row_for_each_plugin_says_its_state_and_its_account() {
    let world = World::new(every_state());
    let rows = world.rows(None);
    assert_eq!(
        rows,
        [
            "acme.asking: [Severity(Warning): Waits for permissions] | Name of acme.asking | acme.asking | 1.0.0 | \
             <origin.global> | [Action(Draft): Draft: runs from its sources, edits reload it] | Waits for permissions \
             | 0 | 0 | 0 | 0 |  | 0",
            "acme.broken: [Severity(Error): Failed: it threw] | Name of acme.broken | acme.broken | 1.0.0 | \
             <origin.global> | [Action(Draft): Draft: runs from its sources, edits reload it] | Failed: it threw | 0 \
             | 0 | 0 | 0 |  | 0",
            "acme.found: [Action(Refresh): Being read] | Name of acme.found | acme.found | 1.0.0 | <origin.global> \
             | [Action(Draft): Draft: runs from its sources, edits reload it] | Being read | 0 | 0 | 0 | 0 |  | 0",
            "acme.frozen: [Action(Run): Running] | Name of acme.frozen | acme.frozen | 1.0.0 | <origin.global> | \
             [Action(Frozen): Frozen: runs from its snapshot; its sources were edited since] | Running | 10 | 1 | \
             15 | 0.7 |  | 0",
            "acme.granted: [Action(Sleeping): Sleeping until the first event that needs it] | Name of acme.granted \
             | acme.granted | 1.0.0 | <origin.global> | [Action(Draft): Draft: runs from its sources, edits reload \
             it] | Sleeping until the first event that needs it | 0 | 0 | 0 | 0 |  | 0",
            "acme.local: [Action(Locked): Not read: the project is not trusted] | acme.local | acme.local |  | \
             <origin.project> |  | Not read: the project is not trusted | 0 | 0 | 0 | 0 |  | 0",
            "acme.off: [Action(Disabled): Turned off] | Name of acme.off | acme.off | 1.0.0 | <origin.global> | \
             [Action(Draft): Draft: runs from its sources, edits reload it] | Turned off | 0 | 0 | 0 | 0 |  | 0",
            "acme.safe: [Severity(Information): Not run: WebCyclone was started with --safe-mode] | Name of \
             acme.safe | acme.safe | 1.0.0 | <origin.global> |  | Not run: WebCyclone was started with \
             --safe-mode | 0 | 0 | 0 | 0 |  | 0",
            "plugins: [Action(Plugin): Running] | Name of plugins | plugins | 0.1.0 | <origin.built-in> | \
             [Action(Plugin): A part of the application] | Running | 0 | 0 | 0 | 0 |  | ",
            "project-tree: [Action(Plugin): Running] | Name of project-tree | project-tree | 0.1.0 | \
             <origin.built-in> | [Action(Plugin): A part of the application] | Running | 0 | 0 | 0 | 0 |  | ",
        ]
    );
}

/// PL-18: a click on the title of a column sorts by it; the same values keep the order of the ids.
#[test]
fn pl18_the_rows_are_sorted_by_the_column() {
    let world = World::new(every_state());
    let sort = |by: &str, descending| {
        Some(TableSort {
            by: by.into(),
            descending,
        })
    };
    assert_eq!(
        world.ids(sort("calls", true))[..2],
        ["acme.frozen", "acme.asking"]
    );
    assert_eq!(
        world.ids(sort("state", false))[..3],
        ["acme.broken", "acme.asking", "acme.frozen"],
        "errors first, then what waits for a person"
    );
    let by_id = world.ids(sort("id", true));
    assert_eq!(by_id.first().map(String::as_str), Some("project-tree"));
    assert_eq!(by_id.last().map(String::as_str), Some("acme.asking"));
    let page = world.test.calls.table_rows(LIST, None, 8, 100).unwrap();
    let page = wait(page).unwrap();
    assert_eq!(
        (page.total, page.first, page.rows.len()),
        (10, 8, 2),
        "a page"
    );
}

/// PL-18: the details of the selected plugin — the error with its place, which Enter opens in the editor, what it
/// asks for in the words of the question, the lines of its console, the servers made for it.
#[test]
fn pl18_the_details_of_a_plugin_lead_to_the_place_of_its_error() {
    let world = World::new(every_state());
    let top: Vec<String> = world.details(None).iter().map(label).collect();
    assert_eq!(top, ["<details.none>"]);

    world.event(LIST, ToolWindowEvent::Selected("acme.broken".into()));
    let nodes = world.details(None);
    let shown: Vec<(String, Option<String>)> = nodes
        .iter()
        .map(|node| (label(node), node.detail.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Name of acme.broken (acme.broken) 1.0.0".into(),
                Some("Global · Failed: it threw".into())
            ),
            (
                "<details.folder>".into(),
                Some("/user/plugins/acme.broken".into())
            ),
            (
                "Last error: it threw".into(),
                Some("plugin.exception · src/main.ts:3:5".into())
            ),
            ("<details.permissions>".into(), None),
            ("<details.console>".into(), None),
            ("<details.account>".into(), None),
        ]
    );
    world.test.take_log();
    let source = "/user/plugins/acme.broken/src/main.ts";
    world.test.documents.add_file(source, "a\nb\n  throw it;\n");
    world.event(
        DETAILS,
        ToolWindowEvent::Activated("acme.broken#error".into()),
    );
    eventually(|| {
        world
            .test
            .log
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("main.ts"))
    });
    assert_eq!(
        world.test.take_log(),
        ["open /user/plugins/acme.broken/src/main.ts 2:4-2:4"],
        "the place of the error, from zero"
    );

    world.event(LIST, ToolWindowEvent::Selected("acme.granted".into()));
    let permissions = world.details(Some("acme.granted#permissions"));
    let permissions: Vec<_> = permissions
        .iter()
        .map(|node| (label(node), node.detail.clone()))
        .collect();
    assert_eq!(
        permissions,
        [(
            "Run sh, which runs any code it is given, with your rights".into(),
            Some("Allowed · Caution".into())
        )]
    );
    world.service.0.lock().unwrap().console = vec![
        ConsoleEntry {
            level: ConsoleLevel::Info,
            text: "started".into(),
        },
        ConsoleEntry {
            level: ConsoleLevel::Error,
            text: "lost".into(),
        },
    ];
    let console: Vec<String> = world
        .details(Some("acme.granted#console"))
        .iter()
        .map(label)
        .collect();
    assert_eq!(console, ["started", "lost"]);
    assert!(
        world
            .service
            .asked()
            .contains(&"console acme.granted 50".to_owned())
    );

    world.event(LIST, ToolWindowEvent::Selected("acme.frozen".into()));
    let servers: Vec<_> = world
        .details(Some("acme.frozen#servers"))
        .iter()
        .map(|node| (label(node), node.detail.clone()))
        .collect();
    assert_eq!(
        servers,
        [("Frozen Server".into(), Some("Calls: 3, errors: 1".into()))]
    );
    // Enter on a row shows the details.
    world.test.take_log();
    world.event(LIST, ToolWindowEvent::Activated("acme.off".into()));
    let log = world.test.take_log();
    assert!(
        log.contains(&"show plugins.details with focus".to_owned()),
        "{log:?}"
    );
}

/// PL-18, PL-21, PL-15: every action asks the service for the plugin of its argument or of the selected row; the
/// ones that cannot be undone ask the person first; each says what it did.
#[test]
fn pl18_each_action_asks_the_service_for_its_plugin() {
    let world = World::new(every_state());
    let plugin = |id: &str| vec![Argument::new(PLUGIN, id)];
    let element = |id: &str| vec![Argument::new("element", id)];
    world
        .run(Action::Reload.command(), plugin("acme.frozen"))
        .unwrap();
    world
        .run(Action::Disable.command(), element("acme.frozen"))
        .unwrap();
    world
        .run(Action::Enable.command(), plugin("acme.off"))
        .unwrap();
    world
        .run(Action::Freeze.command(), plugin("acme.granted"))
        .unwrap();
    world
        .run(Action::ShowFolder.command(), element("acme.granted#folder"))
        .unwrap();
    assert_eq!(
        world.service.asked(),
        [
            "reload acme.frozen",
            "set-enabled acme.frozen false",
            "set-enabled acme.off true",
            "freeze acme.granted",
            "show-folder acme.granted",
        ]
    );
    assert_eq!(
        world.notifications(),
        [
            "Name of acme.frozen is loaded again.",
            "Name of acme.frozen is turned off: none of its code runs until you turn it on.",
            "Name of acme.off is turned on.",
            "Name of acme.granted is frozen: it runs from its snapshot, and edits of its sources do not change it.",
        ]
    );

    world.test.take_log();
    world
        .run(Action::Unfreeze.command(), plugin("acme.frozen"))
        .unwrap();
    world
        .run(Action::RevokePermissions.command(), plugin("acme.granted"))
        .unwrap();
    assert_eq!(
        world.test.take_log(),
        [
            "confirm plugins.confirm-unfreeze name=Name of acme.frozen -> plugins.unfreeze-confirmed \
             plugin=acme.frozen",
            "confirm plugins.confirm-revoke name=Name of acme.granted -> plugins.revoke-confirmed \
             plugin=acme.granted",
        ],
        "asked, not done"
    );
    assert_eq!(world.service.asked(), [""; 0]);
    world
        .confirmed("plugins.confirm-unfreeze", plugin("acme.frozen"))
        .unwrap();
    assert_eq!(world.service.asked(), ["unfreeze acme.frozen"]);
    // The command of the application that only a person runs takes it back, not the service: this core has none.
    let error = world
        .confirmed("plugins.confirm-revoke", plugin("acme.granted"))
        .unwrap_err();
    assert_eq!(error.code, "commands.unknown", "{error}");
    assert!(
        error.place.contains("app.revoke-plugin-permissions")
            || error.message.contains("app.revoke-plugin-permissions"),
        "{error}"
    );
    assert_eq!(world.service.asked(), [""; 0]);

    world.test.take_log();
    world
        .run(Action::ShowLog.command(), plugin("acme.granted"))
        .unwrap();
    assert_eq!(
        world.test.take_log(),
        [
            "refresh plugins.details",
            "select plugins.list acme.granted",
            "show plugins.details with focus",
            "select plugins.details acme.granted#console",
        ]
    );
    world.run(TOGGLE, Vec::new()).unwrap();
    assert_eq!(world.test.take_log(), ["toggle plugins.list"]);
}

/// UI-4: from Find Action, without a plugin, an action shows the plugins it fits — never a built-in one — or says
/// that none does.
#[test]
fn ui4_without_a_plugin_an_action_lists_the_plugins_it_fits() {
    let world = World::new(every_state());
    let fitting = |action: Action| -> Vec<String> {
        world.run(action.command(), Vec::new()).unwrap();
        let log = world.test.take_log();
        assert_eq!(log, [format!("show-list {} - center", action.list())]);
        let items = wait(
            world
                .test
                .calls
                .pick_list_items(action.list(), None)
                .unwrap(),
        )
        .unwrap();
        items
            .into_iter()
            .map(|item| {
                assert_eq!(item.command.command, action.command());
                match item.label {
                    Label::Data(name) => name,
                    Label::Message(message) => message.key,
                }
            })
            .collect()
    };
    assert_eq!(
        fitting(Action::Reload),
        [
            "Name of acme.asking",
            "Name of acme.broken",
            "Name of acme.found",
            "Name of acme.frozen",
            "Name of acme.granted"
        ]
    );
    assert_eq!(fitting(Action::Enable), ["Name of acme.off"]);
    assert_eq!(fitting(Action::Unfreeze), ["Name of acme.frozen"]);
    assert_eq!(
        fitting(Action::Freeze),
        ["Name of acme.granted"],
        "a registered draft"
    );
    assert_eq!(
        fitting(Action::ReviewPermissions),
        ["Name of acme.asking", "Name of acme.granted"]
    );
    assert_eq!(fitting(Action::RevokePermissions), ["Name of acme.granted"]);
    assert_eq!(
        fitting(Action::Port),
        ["Name of acme.frozen", "Name of acme.granted"],
        "a frozen plugin and a draft that may be frozen, never one that failed, is off or waits"
    );

    // A path of another window is not a plugin.
    let other = World::new(vec![built_in("project-tree")]);
    let args = vec![Argument::new("element", "src/main.ts")];
    for action in Action::ALL {
        other.run(action.command(), args.clone()).unwrap();
    }
    let shown = other.test.services.notifications.shown("en");
    let ids: Vec<String> = shown.iter().map(|shown| shown.id.clone()).collect();
    let expected: Vec<String> = Action::ALL.iter().map(|action| action.nothing()).collect();
    assert_eq!(ids, expected, "one notification for each action");
    assert_eq!(
        shown[0].text,
        "Reload Plugin: no third-party plugin of the project fits."
    );
    assert_eq!(other.service.asked(), [""; 0]);
}

/// AG-12 (docs/decisions/0130): Port to Rust — the button of the window on the selected row, Find Action with the
/// plugin — runs the command of the application that begins the port and starts Claude Code with its task, with the
/// id of the plugin; it asks the service nothing itself. This core has no such command: its refusal names it.
#[test]
fn ag12_port_to_rust_runs_the_command_of_the_application_with_the_plugin() {
    let world = World::new(every_state());
    for args in [
        vec![Argument::new(PLUGIN, "acme.granted")],
        vec![Argument::new("element", "acme.frozen")],
    ] {
        let refused = world.run(Action::Port.command(), args).unwrap_err();
        assert_eq!(refused.code, "commands.unknown", "{refused}");
        assert!(
            refused.place.contains("app.port-plugin")
                || refused.message.contains("app.port-plugin"),
            "{refused}"
        );
    }
    assert_eq!(
        world.service.asked(),
        [""; 0],
        "the application does the port"
    );
    assert_eq!(Action::Port.command(), "plugins.port");
    assert_eq!(Action::Port.list(), "plugins.choose-port");
    let after_freeze = Action::ALL
        .iter()
        .position(|action| *action == Action::Freeze)
        .unwrap();
    assert_eq!(
        Action::ALL[after_freeze + 1],
        Action::Port,
        "the button after Freeze"
    );
}

/// AG-9: Record Plugin Calls and Stop Recording Plugin Calls ask the service; a plugin being recorded says so in its
/// row; Stop without a plugin — the button of the notification of the window — stops the one being recorded, and
/// lists them when there are more.
#[test]
fn ag9_the_window_records_a_plugin_and_stops_it() {
    let plugin = |id: &str| vec![Argument::new(PLUGIN, id)];
    let mut plugins = every_state();
    let world = World::new(plugins.clone());
    world
        .run(Action::Record.command(), plugin("acme.granted"))
        .unwrap();
    assert_eq!(world.service.asked(), ["start-recording acme.granted"]);
    world.run(Action::Record.command(), Vec::new()).unwrap();
    let listed = world.test.take_log();
    assert_eq!(
        listed,
        [format!("show-list {} - center", Action::Record.list())]
    );
    let items = wait(
        world
            .test
            .calls
            .pick_list_items(Action::Record.list(), None)
            .unwrap(),
    )
    .unwrap();
    let names: Vec<String> = items
        .into_iter()
        .map(|item| match item.label {
            Label::Data(name) => name,
            Label::Message(message) => message.key,
        })
        .collect();
    assert_eq!(
        names,
        ["Name of acme.frozen", "Name of acme.granted"],
        "running and sleeping ones"
    );

    for summary in &mut plugins {
        if summary.id == "acme.frozen" {
            summary.recording = Some("count-words".into());
        }
    }
    let world = World::new(plugins.clone());
    let row = world
        .rows(None)
        .into_iter()
        .find(|row| row.starts_with("acme.frozen:"))
        .unwrap();
    assert!(
        row.contains("| Running; its calls are being recorded as count-words |"),
        "{row}"
    );
    world
        .run(Action::StopRecording.command(), Vec::new())
        .unwrap();
    assert_eq!(
        world.service.asked(),
        ["stop-recording acme.frozen"],
        "the one being recorded"
    );
    let error_free = world.test.take_log();
    assert!(error_free.is_empty(), "no list for one: {error_free:?}");

    for summary in &mut plugins {
        if summary.id == "acme.granted" {
            summary.recording = Some("another".into());
        }
    }
    let world = World::new(plugins);
    world
        .run(Action::StopRecording.command(), Vec::new())
        .unwrap();
    assert_eq!(world.service.asked(), [""; 0]);
    let listed = world.test.take_log();
    assert_eq!(
        listed,
        [format!(
            "show-list {} - center",
            Action::StopRecording.list()
        )]
    );
}

/// PL-18: the window follows the service — a plugin that changes its state shows the rows again; the calls of the
/// window itself do not, or it would never stop.
#[test]
fn pl18_the_rows_are_shown_again_when_a_plugin_changes_and_not_for_their_own_calls() {
    let world = World::new(every_state());
    let refreshes = || {
        world
            .test
            .take_log()
            .into_iter()
            .filter(|line| line == "refresh plugins.list")
            .count()
    };
    let mut plugins = every_state();
    plugins[1].account = account(50);
    world.service.set(plugins.clone());
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(refreshes(), 0, "only its own account changed");
    plugins[8].state = PluginState::Running;
    world.service.set(plugins);
    eventually(|| refreshes() == 1);
    let rows = world.rows(None);
    let off = rows
        .iter()
        .find(|row| row.starts_with("acme.off:"))
        .unwrap();
    assert!(off.contains("[Action(Run): Running]"), "{off}");
}

/// AG-14, AG-16, AG-17 (stage 6, docs/decisions/0125): the window says what became of the version in Rust of each plugin
/// — in its status, in the label of what its code is made of, in a line of its details with the reason of a fall back
/// and its place, which Enter opens — and the time of its own code in its account. A plugin without a port says
/// nothing of it.
#[test]
fn ag14_ag16_ag17_the_window_says_the_port_of_a_plugin_and_why_it_fell_back() {
    let fell = ApiError::new(
        "plugin.trap",
        "plugin acme.fell, command acme.fell.go",
        "panicked at rust/src/lib.rs:33:32: index out of bounds",
        "a call that returns",
        "return an error instead of the panic",
    )
    .at(SourcePlace::new(
        "rust/src/lib.rs",
        Position {
            line: 32,
            character: 31,
        },
    ));
    let frozen = |id: &str, port: PortState| {
        let mut summary = third_party(id, PluginState::Running);
        summary.frozen = true;
        summary.port = port;
        summary
    };
    let mut timed = third_party("acme.timed", PluginState::Running);
    timed.account.code_microseconds = Some(1_250);
    timed.account.busiest_code_microseconds = Some(640);
    let stale = webcyclone_core::ErrorCode::PortStale.error(
        "plugin acme.stale",
        "the snapshot changed",
        "the snapshot it was checked against",
        "port it again",
    );
    let world = World::new(vec![
        frozen("acme.active", PortState::Active),
        frozen("acme.begun", PortState::Project),
        frozen("acme.fell", PortState::FellBack(fell)),
        frozen("acme.none", PortState::None),
        frozen("acme.stale", PortState::Stale(stale)),
        frozen("acme.suggested", PortState::Suggested),
        timed,
    ]);
    let rows = world.rows(None);
    let code_and_status = |id: &str| {
        let row = rows
            .iter()
            .find(|row| row.starts_with(&format!("{id}: ")))
            .unwrap_or_else(|| panic!("{id}: {rows:?}"));
        let cells: Vec<&str> = row.split(" | ").collect();
        (cells[5].to_owned(), cells[6].to_owned())
    };
    assert_eq!(
        code_and_status("acme.active"),
        (
            "[Action(Frozen): Frozen: its version in Rust runs, ported from its snapshot]".into(),
            "Running; its version in Rust runs".into()
        )
    );
    assert_eq!(
        code_and_status("acme.none"),
        (
            "[Action(Frozen): Frozen: runs from its snapshot]".into(),
            "Running".into()
        ),
        "no port, no word of it"
    );
    for (id, status) in [
        (
            "acme.begun",
            "Running; its port to Rust is begun, its TypeScript runs",
        ),
        (
            "acme.fell",
            "Running; its version in Rust failed and its TypeScript runs again: panicked at rust/src/lib.rs:33:32: \
             index out of bounds",
        ),
        (
            "acme.stale",
            "Running; its version in Rust is out of date, its TypeScript runs: the snapshot changed",
        ),
        (
            "acme.suggested",
            "Running; a port to Rust would make it faster",
        ),
    ] {
        assert_eq!(
            code_and_status(id),
            (
                "[Action(Frozen): Frozen: runs from its snapshot]".into(),
                status.to_owned()
            ),
            "{id}"
        );
    }

    world.event(LIST, ToolWindowEvent::Selected("acme.fell".into()));
    let port = world
        .details(None)
        .into_iter()
        .find(|node| node.id == "acme.fell#port")
        .expect("a line of the port");
    assert_eq!(
        (label(&port), port.detail.clone()),
        (
            "Port to Rust: its version in Rust failed and its TypeScript runs again: panicked at \
             rust/src/lib.rs:33:32: index out of bounds"
                .into(),
            Some("plugin.trap · rust/src/lib.rs:33:32".into())
        )
    );
    world.test.take_log();
    world.test.documents.add_file(
        "/user/plugins/acme.fell/rust/src/lib.rs",
        &"line\n".repeat(40),
    );
    world.event(DETAILS, ToolWindowEvent::Activated("acme.fell#port".into()));
    eventually(|| {
        let log = world.test.log.lock().unwrap();
        log.iter().any(|line| line.contains("lib.rs"))
    });
    assert_eq!(
        world.test.take_log(),
        ["open /user/plugins/acme.fell/rust/src/lib.rs 32:31-32:31"],
        "the place of the panic, from zero"
    );

    world.event(LIST, ToolWindowEvent::Selected("acme.none".into()));
    assert!(
        world
            .details(None)
            .iter()
            .all(|node| node.id != "acme.none#port"),
        "no port, no line"
    );

    world.event(LIST, ToolWindowEvent::Selected("acme.timed".into()));
    let account: Vec<String> = world
        .details(Some("acme.timed#account"))
        .iter()
        .map(label)
        .collect();
    assert!(
        account
            .contains(&"Time of its own code: 1.3 ms, without the waits for services".to_owned()),
        "{account:?}"
    );
    // The measure of the threshold of a port (docs/decisions/0128, 0129).
    assert!(
        account.contains(
            &"The busiest ten seconds of its own code: 0.6 ms, what the threshold of a port to Rust compares"
                .to_owned()
        ),
        "{account:?}"
    );
    world.event(LIST, ToolWindowEvent::Selected("acme.none".into()));
    let account: Vec<String> = world
        .details(Some("acme.none#account"))
        .iter()
        .map(label)
        .collect();
    assert!(
        account
            .iter()
            .all(|line| !line.starts_with("Time of its own code")
                && !line.starts_with("The busiest ten seconds")),
        "absent, not 0: {account:?}"
    );
}

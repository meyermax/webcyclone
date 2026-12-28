//! The plugins of the tests of the shell: a built-in one with tool windows on every side, status items and
//! notifications, and a third-party one with a window on the left and at the bottom.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        diagnostics::Severity,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Manifest, StringResource},
        notifications::{Notification, NotificationAction},
        status_bar::{Side, Status, StatusItem, StatusLevel},
        texts::Message,
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    },
};

/// The windows of the plugin `t`: (id, side, open at the start, icon).
pub const WINDOWS: [(&str, Dock, bool, Option<ActionIcon>); 4] = [
    ("t.left", Dock::Left, true, Some(ActionIcon::Project)),
    ("t.left2", Dock::Left, false, None),
    ("t.bottom", Dock::Bottom, false, Some(ActionIcon::Terminal)),
    ("t.right", Dock::Right, true, Some(ActionIcon::Structure)),
];

/// The command each window toggles with.
pub fn toggle(id: &str) -> String {
    format!("{id}.toggle")
}

/// The command of the button of the notification `t.install`, and how many times it ran.
pub const INSTALL: &str = "t.install-packages";
pub static INSTALLS: AtomicUsize = AtomicUsize::new(0);

struct Handler(Host);

impl CommandHandler for Handler {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if command == INSTALL {
                INSTALLS.fetch_add(1, Ordering::SeqCst);
                return Ok(());
            }
            let window = command.trim_end_matches(".toggle").to_owned();
            self.0.tool_windows.toggle(window)
        })
    }
}

/// The content of the windows of `acme.tools`: empty trees. The shell does not draw content; the core asks for it.
struct Empty;

impl webcyclone_core::api::tool_window_handler::ToolWindowHandler for Empty {
    fn tree_children(
        &self,
        _window: String,
        _parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<webcyclone_core::api::tool_windows::TreeNode>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn list_items(
        &self,
        _window: String,
    ) -> BoxFuture<'_, Result<Vec<webcyclone_core::api::tool_windows::ListItem>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn text(&self, _window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async { Ok(String::new()) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move { Err(not_here(&window)) })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move { Err(not_here(&window)) })
    }

    fn event(
        &self,
        _window: String,
        _event: webcyclone_core::api::tool_windows::ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

fn not_here(window: &str) -> ApiError {
    ApiError {
        code: "test.not-here".into(),
        place: format!("tool window {window}"),
        message: "the window is a tree".into(),
        expected: "a tree".into(),
        fix: "nothing".into(),
        source: None,
    }
}

fn command(id: String) -> Command {
    Command {
        id,
        title_key: "command".into(),
        condition: None,
        parameters: Vec::new(),
    }
}

fn window(id: &str, location: Dock, open_at_start: bool, icon: Option<ActionIcon>) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: id.replace('.', "_"),
        location,
        icon: icon.map(Icon::Action),
        toggle_command: toggle(id),
        content: ContentKind::Native(NativeContent { key_context: None }),
        open_at_start,
        actions: Vec::new(),
    }
}

fn text(key: &str) -> Message {
    Message {
        key: key.into(),
        arguments: Vec::new(),
    }
}

/// The built-in plugin `t`.
pub fn plugin(host: Host) -> Plugin {
    let mut contributions = Vec::new();
    for (id, location, open, icon) in WINDOWS {
        contributions.push(command(toggle(id)).into());
        contributions.push(window(id, location, open, icon).into());
    }
    contributions.push(command(INSTALL.into()).into());
    contributions.push(
        StatusItem {
            id: "t.server".into(),
            side: Side::Right,
            order: 40,
            initial: Some(Status {
                text: text("server"),
                tooltip: None,
                level: StatusLevel::Normal,
                command: None,
                icon: None,
            }),
        }
        .into(),
    );
    contributions.push(
        StatusItem {
            id: "t.near".into(),
            side: Side::Right,
            order: 15,
            initial: Some(Status {
                text: text("near"),
                tooltip: None,
                level: StatusLevel::Normal,
                command: Some(toggle("t.bottom")),
                icon: Some(Icon::Action(ActionIcon::Branch)),
            }),
        }
        .into(),
    );
    contributions.push(
        StatusItem {
            id: "t.west".into(),
            side: Side::Left,
            order: 5,
            initial: Some(Status {
                text: text("west"),
                tooltip: None,
                level: StatusLevel::Normal,
                command: None,
                icon: None,
            }),
        }
        .into(),
    );
    contributions.push(
        Notification {
            id: "t.info".into(),
            severity: Severity::Information,
            text_key: "info".into(),
            actions: Vec::new(),
        }
        .into(),
    );
    contributions.push(
        Notification {
            id: "t.install".into(),
            severity: Severity::Warning,
            text_key: "install".into(),
            actions: vec![NotificationAction {
                title_key: "install_button".into(),
                command: INSTALL.into(),
            }],
        }
        .into(),
    );
    let strings = "name = \"Test\"\ncommand = \"Toggle\"\nt_left = \"Left Tree\"\nt_left2 = \"Second\"\n\
                   t_bottom = \"Bottom Text\"\nt_right = \"Right List\"\nserver = \"Server: ready\"\n\
                   near = \"main\"\nwest = \"West\"\ninfo = \"Pushed %{count} commits\"\n\
                   install = \"The packages are not installed\"\ninstall_button = \"Install\"\n";
    let manifest = Manifest {
        id: "t".into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: strings.into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    Plugin {
        manifest,
        handlers: Handlers {
            command_handler: Some(Arc::new(Handler(host))),
            ..Handlers::default()
        },
    }
}

/// The third-party plugin `acme.tools`: a window at the left and one at the bottom.
pub fn acme(host: Host) -> Plugin {
    let windows = [
        ("acme.tools.left", Dock::Left, false, None),
        ("acme.tools.bottom", Dock::Bottom, false, None),
    ];
    let mut contributions = Vec::new();
    for (id, location, open, icon) in windows {
        contributions.push(command(toggle(id)).into());
        // A third-party plugin draws no window itself: its windows are data the core draws.
        let window = ToolWindow {
            content: ContentKind::Tree,
            ..window(id, location, open, icon)
        };
        contributions.push(window.into());
    }
    let manifest = Manifest {
        id: "acme.tools".into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: "name = \"Acme\"\ncommand = \"Toggle\"\nacme_tools_left = \"Acme Left\"\n\
                   acme_tools_bottom = \"Acme Bottom\"\n"
                .into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    Plugin {
        manifest,
        handlers: Handlers {
            command_handler: Some(Arc::new(Handler(host))),
            tool_window_handler: Some(Arc::new(Empty)),
            ..Handlers::default()
        },
    }
}

/// Registers `t`.
pub fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let registered = registry.register_created(
        "t",
        || plugin(registry.host_of(host, "t")),
        TrustLevel::BuiltIn,
    );
    registered.err().into_iter().collect()
}

/// Registers the third-party `acme.tools` first and `t` after it: the stripes put the windows of the built-in plugins
/// first whatever the order of the registry.
pub fn register_with_acme(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let acme = registry.register_created(
        "acme.tools",
        || acme(registry.host_of(host, "acme.tools")),
        TrustLevel::ThirdParty,
    );
    let mut errors: Vec<ApiError> = acme.err().into_iter().collect();
    errors.extend(register(registry, host));
    errors
}

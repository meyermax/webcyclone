//! REL-3, PL-3, PL-18, PL-20 (review B, untested combination): the projects of the last run open again with their
//! plugins — a global one and one of a trusted project — and nothing of the plugins runs before the first event
//! that needs them; what the window Plugins shows after the restart is what was left: a plugin turned off stays off,
//! the others are registered and asleep. A window open at the start that a person closed stays closed from run to run
//! (docs/decisions/0090).

use std::{path::Path, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};

use crate::support::{Project, Run, User};

/// `<folder>/<id>`: a command `<id>.go` whose code shows a notification at the top level and asks for nothing.
fn write_plugin(folder: &Path, id: &str) {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[notification]]\nid = \"{id}.top\"\nseverity = \"information\"\ntext-key = \"top\"\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Restored\"\ngo = \"Go\"\ntop = \"The code of the plugin ran\"\n",
    )
    .unwrap();
    let main = format!(
        "import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\
         notifications.show(\"{id}.top\", []);\n\
         export default {{ commandHandler: {{ run(): void {{}} }} }} satisfies Plugin;\n"
    );
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// The states of the plugins of the project of `root`, by id and origin.
fn states(run: &Run, root: &Path) -> Vec<(String, Origin, PluginState)> {
    let app = run.app(root);
    let mut states: Vec<_> = app
        .plugins
        .statuses()
        .into_iter()
        .map(|status| (status.id, status.origin, status.state))
        .collect();
    states.sort_by(|a, b| a.0.cmp(&b.0));
    states
}

fn settle_until(run: &Run, what: &str, done: impl Fn(&Run) -> bool) {
    for _ in 0..2000 {
        if done(run) {
            return;
        }
        run.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("not {what} in time");
}

#[gpui_kit::test]
fn rel3_pl3_pl18_projects_open_again_with_their_plugins_asleep_and_as_they_were_left(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\n")]);
    user.trust(&[&a.root]);
    let plugins = webcyclone_core::Paths::new(user.config()).plugins();
    write_plugin(&plugins, "acme.global");
    write_plugin(&plugins, "acme.off");
    write_plugin(&a.root.join(".webcyclone/plugins"), "acme.local");

    let first = user.launch(Some(&a.root), &cx.clone());
    first.cx.executor().allow_parking();
    let registered = |run: &Run| {
        let states = states(run, &a.root);
        states.len() == 3
            && states
                .iter()
                .all(|(_, _, state)| *state == PluginState::Registered)
    };
    settle_until(&first, "registered", registered);
    let app = first.app(&a.root);
    let off = app.plugins.set_enabled("acme.off", false);
    let (sender, receiver) = async_channel::bounded(1);
    first
        .cx
        .executor()
        .spawn(async move {
            let _ = sender.send(off.await).await;
        })
        .detach();
    settle_until(&first, "turned off", |_| !receiver.is_empty());
    assert!(matches!(receiver.try_recv(), Ok(Ok(()))));
    let left = states(&first, &a.root);
    first.quit(&app);
    drop(app);

    let second = user.launch(None, &cx.clone());
    second.cx.executor().allow_parking();
    assert_eq!(
        second.roots(),
        std::slice::from_ref(&a.root),
        "the project opens again"
    );
    settle_until(&second, "the plugins found again", |run| {
        states(run, &a.root) == left
    });
    assert_eq!(
        left,
        [
            (
                "acme.global".to_owned(),
                Origin::Global,
                PluginState::Registered
            ),
            (
                "acme.local".to_owned(),
                Origin::Project,
                PluginState::Registered
            ),
            ("acme.off".to_owned(), Origin::Global, PluginState::Disabled),
        ]
    );
    // The first frame and a while: still nothing of them runs.
    let app = second.app(&a.root);
    app.plugins.first_frame();
    second.wait(2);
    let ran = |run: &Run| {
        let notifications = run.app(&a.root).services.notifications.history("en");
        notifications
            .into_iter()
            .filter(|shown| shown.text == "The code of the plugin ran")
            .count()
    };
    assert_eq!(ran(&second), 0, "no line of a plugin ran after the restart");
    // The first command of the project plugin runs it.
    second.execute(&app, "acme.local.go", Vec::new());
    settle_until(&second, "the project plugin ran", |run| ran(run) == 1);
    settle_until(&second, "the project plugin running", |run| {
        states(run, &a.root)[1]
            == (
                "acme.local".to_owned(),
                Origin::Project,
                PluginState::Running,
            )
    });
    assert_eq!(ran(&second), 1, "only the plugin of the command ran");
    second.quit(&app);
}

// --- A window open at the start that a person closed (docs/decisions/0090, review B, finding B-3) ---

const WIN: &str = "acme.win";
const WIN_LIST: &str = "acme.win.list";

/// `<folder>/acme.win`: a list on the right that is open at the start, with its command.
fn write_window_plugin(folder: &Path) {
    let plugin = folder.join(WIN);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{WIN}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"acme.win.toggle\"\ntitle-key = \"toggle\"\n\n\
         [[tool-window]]\nid = \"{WIN_LIST}\"\ntitle-key = \"list\"\nlocation = \"right\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"acme.win.toggle\"\ncontent = \"list\"\n\
         open-at-start = true\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Win\"\ntoggle = \"Toggle Win\"\nlist = \"Win\"\n",
    )
    .unwrap();
    let main = format!(
        "import {{ toolWindows, type ListItem, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{\n  commandHandler: {{ run(): void {{ toolWindows.toggle(\"{WIN_LIST}\"); }} }},\n  \
         toolWindowHandler: {{ listItems(): ListItem[] {{ return []; }} }},\n}} satisfies Plugin;\n"
    );
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// A run whose plugins use the engine compiled once for the tests and get what they ask.
fn launch_with_plugins(user: &User, cx: &TestAppContext) -> Run {
    let cx = cx.new_app();
    let quits = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = quits.clone();
    let config = user.config().to_owned();
    let launching = webcyclone_app::Launching {
        project: None,
        from_the_system: Vec::new(),
        paths: Ok(webcyclone_core::Paths::new(user.config())),
        opening: std::rc::Rc::new(move |project| {
            let mut startup = crate::support::startup_of(&config, project);
            startup.plugins.cache = Some(
                std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
                    .join("plugin-lifecycle-cache"),
            );
            startup.plugins.decision = Some(std::sync::Arc::new(
                webcyclone_plugin_host::lifecycle::GrantAsked,
            ));
            startup
        }),
    };
    let quit = move |_: &gpui_kit::App| counted.set(counted.get() + 1);
    cx.update(|cx| {
        webcyclone_app::launch_any(launching, webcyclone_app::Reports::default(), quit, cx)
    });
    let run = Run {
        cx,
        quits,
        closed: std::rc::Rc::default(),
    };
    run.cx.executor().allow_parking();
    run.settle();
    run
}

fn right_open(run: &Run, root: &Path) -> bool {
    let app = run.app(root);
    run.cx.read(|cx| {
        let main_window = app.main_window.read(cx);
        main_window.is_place_open(webcyclone_core::api::tool_windows::Dock::Right, cx)
    })
}

fn window_registered(run: &Run, root: &Path) -> bool {
    use webcyclone_core::api::tool_windows::ToolWindow;
    run.app(root)
        .registry
        .find::<ToolWindow>(WIN_LIST)
        .is_some()
}

/// Frames for a while: the code of the plugin answers on the threads of the host.
fn frames(run: &Run) {
    for _ in 0..30 {
        run.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// UI-2, REL-3, PL-3 (docs/decisions/0090, review B, finding B-3): a window with `open-at-start` that a person
/// closed stays closed in the next run, though its plugin is registered after the places of the project are put
/// back, and stays closed when the plugin comes back in a later run after a run without it: it opens at its first
/// appearance in the project only.
#[gpui_kit::test]
fn rel3_ui2_a_window_a_person_closed_stays_closed_after_a_restart_and_a_reinstall(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Focusable as _;

    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\n")]);
    let plugins = webcyclone_core::Paths::new(user.config()).plugins();
    write_window_plugin(&plugins);

    let first = launch_with_plugins(&user, cx);
    let app = first.open_project(&user, &a.root);
    settle_until(&first, "registered", |run| window_registered(run, &a.root));
    app.plugins.first_frame();
    frames(&first);
    assert!(right_open(&first, &a.root), "open at its first appearance");
    // The person closes it: the focus in it, then the keys of Hide Active Tool Window.
    let window = first.window_of(&a.root);
    first.update(window, |window, cx| {
        let panel = app.main_window.read(cx).tool_window(WIN_LIST, cx).cloned();
        let focus = panel.expect(WIN_LIST).read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    first.command_in(window, webcyclone_ui::HIDE_ACTIVE_TOOL_WINDOW);
    frames(&first);
    assert!(!right_open(&first, &a.root), "the person closed it");
    first.quit(&app);
    drop(app);

    let second = launch_with_plugins(&user, cx);
    settle_until(&second, "opened again", |run| {
        run.roots() == [a.root.clone()]
    });
    let app = second.app(&a.root);
    settle_until(&second, "registered again", |run| {
        window_registered(run, &a.root)
    });
    app.plugins.first_frame();
    frames(&second);
    assert!(!right_open(&second, &a.root), "closed after the restart");
    second.quit(&app);
    drop(app);

    // A run without the plugin, then it is installed again.
    let away = plugins.parent().unwrap().join("away");
    std::fs::rename(plugins.join(WIN), &away).unwrap();
    let third = launch_with_plugins(&user, cx);
    settle_until(&third, "opened again", |run| {
        run.roots() == [a.root.clone()]
    });
    let app = third.app(&a.root);
    app.plugins.first_frame();
    third.wait(3);
    assert!(
        !window_registered(&third, &a.root),
        "the plugin is not there"
    );
    third.quit(&app);
    drop(app);
    std::fs::rename(&away, plugins.join(WIN)).unwrap();
    let fourth = launch_with_plugins(&user, cx);
    settle_until(&fourth, "opened again", |run| {
        run.roots() == [a.root.clone()]
    });
    let app = fourth.app(&a.root);
    settle_until(&fourth, "installed again", |run| {
        window_registered(run, &a.root)
    });
    app.plugins.first_frame();
    frames(&fourth);
    assert!(
        !right_open(&fourth, &a.root),
        "closed when it is installed again"
    );
    fourth.quit(&app);
}

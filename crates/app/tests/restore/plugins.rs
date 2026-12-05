//! REL-3, PL-3, PL-18, PL-20 (review B, untested combination): the projects of the last run open again with their
//! plugins — a global one and one of a trusted project — and nothing of the plugins runs before the first event
//! that needs them; what the window Plugins shows after the restart is what was left: a plugin turned off stays off,
//! the others are registered and asleep.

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

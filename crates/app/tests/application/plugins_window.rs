//! The window Plugins in the application (PL-18, PL-19, PL-21, PL-15, docs/decisions/0081): real folders of
//! third-party plugins with TypeScript — their life, permissions and freezing are the real ones — and the built-in
//! plugin `plugins` with the service of the application. The code of the plugins runs on the threads of the host,
//! so these tests let the executor wait for them (`allow_parking`) and look again until it is done.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_builtin_plugins::{Action, DETAILS, LIST, TOGGLE};
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::lifecycle::PluginState;
use webcyclone_ui::{TABLE_HEADER_ID, tool_window_element_id};

use crate::support::{Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// `<folder>/<id>` with the command `<id>.go`, `extra` lines of `plugin.toml` and `main` as `src/main.ts`.
pub(super) fn write_plugin(folder: &Path, id: &str, extra: &str, main: &str) {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\
         {extra}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    let name = id.trim_start_matches("acme.");
    let strings = format!("name = \"Acme {name}\"\ngo = \"Go {name}\"\n");
    std::fs::write(plugin.join("strings/en.toml"), strings).unwrap();
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// A command that writes a line with `console`.
pub(super) const WRITING: &str = "import type { Plugin } from \"webcyclone:plugin\";\nlet count = 0;\n\
                       export default { commandHandler: { run(): void {\n  count += 1;\n  \
                       console.log(`call ${count}`);\n} } } satisfies Plugin;\n";

/// A command that throws on its third line.
const THROWING: &str = "import type { Plugin } from \"webcyclone:plugin\";\n\
                        export default { commandHandler: { run(): void {\n  \
                        throw new Error(\"broken on purpose\");\n} } } satisfies Plugin;\n";

/// What the tests start with: a plugin of every kind.
pub(super) struct Plugins {
    pub(super) profile: std::rc::Rc<Profile>,
    pub(super) running: Running,
    /// The folders that Show Plugin Folder showed.
    revealed: Arc<Mutex<Vec<PathBuf>>>,
}

pub(super) fn start(cx: &mut TestAppContext, write: impl FnOnce(&Path)) -> Plugins {
    let profile = Profile::new();
    write(&profile.plugins());
    let revealed = Arc::<Mutex<Vec<PathBuf>>>::default();
    let showing = revealed.clone();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.reveal = Some(Arc::new(move |folder: &Path| {
        showing.lock().unwrap().push(folder.to_owned());
    }));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    Plugins {
        profile,
        running,
        revealed,
    }
}

pub(super) fn state(running: &Running, id: &str) -> Option<PluginState> {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == id)
        .map(|status| status.state)
        .next_back()
}

/// What the display does first: the callbacks of the frame. Before it nothing of a plugin runs (PL-3).
pub(super) fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

/// Settles until `done`, with the threads of the host working meanwhile and the time of the core going on: the
/// window looks at the plugins again half a second after it showed them.
pub(super) fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..2000 {
        if done(running) {
            return;
        }
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(Duration::from_millis(100));
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not done in time: {what}; rows {:?}; statuses {:?}",
        running.plugin_rows(),
        running.app.plugins.statuses()
    );
}

pub(super) fn plugin(id: &str) -> Vec<Argument> {
    vec![Argument::new("plugin", id)]
}

fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

impl Running {
    /// The rows of the window Plugins that are drawn: what each says, `*` after the selected one.
    pub(super) fn plugin_rows(&self) -> Vec<String> {
        self.update(|window, _| {
            let Some(panel) = window.try_find(tool_window_element_id(LIST)) else {
                return Vec::new();
            };
            if !panel.visible() {
                return Vec::new();
            }
            let rows = window
                .within(tool_window_element_id(LIST))
                .find_all_by_role(Role::Row);
            let rows = rows
                .into_iter()
                .filter(|row| row.visible() && row.path().last() != Some(&TABLE_HEADER_ID.into()));
            rows.map(|row| {
                let selected = if row.selected() == Some(true) {
                    "*"
                } else {
                    ""
                };
                format!("{}{selected}", row.label().unwrap_or_default())
            })
            .collect()
        })
    }

    /// The label of an element of the window that is shown: a question, a confirmation.
    fn label_shown(&self, id: &'static str) -> Option<String> {
        self.update(|window, _| {
            let found = window.try_find(id)?;
            Some(found.label().unwrap_or_default().to_owned())
        })
    }

    /// The row of a plugin, by its id among the texts.
    pub(super) fn plugin_row(&self, id: &str) -> Option<String> {
        let rows = self.plugin_rows().into_iter();
        rows.into_iter()
            .find(|row| row.split(", ").any(|cell| cell == id))
    }
}

/// PL-18, PL-15, PL-21: a row for each plugin — sleeping until the first event, running, with an error, waiting for
/// a person to answer about its permissions, frozen, turned off — and for the built-in ones; the table follows
/// what happens to them by itself, and the calls of a plugin show in its row.
#[gpui_kit::test]
fn pl18_the_window_shows_the_state_and_the_account_of_every_plugin(cx: &mut TestAppContext) {
    let plugins = start(cx, |folder| {
        write_plugin(folder, "acme.sleepy", "", WRITING);
        write_plugin(folder, "acme.busy", "", WRITING);
        write_plugin(folder, "acme.broken", "", THROWING);
        write_plugin(
            folder,
            "acme.asker",
            "[permissions]\nsecrets = true\n",
            WRITING,
        );
    });
    let running = &plugins.running;
    settle_until(running, "registered", |running| {
        state(running, "acme.sleepy") == Some(PluginState::Registered)
            && state(running, "acme.asker") == Some(PluginState::WaitsForPermissions)
    });
    first_frame(running);
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the rows", |running| {
        running.plugin_rows().len() >= 4
    });
    let row = |id: &str| running.plugin_row(id).unwrap_or_default();
    assert!(
        row("acme.sleepy").contains("Sleeping until the first event that needs it"),
        "{}",
        row("acme.sleepy")
    );
    assert!(
        row("acme.asker").contains("Waits for permissions"),
        "{}",
        row("acme.asker")
    );
    assert!(row("acme.sleepy").contains("Acme sleepy"), "the name");
    assert!(row("acme.sleepy").contains("0.2.0"), "the version");
    // The first of the built-in plugins, after the third-party ones.
    let rows = running.plugin_rows();
    let built_in = rows.iter().position(|row| row.contains("Built-in"));
    assert_eq!(built_in, Some(4), "{rows:?}");
    assert!(rows[4].contains("A part of the application"), "{rows:?}");
    assert_eq!(
        running
            .plugin_rows()
            .first()
            .map(|row| row.contains("acme.asker")),
        Some(true),
        "the third-party plugins first: {:?}",
        running.plugin_rows()
    );

    for _ in 0..3 {
        running.execute("acme.busy.go", Vec::new());
    }
    settle_until(running, "the calls", |running| {
        running
            .plugin_row("acme.busy")
            .is_some_and(|row| row.contains("Running") && row.contains(", 3, 0,"))
    });
    running.execute("acme.broken.go", Vec::new());
    settle_until(running, "the error", |running| {
        running
            .plugin_row("acme.broken")
            .is_some_and(|row| row.contains(", 1, 1,"))
    });

    running.execute(Action::Freeze.command(), plugin("acme.busy"));
    settle_until(running, "frozen", |running| {
        running
            .plugin_row("acme.busy")
            .is_some_and(|row| row.contains("Frozen: runs from its snapshot"))
    });
    running.execute(Action::Disable.command(), plugin("acme.sleepy"));
    settle_until(running, "turned off", |running| {
        running
            .plugin_row("acme.sleepy")
            .is_some_and(|row| row.contains("Turned off"))
    });
    assert!(running.app.registry.plugin("acme.sleepy").is_none());
    assert!(
        notifications(running).contains(
            &"Acme sleepy is turned off: none of its code runs until you turn it on.".to_owned()
        ),
        "{:?}",
        notifications(running)
    );
}

/// PL-18, AG-6: the error of a plugin is in its details with its place, and Enter opens the source of the plugin
/// there; the lines of its console are there too, and Show Plugin Log goes to them.
#[gpui_kit::test]
fn pl18_the_error_of_a_plugin_leads_to_its_source(cx: &mut TestAppContext) {
    let plugins = start(cx, |folder| {
        write_plugin(folder, "acme.broken", "", THROWING);
        write_plugin(folder, "acme.busy", "", WRITING);
    });
    let running = &plugins.running;
    settle_until(running, "registered", |running| {
        state(running, "acme.broken") == Some(PluginState::Registered)
    });
    first_frame(running);
    running.execute("acme.broken.go", Vec::new());
    running.execute("acme.busy.go", Vec::new());
    running.execute("acme.busy.go", Vec::new());
    settle_until(running, "the calls ended", |running| {
        let statuses = running.app.plugins.statuses();
        statuses.iter().all(|status| status.account.calls > 0)
    });
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the rows", |running| {
        running.plugin_row("acme.broken").is_some()
    });
    running.focus_tool_window(LIST);
    // The rows are in the order of their ids: acme.broken, acme.busy.
    running.press("down");
    settle_until(running, "selected", |running| {
        running
            .plugin_row("acme.broken")
            .is_some_and(|row| row.ends_with('*'))
    });
    running.press("enter");
    settle_until(running, "the details", |running| {
        running
            .rows(DETAILS)
            .is_some_and(|rows| rows.iter().any(|row| row.starts_with("Last error")))
    });
    let rows = running.rows(DETAILS).unwrap();
    assert_eq!(rows[0], "Acme broken (acme.broken) 0.2.0", "{rows:?}");
    let error = rows
        .iter()
        .find(|row| row.starts_with("Last error"))
        .unwrap();
    assert!(error.contains("broken on purpose"), "{error}");

    running.focus_tool_window(DETAILS);
    running.click_row(DETAILS, error, 2);
    settle_until(running, "the file opened", |running| {
        running.place().is_some()
    });
    let (name, _) = running.place().unwrap();
    let file = plugins.profile.plugins().join("acme.broken/src/main.ts");
    assert_eq!(
        Path::new(&name).canonicalize().unwrap(),
        file.canonicalize().unwrap(),
        "the source of the plugin"
    );
    // On the line of the error: the third.
    let (_, caret) = running.place().unwrap();
    let starts = THROWING.match_indices('\n').map(|(at, _)| at + 1);
    let starts: Vec<usize> = starts.collect();
    assert!(
        (starts[1]..starts[2]).contains(&caret),
        "{caret} in {starts:?}"
    );

    running.execute(Action::ShowLog.command(), plugin("acme.busy"));
    settle_until(running, "the console", |running| {
        running
            .rows(DETAILS)
            .is_some_and(|rows| rows.contains(&"call 2".to_owned()))
    });
    let rows = running.rows(DETAILS).unwrap();
    assert!(rows.contains(&"call 1".to_owned()), "{rows:?}");
    assert_eq!(running.selected_row(DETAILS).as_deref(), Some("Console"));
}

/// PL-18, PL-15, PL-21: every action of the window on the plugin selected in it, by the buttons of its title:
/// Reload makes a new instance, Disable and Enable, Freeze and Unfreeze with the question, Review Permissions shows
/// the question of the application, Revoke Permissions asks first, Show Plugin Folder shows the folder and runs
/// nothing.
#[gpui_kit::test]
fn pl18_every_action_of_the_window_on_the_selected_plugin(cx: &mut TestAppContext) {
    let plugins = start(cx, |folder| {
        write_plugin(
            folder,
            "acme.one",
            "[permissions]\nclipboard = [\"read\"]\n",
            WRITING,
        );
    });
    let running = &plugins.running;
    settle_until(running, "asks", |running| {
        state(running, "acme.one") == Some(PluginState::WaitsForPermissions)
    });
    first_frame(running);
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the row", |running| {
        running.plugin_row("acme.one").is_some()
    });
    running.focus_tool_window(LIST);
    running.press("down");
    let element = || vec![Argument::new("element", "acme.one")];

    running.execute(Action::ReviewPermissions.command(), element());
    running.settle();
    let question = running.label_shown(webcyclone_app::PERMISSIONS_QUESTION_ID);
    assert!(
        question
            .as_deref()
            .is_some_and(|question| question.contains("Acme one")),
        "{question:?}"
    );
    running.update(|window, cx| window.click(webcyclone_app::PERMISSIONS_ALLOW_ID, cx));
    settle_until(running, "allowed", |running| {
        state(running, "acme.one") == Some(PluginState::Registered)
    });

    running.execute("acme.one.go", Vec::new());
    settle_until(running, "running", |running| {
        state(running, "acme.one") == Some(PluginState::Running)
    });
    running.execute(Action::Reload.command(), element());
    // The person is told when the new version is loaded (item 8 of the fixes of review A, docs/decisions/0102).
    settle_until(running, "reloaded", |running| {
        let statuses = running.app.plugins.statuses();
        statuses.iter().any(|status| status.account.reloads == 1)
            && notifications(running).contains(&"Acme one is loaded again.".to_owned())
    });

    running.execute(Action::RevokePermissions.command(), element());
    running.settle();
    let asked = running.label_shown(webcyclone_ui::pick_lists::CONFIRM_TEXT_ID);
    assert!(
        asked
            .as_deref()
            .is_some_and(|asked| asked.contains("Take back everything Acme one may do")),
        "{asked:?}"
    );
    // Escape: Cancel; the answer is the command of its button.
    running.press("escape");
    // The button of the question would answer it (docs/decisions/0084).
    running
        .app
        .runner
        .run_confirmed("plugins.confirm-revoke", plugin("acme.one"));
    running.settle();
    settle_until(running, "revoked", |running| {
        let statuses = running.app.plugins.statuses();
        statuses.iter().any(|status| {
            status
                .granted
                .as_ref()
                .is_some_and(|granted| granted.clipboard.is_empty())
        })
    });

    running.execute(Action::ShowFolder.command(), element());
    settle_until(running, "shown", |running| {
        let _ = running;
        !plugins.revealed.lock().unwrap().is_empty()
    });
    assert_eq!(
        *plugins.revealed.lock().unwrap(),
        [plugins.profile.plugins().join("acme.one")]
    );

    running.execute(Action::Freeze.command(), element());
    settle_until(running, "frozen", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.frozen)
    });
    running.execute(Action::Unfreeze.command(), element());
    running.settle();
    let asked = running.label_shown(webcyclone_ui::pick_lists::CONFIRM_TEXT_ID);
    assert!(
        asked
            .as_deref()
            .is_some_and(|asked| asked.contains("Unfreeze Acme one")),
        "{asked:?}"
    );
    running.press("escape");
    running
        .app
        .runner
        .run_confirmed("plugins.confirm-unfreeze", plugin("acme.one"));
    running.settle();
    settle_until(running, "unfrozen", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .all(|status| !status.frozen)
    });

    running.execute(Action::Disable.command(), element());
    settle_until(running, "off", |running| {
        state(running, "acme.one") == Some(PluginState::Disabled)
    });
    running.execute(Action::Enable.command(), element());
    settle_until(running, "on", |running| {
        state(running, "acme.one") == Some(PluginState::Registered)
    });
}

/// PL-18: the table is shown again when a plugin changes — and keeps the selected row, also when its place in the
/// table changes.
#[gpui_kit::test]
fn pl18_the_table_keeps_the_selection_when_the_plugins_change(cx: &mut TestAppContext) {
    let plugins = start(cx, |folder| {
        write_plugin(folder, "acme.a", "", WRITING);
        write_plugin(folder, "acme.b", "", WRITING);
        write_plugin(folder, "acme.c", "", WRITING);
    });
    let running = &plugins.running;
    settle_until(running, "registered", |running| {
        state(running, "acme.c") == Some(PluginState::Registered)
    });
    first_frame(running);
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the rows", |running| {
        running.plugin_row("acme.c").is_some()
    });
    // Sorted by the state: the ones that run come before the sleeping ones.
    running.update(|window, cx| {
        window
            .within(tool_window_element_id(LIST))
            .within(TABLE_HEADER_ID)
            .click(webcyclone_ui::table_column_id("state"), cx);
    });
    running.settle();
    running.focus_tool_window(LIST);
    running.press("down down");
    settle_until(running, "selected", |running| {
        running
            .plugin_row("acme.b")
            .is_some_and(|row| row.ends_with('*'))
    });
    let before = running.plugin_rows();
    assert!(before[1].contains("acme.b"), "{before:?}");
    // acme.c runs and goes up: acme.b is the third one now.
    running.execute("acme.c.go", Vec::new());
    settle_until(running, "the rows changed", |running| {
        running
            .plugin_rows()
            .first()
            .is_some_and(|row| row.contains("acme.c") && row.contains("Running"))
    });
    let after = running.plugin_rows();
    let selected: Vec<&String> = after.iter().filter(|row| row.ends_with('*')).collect();
    assert_eq!(selected.len(), 1, "{after:?}");
    assert!(
        after[2].contains("acme.b") && after[2].ends_with('*'),
        "{after:?}"
    );
    assert!(after[1].contains("acme.a"), "{after:?}");
}

/// PL-18, AR-4: a hundred plugins are a hundred rows; the window draws the ones in sight.
#[gpui_kit::test]
fn pl18_a_hundred_plugins(cx: &mut TestAppContext) {
    let plugins = start(cx, |folder| {
        for number in 0..100 {
            write_plugin(folder, &format!("acme.p{number:03}"), "", WRITING);
        }
    });
    let running = &plugins.running;
    settle_until(running, "registered", |running| {
        let statuses = running.app.plugins.statuses();
        statuses.len() == 100
            && statuses
                .iter()
                .all(|status| status.state == PluginState::Registered)
    });
    first_frame(running);
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the rows", |running| {
        running.plugin_row("acme.p000").is_some()
    });
    let drawn = running.plugin_rows().len();
    assert!((1..100).contains(&drawn), "{drawn} rows are drawn");
    running.focus_tool_window(LIST);
    running.press("end");
    settle_until(running, "the last one", |running| {
        running
            .plugin_rows()
            .last()
            .is_some_and(|row| row.ends_with('*'))
    });
    let last = running.plugin_rows().pop().unwrap();
    // The built-in plugins come after the third-party ones.
    assert!(!last.contains("acme."), "{last}");
    let third_party = running
        .plugin_rows()
        .iter()
        .filter(|row| row.contains("acme.p0"))
        .count();
    assert!(third_party < 100, "only the rows in sight: {third_party}");
}

/// PL-19: with `--safe-mode` the window lists the folders that were found, says why none of them runs, and no
/// action reaches them.
#[gpui_kit::test]
fn pl19_safe_mode_lists_the_folders_and_says_why(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_plugin(&profile.plugins(), "acme.kept", "", WRITING);
    let mut startup = profile.startup();
    startup.plugins.safe_mode = true;
    let running = profile.start_with(startup, cx);
    running.execute(TOGGLE, Vec::new());
    settle_until(&running, "the row", |running| {
        running.plugin_row("acme.kept").is_some()
    });
    let row = running.plugin_row("acme.kept").unwrap();
    assert!(
        row.contains("Not run: WebCyclone was started with --safe-mode"),
        "{row}"
    );
    running.execute(Action::Reload.command(), Vec::new());
    running.settle();
    assert!(
        notifications(&running)
            .contains(&"Reload Plugin: no third-party plugin of the project fits.".to_owned()),
        "{:?}",
        notifications(&running)
    );
    assert!(running.app.registry.plugin("acme.kept").is_none());
}

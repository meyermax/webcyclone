//! UI-1: from a key to the handler of a command.

use gpui_kit::{Action as _, AppContext as _, TestAppContext};
use webcyclone_core::{
    ContextKeys,
    api::{commands::Commands as _, keymap::KeyBinding},
};
use webcyclone_ui::{
    MessageKind,
    commands::{RunCommand, add_main_thread_command, context_keys, main_thread_commands, serve},
};

use crate::application::{Application, application, binding, command, user_binding};

const NOTHING: [&str; 0] = [];

/// Dispatches the action as a button or a menu does.
fn dispatch(app: &Application, command: &str, cx: &mut TestAppContext) -> Vec<String> {
    let action = RunCommand::new(command.to_owned());
    cx.update_window(app.window, |_, window, cx| {
        window.dispatch_action(action.boxed_clone(), cx);
    })
    .unwrap();
    app.done(cx)
}

#[gpui_kit::test]
fn ui1_keys_run_the_command_of_a_plugin(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    app.focus_tree(cx);
    assert_eq!(app.press("cmd-9", cx), ["toggle sample.files"]);
    assert_eq!(app.press("cmd-8", cx), NOTHING);
    assert_eq!(app.press("9", cx), NOTHING);
    let stats = app.registry.stats("sample").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 0));
}

#[gpui_kit::test]
fn ui1_keys_run_a_command_without_focus(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    assert_eq!(app.press("cmd-9", cx), ["toggle sample.files"]);
}

#[gpui_kit::test]
fn ui1_a_command_that_is_not_available_is_not_called(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.in-editor", Some("editor && mode == full")),
        command("test.elsewhere", Some("app && !editor")),
        binding("f1", "test.in-editor", None),
        binding("f2", "test.elsewhere", None),
    ];
    let app = application(contributions, cx);

    app.focus_tree(cx);
    assert_eq!(app.press("f1", cx), NOTHING);
    assert_eq!(app.press("f2", cx), ["test.elsewhere"]);
    assert_eq!(app.registry.stats("test").unwrap().calls, 1);

    app.focus_editor(cx);
    assert_eq!(app.press("f1", cx), ["test.in-editor"]);
    assert_eq!(app.press("f2", cx), NOTHING);
    assert_eq!(app.registry.stats("test").unwrap().calls, 2);
    assert_eq!(app.refused(), NOTHING, "the keys do not ask for it");
}

/// Keys of a command that is not available are free for whatever is below.
#[gpui_kit::test]
fn ui1_keys_go_to_the_next_binding_when_the_first_does_not_work(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.any", None),
        command("test.in-tree", Some("tree")),
        binding("f2", "test.any", None),
        binding("f2", "test.in-tree", None),
        // The component binds f1 in the editor and f9 everywhere.
        binding("f1", "test.in-tree", None),
        binding("f9", "test.any", Some("tree")),
    ];
    let app = application(contributions, cx);

    app.focus_tree(cx);
    for (keys, done) in [
        ("f1", "test.in-tree"),
        ("f2", "test.in-tree"),
        ("f9", "test.any"),
    ] {
        assert_eq!(app.press(keys, cx), [done], "{keys} in the tree");
    }
    app.focus_editor(cx);
    for (keys, done) in [("f1", "component"), ("f2", "test.any"), ("f9", "component")] {
        assert_eq!(app.press(keys, cx), [done], "{keys} in the editor");
    }
}

/// The order of the keymap decides, not the depth of the element a context is about.
#[gpui_kit::test]
fn ui1_the_layer_decides_whatever_the_contexts_are(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.one", None),
        command("test.two", None),
        binding("f3", "test.one", Some("editor")),
        binding("f4", "test.one", None),
        // Of the component too, in the editor.
        binding("f1", "test.one", Some("app")),
    ];
    let app = application(contributions, cx);
    app.focus_editor(cx);
    assert_eq!(app.press("f1", cx), ["test.one"], "over the component");
    assert_eq!(app.press("f3", cx), ["test.one"]);

    let in_app = |keys| user_binding(keys, "test.two") + "context = \"app\"\n";
    app.use_file(&(in_app("f3") + &in_app("f4")), cx);
    assert_eq!(app.press("f3", cx), ["test.two"], "app is above editor");
    assert_eq!(app.press("f4", cx), ["test.two"]);
}

#[gpui_kit::test]
fn ui1_a_chord_runs_after_its_last_keystroke(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.chord", None),
        command("test.other", None),
        binding("ctrl-k ctrl-s", "test.chord", Some("tree")),
        binding("ctrl-k c", "test.other", None),
        binding("ctrl-k", "test.other", Some("editor")),
    ];
    let app = application(contributions, cx);

    app.focus_tree(cx);
    assert_eq!(app.press("ctrl-k", cx), NOTHING);
    assert_eq!(app.press("ctrl-s", cx), ["test.chord"]);
    assert_eq!(app.press("ctrl-k c", cx), ["test.other"]);
    assert_eq!(app.press("ctrl-s", cx), NOTHING);
    assert_eq!(app.press("ctrl-k x", cx), NOTHING);

    // The start of the chord is bound later in the same layer: GPUI does not wait for the rest.
    app.focus_editor(cx);
    assert_eq!(app.press("ctrl-k", cx), ["test.other"]);
}

/// A chord that does not work where the focus is does not hold its first keystroke back.
#[gpui_kit::test]
fn ui1_a_chord_of_another_context_is_not_waited_for(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.chord", Some("tree")),
        command("test.one", None),
        binding("ctrl-k", "test.one", None),
        binding("ctrl-k s", "test.chord", None),
    ];
    let app = application(contributions, cx);
    app.focus_editor(cx);
    assert_eq!(app.press("ctrl-k", cx), ["test.one"], "at once");
    app.focus_tree(cx);
    assert_eq!(app.press("ctrl-k", cx), NOTHING);
    assert_eq!(app.press("s", cx), ["test.chord"]);
}

#[gpui_kit::test]
fn ui1_after_a_change_of_the_file_old_keys_stop_and_new_ones_work(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    app.focus_tree(cx);

    let unbind = "[[unbind]]\nkeys = \"cmd-9\"\ncommand = \"sample.toggle\"\n";
    app.use_file(
        &(unbind.to_owned() + &user_binding("cmd-7", "sample.toggle")),
        cx,
    );
    assert_eq!(app.press("cmd-9", cx), NOTHING);
    assert_eq!(app.press("cmd-7", cx), ["toggle sample.files"]);

    app.use_file(&user_binding("f7", "sample.toggle"), cx);
    assert_eq!(app.press("cmd-7", cx), NOTHING);
    assert_eq!(app.press("f7", cx), ["toggle sample.files"]);
    assert_eq!(app.press("cmd-9", cx), ["toggle sample.files"]);

    app.use_file("[[bindings", cx);
    assert_eq!(app.press("f7", cx), ["toggle sample.files"], "REL-1");
}

#[gpui_kit::test]
fn ui1_keys_follow_the_registry(cx: &mut TestAppContext) {
    let app = application(vec![command("test.one", None)], cx);
    app.focus_tree(cx);
    assert_eq!(app.press("f5", cx), NOTHING);

    let added = app.registry.contribute(
        "test",
        KeyBinding {
            command: "test.one".into(),
            keys: "f5".into(),
            platforms: Vec::new(),
            context: None,
        },
    );
    cx.run_until_parked();
    assert_eq!(app.press("f5", cx), ["test.one"]);
    app.registry.withdraw(added.unwrap()).unwrap();
    cx.run_until_parked();
    assert_eq!(app.press("f5", cx), NOTHING);

    // AR-1: without the plugin nothing of it stays, and the others work.
    app.registry.unregister("sample").unwrap();
    cx.run_until_parked();
    assert_eq!(app.press("cmd-9", cx), NOTHING);
    assert_eq!(app.press("f9", cx), ["component"]);
}

/// Replacing the bindings neither loses the ones of the components nor repeats ours.
#[gpui_kit::test]
fn ui1_bindings_are_replaced_and_not_collected(cx: &mut TestAppContext) {
    let app = application(vec![command("test.one", None)], cx);
    let count = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let bindings = cx.key_bindings();
            let bindings = bindings.borrow();
            let is_ours =
                |binding: &&gpui_kit::KeyBinding| binding.action().as_any().is::<RunCommand>();
            let ours = bindings.bindings().filter(is_ours).count();
            (ours, bindings.bindings().len() - ours)
        })
    };
    let (ours, others) = count(cx);
    assert_eq!(ours, 1);
    assert!(others > 50, "the components have bindings: {others}");
    for keys in ["f5", "f6", "f7"] {
        app.use_file(&user_binding(keys, "test.one"), cx);
        assert_eq!(count(cx), (2, others));
    }
    app.focus_tree(cx);
    assert_eq!(app.press("f7", cx), ["test.one"]);
}

#[gpui_kit::test]
fn ui1_the_action_runs_a_command_without_keys(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.one", None),
        command("test.in-editor", Some("editor")),
    ];
    let app = application(contributions, cx);
    // A menu of the application: the action goes to the active window, and there is none yet.
    let choose = |command: &'static str, cx: &mut TestAppContext| {
        cx.update(|cx| cx.dispatch_action(&RunCommand::new(command)));
        app.done(cx)
    };
    app.focus_editor(cx);
    assert_eq!(choose("test.one", cx), ["test.one"]);
    assert_eq!(choose("test.in-editor", cx), NOTHING);
    assert_eq!(app.refused(), ["commands.unavailable"]);

    cx.update_window(app.window, |_, window, _| window.activate_window())
        .unwrap();
    assert_eq!(choose("test.in-editor", cx), ["test.in-editor"]);
    assert_eq!(dispatch(&app, "test.in-editor", cx), ["test.in-editor"]);

    app.focus_tree(cx);
    assert_eq!(dispatch(&app, "test.one", cx), ["test.one"]);
    assert_eq!(choose("test.in-editor", cx), NOTHING);
    assert_eq!(dispatch(&app, "test.in-editor", cx), NOTHING);
    assert_eq!(dispatch(&app, "test.none", cx), NOTHING);
    assert_eq!(
        app.refused(),
        [
            "commands.unavailable",
            "commands.unavailable",
            "commands.unknown"
        ]
    );
}

/// A menu of the application, and keys while nothing is focused (docs/decisions/0022).
#[gpui_kit::test]
fn ui1_the_action_runs_a_command_of_the_core(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.core", None),
        command("test.elsewhere", Some("!editor")),
        binding("f5", "test.core", None),
    ];
    let app = application(contributions, cx);
    cx.update(|cx| {
        for id in ["test.core", "test.elsewhere"] {
            let (log, here) = (app.log.clone(), app.window);
            let core = move |_, window: &mut gpui_kit::Window, _: &mut _| {
                assert_eq!(window.window_handle(), here);
                log.lock().unwrap().push(format!("{id} in the main thread"));
                Ok(())
            };
            add_main_thread_command(id, core, cx);
        }
    });
    let core = ["test.core in the main thread"];
    assert_eq!(app.press("f5", cx), core);
    cx.update_window(app.window, |_, window, _| window.activate_window())
        .unwrap();
    cx.update(|cx| cx.dispatch_action(&RunCommand::new("test.core")));
    assert_eq!(app.done(cx), core);
    app.focus_tree(cx);
    let elsewhere = ["test.elsewhere in the main thread"];
    assert_eq!(dispatch(&app, "test.elsewhere", cx), elsewhere);
    app.focus_editor(cx);
    assert_eq!(dispatch(&app, "test.elsewhere", cx), NOTHING);
    assert_eq!(app.refused(), ["commands.unavailable"]);
    assert_eq!(app.registry.stats("test").unwrap().calls, 3);
}

/// The manifest names a command, and nobody said what it does.
#[gpui_kit::test]
async fn ag6_a_command_of_the_core_that_is_not_there_is_refused(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    let (commands, requests) = main_thread_commands();
    cx.update_window(app.window, |_, window, cx| serve(requests, window, cx))
        .unwrap();
    let error = commands.run("test.none".into(), Vec::new()).await;
    let error = error.unwrap_err();
    assert_eq!(error.code, "ui.unknown-command");
    assert!(error.place.contains("test.none"), "{error}");

    // One that is broken does not take the application with it, and the next one is done.
    cx.update(|cx| {
        add_main_thread_command("test.broken", |_, _, _| panic!("broken on purpose"), cx);
        add_main_thread_command("test.whole", |_, _, _| Ok(()), cx);
    });
    let error = commands.run("test.broken".into(), Vec::new()).await;
    assert_eq!(error.unwrap_err().code, "call.panic");
    commands.run("test.whole".into(), Vec::new()).await.unwrap();
}

/// AR-4: the thread that handles the key waits neither for the handler nor for its start.
#[gpui_kit::test]
fn ar4_a_command_that_hangs_does_not_hold_the_keys(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.hang", None),
        command("test.one", None),
        binding("f5", "test.hang", None),
        binding("f6", "test.one", None),
    ];
    let app = application(contributions, cx);
    app.focus_tree(cx);

    cx.update_window(app.window, |_, window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        window.press("f5", cx);
        window.press("f6", cx);
    })
    .unwrap();
    // The executor of the test runs nothing until the window is done with the keys.
    assert_eq!(*app.log.lock().unwrap(), NOTHING);
    let mut done = app.done(cx);
    done.sort();
    assert_eq!(done, ["test.hang", "test.one"]);

    assert_eq!(app.press("f5", cx), ["test.hang"], "it still runs");
    assert_eq!(app.press("f6", cx), ["test.one"]);
}

/// Nobody waits for a command that keys or a plugin started, so the user is told how it ended.
#[gpui_kit::test]
fn rel1_the_user_is_told_that_a_command_failed(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.fail", None),
        command("test.one", None),
        binding("f5", "test.fail", None),
        binding("f6", "test.one", None),
    ];
    let app = application(contributions, cx);
    app.focus_tree(cx);

    let failed = |app: &Application| {
        let messages = app.messages().into_iter();
        let codes = messages.map(|message| {
            assert_eq!(message.kind, MessageKind::CommandFailed);
            message.errors[0].code.clone()
        });
        codes.collect::<Vec<_>>()
    };
    app.press("f6", cx);
    assert_eq!(failed(&app), NOTHING);
    app.press("f5", cx);
    assert_eq!(failed(&app), ["test.failed"]);

    app.runner.execute("test.fail".into(), Vec::new()).unwrap();
    app.runner.execute("test.one".into(), Vec::new()).unwrap();
    app.done(cx);
    assert_eq!(failed(&app), ["test.failed"]);
    let unknown = app.runner.execute("test.none".into(), Vec::new());
    assert_eq!(unknown.unwrap_err().code, "commands.unknown");
    app.done(cx);
    assert_eq!(failed(&app), NOTHING, "whoever asked was told");
}

/// The queue to the window does not grow: what does not fit is not told.
#[gpui_kit::test]
fn rel1_commands_that_fail_in_a_loop_do_not_fill_the_memory(cx: &mut TestAppContext) {
    let app = application(vec![command("test.fail", None)], cx);
    for _ in 0..1000 {
        app.runner.execute("test.fail".into(), Vec::new()).unwrap();
    }
    app.done(cx);
    assert_eq!(app.registry.stats("test").unwrap().errors, 1000);
    let told = app.messages().len();
    assert!((1..100).contains(&told), "{told}");
}

/// The keys a palette takes before it moves the focus.
#[gpui_kit::test]
fn ui1_the_context_is_what_is_focused(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    let keys = |cx: &mut TestAppContext| -> ContextKeys {
        cx.update_window(app.window, |_, window, _| context_keys(window))
            .unwrap()
    };
    assert_eq!(keys(cx), ContextKeys::new());

    app.focus_editor(cx);
    let editor = keys(cx);
    for key in ["app", "editor", "mode"] {
        assert!(editor.contains(key), "{key}");
    }
    assert!(editor.has_value("mode", "full"));
    assert!(!editor.contains("tree"));

    app.focus_tree(cx);
    let tree = keys(cx);
    assert!(tree.contains("app") && tree.contains("tree"));
    assert!(!tree.contains("editor"));
}

/// The window that got the key counts, whichever is active.
#[gpui_kit::test]
fn ui1_the_context_is_of_the_window_that_got_the_key(cx: &mut TestAppContext) {
    let contributions = vec![
        command("test.in-editor", Some("editor")),
        binding("f5", "test.in-editor", None),
    ];
    let app = application(contributions, cx);
    app.focus_editor(cx);
    let (other, _) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| gpui_kit::Empty))
        })
        .unwrap();
    cx.update_window(other, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(app.press("f5", cx), ["test.in-editor"]);
    assert_eq!(app.refused(), NOTHING);

    // Without a key the active window counts again.
    cx.update(|cx| cx.dispatch_action(&RunCommand::new("test.in-editor")));
    assert_eq!(app.done(cx), NOTHING);
    assert_eq!(app.refused(), ["commands.unavailable"]);
}

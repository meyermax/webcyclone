//! The commands that the core does itself in the main thread (docs/decisions/0022): they keep their place
//! among the keys.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{Focusable as _, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::{
    ErrorCode,
    api::{
        commands::{Argument, Command},
        keymap::KeyBinding,
        manifest::Contribution,
    },
};
use webcyclone_editor::OPEN_FILE;
use webcyclone_ui::{
    FIND_ACTION, FIND_ACTION_ID, MESSAGE_ID,
    commands::{RunCommand, add_main_thread_command},
};

use crate::harness::{self, Shell};

/// What a command of the main thread saw each time it was called.
type Seen = Rc<RefCell<Vec<String>>>;

fn command(id: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: "plugin.name".into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    }
    .into()
}

fn binding(keys: &str, command: &str) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: None,
    }
    .into()
}

/// A window with the empty file `a.ts` and the cursor in it. `sample.here` looks at the text.
fn open(test: &str, contributions: Vec<Contribution>, cx: &mut TestAppContext) -> (Shell, Seen) {
    let mut all = vec![command("sample.here", None)];
    all.extend(contributions);
    let shell = harness::open_project(test, all, |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "").unwrap();
    shell.run(OPEN_FILE, "path", "a.ts", cx).unwrap();
    let editor = shell.tab("a.ts", cx).unwrap();
    let editor = cx.update(|cx| editor.read(cx).editor().clone());
    let seen = Seen::default();
    let log = seen.clone();
    let look = move |_, _: &mut _, cx: &mut gpui_kit::App| {
        log.borrow_mut().push(editor.read(cx).text().to_string());
        Ok(())
    };
    cx.update(|cx| add_main_thread_command("sample.here", look, cx));
    (shell, seen)
}

fn text(shell: &Shell, cx: &mut TestAppContext) -> String {
    let tab = shell.tab("a.ts", cx).unwrap();
    cx.update(|cx| tab.read(cx).editor().read(cx).text().to_string())
}

/// The keys one after another: no task and no frame comes between.
fn press_at_once(shell: &Shell, keys: &[&str], cx: &mut TestAppContext) {
    shell.update(cx, |window, cx| {
        for key in keys {
            window.press(key, cx);
        }
    });
}

/// A key of the command in the middle of fast typing: what comes after it must not come before it.
#[gpui_kit::test(iterations = 10)]
fn ui1_a_command_of_the_core_is_done_between_the_keys_around_it(cx: &mut TestAppContext) {
    let (shell, seen) = open("order", vec![binding("f5", "sample.here")], cx);
    press_at_once(&shell, &["a", "f5", "b", "f5", "f5", "c"], cx);
    assert_eq!(*seen.borrow(), ["a", "ab", "ab"], "not later");
    shell.settle(cx);
    assert_eq!(text(&shell, cx), "abc");
    assert_eq!(seen.borrow().len(), 3, "once each");
    let stats = shell.registry.stats("sample").unwrap();
    assert_eq!((stats.calls, stats.errors), (3, 0), "they are counted");
}

/// The keys that a longer binding has held back are handled in one go, a command among them too.
#[gpui_kit::test]
fn ui1_the_keys_that_were_held_back_keep_their_order(cx: &mut TestAppContext) {
    let contributions = vec![
        command("sample.longer", None),
        binding("f5", "sample.here"),
        binding("f5 f6", "sample.longer"),
    ];
    let (shell, seen) = open("held-back", contributions, cx);
    press_at_once(&shell, &["a", "f5", "b", "c"], cx);
    assert_eq!(*seen.borrow(), ["a"]);
    press_at_once(&shell, &["f5"], cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    shell.settle(cx);
    assert_eq!(text(&shell, cx), "abc");
    assert_eq!(*seen.borrow(), ["a", "abc"]);
}

/// A command of a plugin runs in the background, whatever the keys around it do.
#[gpui_kit::test]
fn ar4_a_command_of_a_plugin_does_not_hold_the_keys_back(cx: &mut TestAppContext) {
    let contributions = vec![
        command("sample.plugin", None),
        binding("f5", "sample.plugin"),
    ];
    let (shell, seen) = open("plugin", contributions, cx);
    press_at_once(&shell, &["a", "f5", "b"], cx);
    assert_eq!(shell.registry.stats("sample").unwrap().calls, 0);
    shell.settle(cx);
    assert_eq!(text(&shell, cx), "ab");
    assert_eq!(shell.registry.stats("sample").unwrap().calls, 1);
    assert_eq!(*seen.borrow(), [""; 0]);
}

/// The condition is checked where the focus is at that moment, and the user is told what went wrong.
#[gpui_kit::test]
fn ui1_a_command_of_the_core_obeys_its_condition(cx: &mut TestAppContext) {
    let contributions = vec![
        command("sample.elsewhere", Some("!editor")),
        command("sample.fails", None),
        binding("f5", "sample.elsewhere"),
        binding("f6", "sample.fails"),
    ];
    let (shell, _) = open("condition", contributions, cx);
    let calls = Rc::<RefCell<u32>>::default();
    let counted = calls.clone();
    cx.update(|cx| {
        let elsewhere = move |_, _: &mut _, _: &mut _| {
            *counted.borrow_mut() += 1;
            Ok(())
        };
        add_main_thread_command("sample.elsewhere", elsewhere, cx);
        let fails = |_, _: &mut _, _: &mut _| {
            let error = ErrorCode::CommandsUnknown.error("the place", "it fails", "", "wait");
            Err(error)
        };
        add_main_thread_command("sample.fails", fails, cx);
    });
    press_at_once(&shell, &["f5"], cx);
    assert_eq!(*calls.borrow(), 0);
    shell.update(cx, |window, cx| {
        use gpui_kit::Action as _;
        let action = RunCommand::new("sample.elsewhere");
        window.dispatch_action(action.boxed_clone(), cx);
    });
    let told = messages(&shell, cx);
    assert_eq!(*calls.borrow(), 0);
    assert!(told.contains("not available"), "{told}");
    press_at_once(&shell, &["f6"], cx);
    let told = messages(&shell, cx);
    assert!(told.contains("it fails"), "{told}");
    let stats = shell.registry.stats("sample").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 1));
}

fn messages(shell: &Shell, cx: &mut TestAppContext) -> String {
    shell.settle(cx);
    let shown = shell.update(cx, |window, _| window.find_all(MESSAGE_ID));
    let labels = shown.iter().filter_map(|message| message.label());
    labels.collect::<Vec<_>>().join("\n")
}

/// The finding 11 of the acceptance of stage 1: the text got into the file.
#[gpui_kit::test(iterations = 10)]
fn ui4_what_is_typed_right_after_the_keys_of_the_palette_is_its_query(cx: &mut TestAppContext) {
    let (shell, _) = open("palette", vec![binding("f5", FIND_ACTION)], cx);
    press_at_once(&shell, &["f5", "x", "y"], cx);
    shell.settle(cx);
    let query = shell.update(cx, |window, _| window.try_find(FIND_ACTION_ID).is_some());
    assert!(query, "the palette is open");
    assert_eq!(text(&shell, cx), "", "the file is as it was");
}

/// A plugin, and the palette, run such a command like any other.
#[gpui_kit::test]
fn ui4_other_threads_ask_the_window_to_do_a_command_of_the_core(cx: &mut TestAppContext) {
    let (shell, _) = open("threads", Vec::new(), cx);
    let call = shell.calls.run_command(FIND_ACTION, Vec::<Argument>::new());
    harness::result(call.unwrap(), cx).unwrap();
    shell.settle(cx);
    let is_open = |shell: &Shell, cx: &mut TestAppContext| {
        shell.update(cx, |window, _| window.try_find(FIND_ACTION_ID).is_some())
    };
    assert!(is_open(&shell, cx));
    press_at_once(&shell, &["escape"], cx);
    shell.settle(cx);
    assert!(!is_open(&shell, cx));
    let tab = shell.tab("a.ts", cx).unwrap();
    let focused = shell.update(cx, |window, cx| {
        tab.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(focused, "and the focus is where it was");
}

/// There is nobody to do it: whoever asks is told and does not wait for ever.
#[gpui_kit::test]
fn ag6_without_a_window_a_command_of_the_core_is_refused(cx: &mut TestAppContext) {
    let (shell, _) = open("no-window", Vec::new(), cx);
    shell.update(cx, |window, _| window.remove_window());
    cx.run_until_parked();
    let call = shell.calls.run_command(FIND_ACTION, Vec::<Argument>::new());
    let error = harness::result(call.unwrap(), cx).unwrap_err();
    assert_eq!(error.code, "ui.no-window");
    for text in [&error.place, &error.message, &error.expected, &error.fix] {
        assert!(!text.is_empty(), "{error}");
    }
}

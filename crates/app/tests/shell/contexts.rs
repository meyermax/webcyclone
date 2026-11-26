//! The key contexts: what the conditions of commands and key bindings see.

use gpui_kit::{Focusable as _, TestAppContext};
use webcyclone_core::{
    Condition, ContextKeys, TrustLevel,
    api::{
        Plugin,
        manifest::Manifest,
        tool_windows::{ContentKind, Location, ToolWindow},
    },
};
use webcyclone_ui::{commands::context_keys, key_contexts};

use crate::{
    harness::{self, Shell},
    sample::{self, LIST, TEXT, TREE, tool_window, tree},
    tool_windows::open_with_file,
};

const KEYMAP_WIT: &str = include_str!("../../../plugin_api/wit/keymap.wit");

fn context(shell: &Shell, cx: &mut TestAppContext) -> ContextKeys {
    shell.update(cx, |window, _| context_keys(window))
}

fn check(context: &ContextKeys, holds: &[&str], does_not_hold: &[&str]) {
    let holds = holds.iter().map(|condition| (condition, true));
    let all = holds.chain(does_not_hold.iter().map(|condition| (condition, false)));
    for (condition, expected) in all {
        let parsed = Condition::parse(condition).unwrap();
        assert_eq!(parsed.holds(context), expected, "{condition}: {context:?}");
    }
}

/// The list of the names is a part of the contract, plugins have nothing else to read it in.
#[test]
fn ui1_the_names_of_the_key_contexts_are_in_the_contract() {
    let listed: Vec<_> = KEYMAP_WIT
        .lines()
        .filter_map(|line| line.trim().strip_prefix("/// - `")?.split_once('`'))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(listed, key_contexts::ALL);
}

/// The window id in a condition is the id itself.
#[gpui_kit::test]
fn ui1_conditions_see_where_the_focus_is(cx: &mut TestAppContext) {
    let shell = open_with_file("contexts", cx);
    check(
        &context(&shell, cx),
        &["main-window", "editor", "!tool-window"],
        &["tool-window", "tool-window-content"],
    );
    shell.focus(TREE, cx);
    check(
        &context(&shell, cx),
        &[
            "main-window",
            "tool-window",
            "tool-window == sample.tree",
            "tool-window != sample.list",
            "tool-window-content == tree",
            "main-window && tool-window == sample.tree && !editor",
        ],
        &[
            "editor",
            "tool-window == sample",
            "tool-window == sample_tree",
        ],
    );
    for (id, content) in [(LIST, "list"), (TEXT, "text")] {
        shell.focus(id, cx);
        let window = format!("tool-window == {id}");
        let content = format!("tool-window-content == {content}");
        check(
            &context(&shell, cx),
            &["main-window", &window, &content],
            &[
                "editor",
                "tool-window == sample.tree",
                "tool-window-content == tree",
            ],
        );
    }
}

/// Without focus conditions have nothing to look at, so something always has it.
#[gpui_kit::test]
fn ui1_something_is_always_focused(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    let is_focused = |shell: &Shell, when: &str, cx: &mut TestAppContext| {
        let context = context(shell, cx);
        assert!(context.contains(key_contexts::MAIN_WINDOW), "{when}");
        assert!(!context.contains(key_contexts::TOOL_WINDOW), "{when}");
    };
    is_focused(&shell, "at the start", cx);
    shell.toggle(TREE, cx);
    assert!(context(&shell, cx).contains(key_contexts::TOOL_WINDOW));
    shell.toggle(TREE, cx);
    is_focused(&shell, "after a tool window is hidden", cx);
    shell.toggle(TREE, cx);
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    is_focused(&shell, "after a tool window is gone", cx);
    shell.update(cx, |window, cx| window.blur(cx));
    shell.settle(cx);
    is_focused(&shell, "after a component gave the focus up", cx);
}

/// What is focused may disappear without telling the window.
#[gpui_kit::test]
fn ui1_the_focus_of_what_is_not_drawn_any_more_goes_to_the_editor(cx: &mut TestAppContext) {
    let shell = open_with_file("lost", cx);
    let tab = shell.tab("a.ts", cx).unwrap();
    let elsewhere = shell.update(cx, |window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
        elsewhere
    });
    shell.settle(cx);
    shell.update(cx, |window, cx| {
        assert!(!elsewhere.is_focused(window));
        assert!(tab.focus_handle(cx).is_focused(window));
    });
}

/// Ids of windows have dots, GPUI cannot parse them in a text.
#[gpui_kit::test]
fn ui1_a_window_of_a_plugin_with_a_long_id_has_its_own_context(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    let id = "acme.some-tool.output.main";
    let window = ToolWindow {
        id: id.into(),
        toggle_command: "acme.some-tool.toggle".into(),
        ..tool_window(TEXT, Location::Bottom, ContentKind::Text)
    };
    let plugin = sample::plugin(shell.sample.clone(), vec![window.into()]);
    let manifest = Manifest {
        id: "acme.some-tool".into(),
        ..plugin.manifest
    };
    let plugin = Plugin { manifest, ..plugin };
    shell
        .registry
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
    shell.settle(cx);
    shell.focus(id, cx);
    check(
        &context(&shell, cx),
        &["tool-window == acme.some-tool.output.main"],
        &["tool-window == acme.some-tool", "tool-window == main"],
    );
}

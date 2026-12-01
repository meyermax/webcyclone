//! UI-2, AR-5: the side of the core of the buttons in the title of a tool window (`tool-window.actions`), of
//! a node that is busy (`tree-node.busy`) and of the parameter `element` (docs/decisions/0060), on the sample
//! plugin. The plugin describes them with data; the core draws them and passes the selected node.

use gpui_kit::{Focusable as _, TestAppContext, point, px, test::TestWindowExt as _};
use webcyclone_core::api::{
    commands::{Command, Parameter},
    icons::{ActionIcon, Icon},
    keymap::KeyBinding,
    manifest::Contribution,
    tool_windows::{ToolWindow, TreeNode, WindowAction},
    values::ValueKind,
};
use webcyclone_ui::{
    ACTIONS_ID, BUSY_ID, FIND_ACTION_ID, MAIN_WINDOW_ID, tool_window_action_id,
    tool_window_element_id,
};

use crate::{
    harness::{self, Shell},
    sample::{Answer, TOP, TREE, tree},
};

const RUN: &str = "sample.run";
const RELOAD: &str = "sample.reload";
/// A button whose command no plugin has: it is not shown.
const ABSENT: &str = "absent.command";
const IN_TREE: &str = "tool-window == sample.tree";

fn command(id: &str, title_key: &str, parameters: Vec<Parameter>) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: Some(IN_TREE.into()),
        parameters,
    }
    .into()
}

fn contributions() -> Vec<Contribution> {
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        actions: vec![
            action(RUN, ActionIcon::Run),
            action(ABSENT, ActionIcon::Stop),
            action(RELOAD, ActionIcon::Refresh),
        ],
        ..tree()
    };
    let element = Parameter {
        name: "element".into(),
        kind: ValueKind::Text,
        required: false,
    };
    vec![
        window.into(),
        command(RUN, "commands.run", vec![element]),
        command(RELOAD, "commands.reload", Vec::new()),
        KeyBinding {
            command: RUN.into(),
            keys: "alt-r".into(),
            platforms: Vec::new(),
            context: None,
        }
        .into(),
    ]
}

fn open(nodes: Vec<TreeNode>, cx: &mut TestAppContext) -> Shell {
    let prepare = |sample: &crate::sample::Sample| sample.set(TREE, TOP, Answer::Nodes(nodes));
    harness::open(contributions(), prepare, cx)
}

/// The buttons in the title of the window, by their commands: the label a screen reader says and whether
/// the button is inactive.
fn buttons(shell: &Shell, cx: &mut TestAppContext) -> Vec<(String, bool)> {
    shell.update(cx, |window, _| {
        let Some(bar) = window.try_find(ACTIONS_ID) else {
            return Vec::new();
        };
        assert!(bar.visible(), "the buttons are seen");
        let buttons = window
            .within(ACTIONS_ID)
            .find_all_by_role(gpui_kit::Role::Button);
        let buttons = buttons.into_iter().map(|button| {
            let label = button.label().unwrap_or_default().to_owned();
            (label, button.disabled() == Some(true))
        });
        buttons.collect()
    })
}

fn click_button(shell: &Shell, command: &str, cx: &mut TestAppContext) {
    shell.update(cx, |window, cx| {
        window.click(tool_window_action_id(command), cx)
    });
    shell.settle(cx);
}

fn click_row(shell: &Shell, label: &str, cx: &mut TestAppContext) {
    let center = shell.row(TREE, label, cx).bounds().center();
    shell.update(cx, |window, cx| {
        window.click_at(MAIN_WINDOW_ID, point(center.x, center.y), cx)
    });
    shell.settle(cx);
}

/// UI-2: the buttons of the window are its commands with their icons and titles; a command that no plugin
/// has has no button; the one that takes the selected node is inactive while nothing is selected, the one that
/// does not take it is active. A click runs the command with the node and gives the window the focus.
#[gpui_kit::test]
fn ui2_the_buttons_in_the_title_of_a_window_run_their_commands_with_the_selected_node(
    cx: &mut TestAppContext,
) {
    let shell = open(vec![TreeNode::new("a", "a"), TreeNode::new("b", "b")], cx);
    assert_eq!(shell.rows(TREE, cx), ["a", "b"]);
    assert_eq!(
        buttons(&shell, cx),
        [
            ("Run the Sample Node".to_owned(), true),
            ("Reload the Sample".to_owned(), false),
        ]
    );
    // Inactive: nothing happens.
    click_button(&shell, RUN, cx);
    assert_eq!(shell.sample.take_commands(), [""; 0]);
    click_button(&shell, RELOAD, cx);
    assert_eq!(shell.sample.take_commands(), [RELOAD]);
    assert!(shell.is_focused(TREE, cx), "the window has the focus");

    click_row(&shell, "b", cx);
    assert_eq!(
        buttons(&shell, cx)[0],
        ("Run the Sample Node".to_owned(), false)
    );
    click_button(&shell, RUN, cx);
    assert_eq!(shell.sample.take_commands(), ["sample.run b"]);

    // The focus elsewhere: the button is the window's, it runs as there.
    let editor_area = shell.update(cx, |_, cx| {
        shell.main_window.read(cx).editor_area().focus_handle(cx)
    });
    shell.update(cx, |window, cx| window.focus(&editor_area, cx));
    shell.settle(cx);
    assert!(!shell.is_focused(TREE, cx));
    assert!(!buttons(&shell, cx)[0].1);
    click_button(&shell, RUN, cx);
    assert_eq!(shell.sample.take_commands(), ["sample.run b"]);
}

/// UI-2: the same command by its keys and from Find Action, while the focus is in the window, gets the same
/// node; another one when the selection moves.
#[gpui_kit::test]
fn ui2_a_command_with_an_element_gets_the_selected_node_by_its_keys_and_from_find_action(
    cx: &mut TestAppContext,
) {
    let shell = open(vec![TreeNode::new("a", "a"), TreeNode::new("b", "b")], cx);
    click_row(&shell, "a", cx);
    shell.press(&["alt-r"], cx);
    assert_eq!(shell.sample.take_commands(), ["sample.run a"]);
    shell.press(&["down"], cx);
    shell.press(&["alt-r"], cx);
    assert_eq!(shell.sample.take_commands(), ["sample.run b"]);

    shell.press(&["cmd-shift-a"], cx);
    assert!(shell.update(cx, |window, _| window.try_find(FIND_ACTION_ID).is_some()));
    shell.update(cx, |window, cx| window.input("Run the Sample Node", cx));
    shell.settle(cx);
    shell.press(&["enter"], cx);
    assert_eq!(shell.sample.take_commands(), ["sample.run b"]);
}

/// UI-2: a node that is busy shows the mark instead of its icon, and a screen reader hears it after its
/// label; the other nodes keep their icons.
#[gpui_kit::test]
fn ui2_a_busy_node_shows_that_it_is_and_says_so(cx: &mut TestAppContext) {
    let icon = Some(Icon::Action(ActionIcon::Script));
    let nodes = vec![
        TreeNode {
            icon: icon.clone(),
            busy: true,
            ..TreeNode::new("build", "build")
        },
        TreeNode {
            icon,
            ..TreeNode::new("test", "test")
        },
    ];
    let shell = open(nodes, cx);
    let (marks, descriptions) = shell.update(cx, |window, _| {
        let panel = window.within(tool_window_element_id(TREE));
        let marks = panel.find_all(BUSY_ID).len();
        let rows = panel.find_all_by_role(gpui_kit::Role::TreeItem);
        let rows = rows.into_iter().map(|row| {
            let label = row.label().unwrap_or_default().to_owned();
            (label, row.description().map(str::to_owned))
        });
        (marks, rows.collect::<Vec<_>>())
    });
    assert_eq!(marks, 1, "one mark, in place of the icon of build");
    assert_eq!(
        descriptions,
        [
            ("build".to_owned(), Some("In progress".to_owned())),
            ("test".to_owned(), None),
        ]
    );
    let mark = shell.update(cx, |window, _| {
        window
            .within(tool_window_element_id(TREE))
            .find(BUSY_ID)
            .bounds()
    });
    let row = shell.row(TREE, "build", cx).bounds();
    assert!(row.contains(&mark.center()), "{mark:?} in {row:?}");
    assert!(mark.size.width > px(0.));
}

//! UI-11: the title of a tool window — its name, the buttons of its actions and the button Hide, in place of the
//! tabs of the windows of its side — and the three looks of the buttons at the edges (docs/decisions/0138).

use std::{cell::RefCell, rc::Rc};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    ElementId, Focusable as _, Role, TestAppContext, px,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_core::{
    Keys,
    api::{
        icons::{ActionIcon, Icon},
        keymap::KeyBinding,
        manifest::Contribution,
        tool_windows::{ContentKind, Dock, ToolWindow, WindowAction},
    },
};
use webcyclone_ui::{
    FIND_ACTION, FIND_ACTION_ID, HIDE_ACTIVE_TOOL_WINDOW, HIDE_ALL_TOOL_WINDOWS, PlaceState,
    SHRINK_TOOL_WINDOW, STRETCH_TOOL_WINDOW, TITLE_ICON_ID,
    look::{ICON_SIZE, TITLE_BUTTON},
    minimize_button_id,
    stripes::Look,
    stripes::tool_window_button_id,
    stripes::tooltip_text,
    tool_window_action_id, tool_window_name_id, tool_window_title_id,
};

use crate::{
    harness::{self, Shell},
    sample::{self, LIST, TEXT, TREE, list, text, toggled, tool_window, tree},
};

const SIDES: [Dock; 3] = [Dock::Left, Dock::Right, Dock::Bottom];

/// The window a side has first: in front of it at the start.
fn first(dock: Dock) -> ToolWindow {
    toggled(match dock {
        Dock::Left => tree(),
        Dock::Right => list(),
        Dock::Bottom => text(),
    })
}

/// The window a side gets second: behind the first one at the start.
fn second(dock: Dock) -> ToolWindow {
    let name = match dock {
        Dock::Left => "second-left",
        Dock::Right => "second-right",
        Dock::Bottom => "second-bottom",
    };
    toggled(tool_window(
        &format!("sample.{name}"),
        dock,
        ContentKind::Text,
    ))
}

fn title_of(window: &ToolWindow) -> &'static str {
    match window.id.as_str() {
        TREE => "Sample Tree",
        LIST => "Sample List",
        TEXT => "Sample Text",
        "sample.second-left" => "Second on the Left",
        "sample.second-right" => "Second on the Right",
        "sample.second-bottom" => "Second at the Bottom",
        other => panic!("{other}"),
    }
}

/// The windows in a project with a file open in an editor, which has the focus.
fn open(test: &str, contributions: Vec<Contribution>, cx: &mut TestAppContext) -> Shell {
    let shell = harness::open_project(test, contributions, |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell
}

fn windows(windows: impl IntoIterator<Item = ToolWindow>) -> Vec<Contribution> {
    windows.into_iter().map(Into::into).collect()
}

fn find(shell: &Shell, id: impl Into<ElementId>, cx: &mut TestAppContext) -> ElementSnapshot {
    let id = id.into();
    shell.update(cx, |window, _| window.find(id))
}

fn try_find(
    shell: &Shell,
    id: impl Into<ElementId>,
    cx: &mut TestAppContext,
) -> Option<ElementSnapshot> {
    let id = id.into();
    let found = shell.update(cx, |window, _| window.try_find(id));
    found.filter(ElementSnapshot::visible)
}

fn click(shell: &Shell, id: impl Into<ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    shell.update(cx, |window, cx| window.click(id, cx));
    shell.settle(cx);
}

/// The tabs on the screen: the ones of the editors only.
fn tabs(shell: &Shell, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
    let mut tabs = shell.update(cx, |window, _| window.find_all_by_role(Role::Tab));
    tabs.retain(ElementSnapshot::visible);
    tabs
}

fn place(shell: &Shell, dock: Dock, cx: &mut TestAppContext) -> PlaceState {
    let places = cx.update(|cx| shell.main_window.read(cx).place_states(cx));
    let mut places = places.into_iter();
    places
        .find(|place| place.location == dock)
        .expect("a place")
}

fn looks(shell: &Shell, cx: &mut TestAppContext) -> Vec<(String, Look)> {
    cx.update(|cx| shell.main_window.read(cx).stripe_looks())
}

fn look(shell: &Shell, id: &str, cx: &mut TestAppContext) -> Look {
    let looks = looks(shell, cx).into_iter();
    let mut looks = looks.filter(|(window, _)| window == id);
    looks.next().expect("a button").1
}

/// The windows whose buttons have the accent: one at most.
fn focused(shell: &Shell, cx: &mut TestAppContext) -> Vec<String> {
    let looks = looks(shell, cx).into_iter();
    let focused = looks.filter(|(_, look)| *look == Look::Focused);
    focused.map(|(id, _)| id).collect()
}

fn editor_has_focus(shell: &Shell, cx: &mut TestAppContext) -> bool {
    let tab = shell.tab("a.ts", cx).expect("it is open");
    shell.update(cx, |window, cx| {
        let editor = tab.read(cx).editor().read(cx);
        editor.focus_handle(cx).is_focused(window)
    })
}

fn focus_editor(shell: &Shell, cx: &mut TestAppContext) {
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    assert!(editor_has_focus(shell, cx));
}

/// On each side, with one window and with two: the title above the place has the name of the window in front, a
/// heading for assistive technology, and nothing of the other window of the side. There are no tabs of tool
/// windows: the tabs on the screen are the one of the editor.
#[gpui_kit::test]
fn ui11_the_title_of_each_side_names_the_window_in_front_without_tabs(cx: &mut TestAppContext) {
    let shell = open("title-names", windows(SIDES.map(first)), cx);
    // The only tab is the one of the editor, in the editor area.
    let only_the_editor = |shell: &Shell, cx: &mut TestAppContext| {
        let tabs = tabs(shell, cx);
        assert_eq!(tabs.len(), 1, "no tabs of tool windows: {tabs:?}");
        let editor_area = ElementId::Name("editor-area".into());
        assert!(tabs[0].path().contains(&editor_area), "{tabs:?}");
    };
    for dock in SIDES {
        let window = first(dock);
        let name = find(&shell, tool_window_name_id(&window.id), cx);
        assert_eq!(name.role(), Some(Role::Heading), "{dock:?}");
        assert_eq!(name.label(), Some(title_of(&window)), "{dock:?}");
        let title = find(&shell, tool_window_title_id(&window.id), cx).bounds();
        let panel = shell.panel(&window.id, cx).expect("shown").bounds();
        assert!(title.contains(&name.bounds().center()), "{dock:?}");
        assert_eq!(
            (title.left(), title.right(), title.bottom()),
            (panel.left(), panel.right(), panel.top()),
            "{dock:?}: the title is right above the window"
        );
    }
    only_the_editor(&shell, cx);

    let shell = open(
        "title-names-two",
        windows(SIDES.map(first).into_iter().chain(SIDES.map(second))),
        cx,
    );
    for dock in SIDES {
        let (front, behind) = (first(dock), second(dock));
        let name = find(&shell, tool_window_name_id(&front.id), cx);
        assert_eq!(name.label(), Some(title_of(&front)), "{dock:?}");
        assert!(try_find(&shell, tool_window_name_id(&behind.id), cx).is_none());
        // Its title is nowhere but on its button at the edge.
        let all = shell.update(cx, |window, _| window.find_all_by_label(title_of(&behind)));
        let roles: Vec<_> = all
            .iter()
            .filter(|element| element.visible())
            .map(ElementSnapshot::role)
            .collect();
        assert_eq!(roles, [Some(Role::Button)], "{dock:?}");
        only_the_editor(&shell, cx);

        // The other window to the front, by its button.
        click(&shell, tool_window_button_id(&behind.id), cx);
        assert!(shell.panel(&behind.id, cx).is_some(), "{dock:?}");
        let name = find(&shell, tool_window_name_id(&behind.id), cx);
        assert_eq!(name.label(), Some(title_of(&behind)), "{dock:?}");
        assert!(try_find(&shell, tool_window_name_id(&front.id), cx).is_none());
        only_the_editor(&shell, cx);
        click(&shell, tool_window_button_id(&front.id), cx);
        let name = find(&shell, tool_window_name_id(&front.id), cx);
        assert_eq!(name.label(), Some(title_of(&front)), "{dock:?}");
    }
}

const ONE: &str = "sample.act-one";
const TWO: &str = "sample.act-two";

/// A window on the left with a long title and two buttons of actions.
fn with_actions() -> Vec<Contribution> {
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        title_key: "tool_windows.long".into(),
        actions: vec![
            action(ONE, ActionIcon::Refresh),
            action(TWO, ActionIcon::Run),
        ],
        ..toggled(tool_window("sample.long", Dock::Left, ContentKind::Text))
    };
    vec![
        window.into(),
        sample::command(ONE.into()),
        sample::command(TWO.into()),
    ]
}

/// The buttons of the actions come after the name, the button Hide last, at the end of the title; in a place as
/// narrow as it gets the name is cut and the buttons are whole. Hide says what it does and its keys.
#[gpui_kit::test]
fn ui11_the_title_has_the_actions_and_hide_last_and_cuts_a_long_name(cx: &mut TestAppContext) {
    let shell = open("title-actions", with_actions(), cx);
    let id = "sample.long";
    let check = |shell: &Shell, cx: &mut TestAppContext| {
        let title = find(shell, tool_window_title_id(id), cx).bounds();
        let name = find(shell, tool_window_name_id(id), cx);
        let one = find(shell, tool_window_action_id(ONE), cx).bounds();
        let two = find(shell, tool_window_action_id(TWO), cx).bounds();
        let hide = find(shell, minimize_button_id(id), cx).bounds();
        assert_eq!(
            name.label(),
            Some("A Sample Window Whose Title Is Much Longer Than Its Place Is Wide")
        );
        let name = name.bounds();
        assert!(
            name.left() >= title.left() && name.right() <= one.left(),
            "{name:?} {one:?}"
        );
        assert!(
            one.right() <= two.left() && two.right() <= hide.left(),
            "{one:?} {two:?} {hide:?}"
        );
        for button in [one, two, hide] {
            assert!(
                button.left() >= title.left()
                    && button.right() <= title.right()
                    && button.top() >= title.top()
                    && button.bottom() <= title.bottom(),
                "whole: {button:?} in {title:?}"
            );
            assert!(button.size.width > px(10.), "{button:?}");
        }
        assert!(
            title.right() - hide.right() < px(8.),
            "last: {hide:?} {title:?}"
        );
        name
    };
    let wide = check(&shell, cx);
    shell.focus(id, cx);
    for _ in 0..100 {
        shell.command(SHRINK_TOOL_WINDOW, cx);
    }
    let narrow = check(&shell, cx);
    assert!(narrow.size.width < wide.size.width, "{narrow:?} {wide:?}");

    let hide = find(&shell, minimize_button_id(id), cx);
    assert_eq!(hide.role(), Some(Role::Button));
    assert_eq!(hide.label(), Some("Hide"));
    let keys = Keys::parse("shift-escape").unwrap();
    assert_eq!(
        hide.description(),
        Some(tooltip_text("Hide", Some(&keys)).as_str())
    );
}

/// UI-14, UI-18: a button of the title, Hide too, is a square of `look::TITLE_BUTTON` with its icon of
/// `look::ICON_SIZE` — the size of the icon of a row, which the pictures of the reference are made for — in its middle,
/// in a wide place and in one as narrow as it gets.
#[gpui_kit::test]
fn ui14_ui18_the_buttons_of_the_title_have_the_icons_of_a_row(cx: &mut TestAppContext) {
    let shell = open("title-icons", with_actions(), cx);
    let id = "sample.long";
    let check = |shell: &Shell, cx: &mut TestAppContext| {
        let title = find(shell, tool_window_title_id(id), cx).bounds();
        let buttons = [
            tool_window_action_id(ONE),
            tool_window_action_id(TWO),
            minimize_button_id(id),
        ];
        for button_id in buttons {
            let (button, icon) = shell.update(cx, |window, _| {
                let button = window.find(button_id.clone()).bounds();
                let icon = window
                    .within(button_id.clone())
                    .find(TITLE_ICON_ID)
                    .bounds();
                (button, icon)
            });
            assert_eq!(
                (button.size.width, button.size.height),
                (TITLE_BUTTON, TITLE_BUTTON),
                "{button_id:?}"
            );
            assert_eq!(
                (icon.size.width, icon.size.height),
                (ICON_SIZE, ICON_SIZE),
                "{button_id:?}"
            );
            assert_eq!(
                icon.center(),
                button.center(),
                "{button_id:?}: in the middle"
            );
            // The title has a line of 1 pixel under it.
            let off = f32::from(button.center().y - title.center().y).abs();
            assert!(
                off <= 1.,
                "{button_id:?}: {button:?} in the middle of {title:?}"
            );
        }
    };
    check(&shell, cx);
    shell.focus(id, cx);
    for _ in 0..100 {
        shell.command(SHRINK_TOOL_WINDOW, cx);
    }
    check(&shell, cx);
}

/// On each side, with the focus in the editor and in the window: Hide closes the place, the focus is in the editor
/// and the other places stay as they are; the button of the window at the edge shows it again in front of its
/// place, with the size the place had.
#[gpui_kit::test]
fn ui11_hide_closes_the_place_and_the_button_brings_the_window_back_as_it_was(
    cx: &mut TestAppContext,
) {
    let all = SIDES.map(first).into_iter().chain(SIDES.map(second));
    let shell = open("title-hide", windows(all), cx);
    for dock in SIDES {
        // The second window in front, in a place of another size than the one it has at first.
        let window = second(dock).id;
        click(&shell, tool_window_button_id(&window), cx);
        assert!(shell.is_focused(&window, cx), "{dock:?}");
        shell.command(STRETCH_TOOL_WINDOW, cx);
        for focus_in_window in [false, true] {
            match focus_in_window {
                true => shell.focus(&window, cx),
                false => focus_editor(&shell, cx),
            }
            let before = place(&shell, dock, cx);
            assert!(before.is_open, "{dock:?}");
            assert_eq!(before.front.as_deref(), Some(window.as_str()), "{dock:?}");
            let others = |shell: &Shell, cx: &mut TestAppContext| {
                let others = SIDES.into_iter().filter(|other| *other != dock);
                others
                    .map(|other| place(shell, other, cx))
                    .collect::<Vec<_>>()
            };
            let others_before = others(&shell, cx);

            click(&shell, minimize_button_id(&window), cx);
            let hidden = place(&shell, dock, cx);
            assert!(!hidden.is_open, "{dock:?} {focus_in_window}");
            assert!(shell.panel(&window, cx).is_none(), "{dock:?}");
            assert!(try_find(&shell, tool_window_title_id(&window), cx).is_none());
            assert!(editor_has_focus(&shell, cx), "{dock:?} {focus_in_window}");
            assert_eq!(
                others(&shell, cx),
                others_before,
                "{dock:?}: the other places stay"
            );

            click(&shell, tool_window_button_id(&window), cx);
            assert_eq!(
                place(&shell, dock, cx),
                before,
                "{dock:?} {focus_in_window}"
            );
            assert!(shell.is_focused(&window, cx), "{dock:?}");
        }
    }
}

/// Hide runs the command Hide Active Tool Window of the registry, as its keys do in the window (UI-4): the window
/// of the button is made the active one, so it is hidden also when another window had the focus last. It ends
/// the same as the command run with the focus in the window.
#[gpui_kit::test]
fn ui11_hide_runs_the_command_hide_active_tool_window(cx: &mut TestAppContext) {
    let shell = open("title-command", windows(SIDES.map(first)), cx);
    let ran = Rc::new(RefCell::new(Vec::<String>::new()));
    cx.update(|cx| {
        let ran = ran.clone();
        webcyclone_ui::commands::on_run(move |id, _| ran.borrow_mut().push(id.to_owned()), cx);
    });
    for dock in SIDES {
        let window = first(dock).id;
        // Another window had the focus last; now the editor has it.
        let other_dock = if dock == Dock::Left {
            Dock::Bottom
        } else {
            Dock::Left
        };
        shell.focus(&first(other_dock).id, cx);
        focus_editor(&shell, cx);
        ran.borrow_mut().clear();
        click(&shell, minimize_button_id(&window), cx);
        assert_eq!(*ran.borrow(), [HIDE_ACTIVE_TOOL_WINDOW], "{dock:?}");
        let by_button = cx.update(|cx| shell.main_window.read(cx).place_states(cx));
        assert!(!place(&shell, dock, cx).is_open, "{dock:?}");
        assert!(place(&shell, other_dock, cx).is_open, "{dock:?}");

        click(&shell, tool_window_button_id(&window), cx);
        shell.focus(&window, cx);
        shell.command(HIDE_ACTIVE_TOOL_WINDOW, cx);
        let by_command = cx.update(|cx| shell.main_window.read(cx).place_states(cx));
        assert_eq!(by_button, by_command, "{dock:?}");
        assert!(editor_has_focus(&shell, cx), "{dock:?}");
        click(&shell, tool_window_button_id(&window), cx);
    }
}

/// The button of a hidden window has no background, the one of a window that is shown without the focus the muted
/// one, the one of the window with the focus the accent; one at most has it. Assistive technology hears "pressed"
/// for a shown window with the focus in it or not: the accent is only a look.
#[gpui_kit::test]
fn ui11_the_button_of_a_window_has_three_looks(cx: &mut TestAppContext) {
    let all = SIDES.map(first).into_iter().chain([second(Dock::Left)]);
    let shell = open("title-looks", windows(all), cx);
    let behind = second(Dock::Left).id;
    let state = |shell: &Shell, id: &str, cx: &mut TestAppContext| {
        let button = find(shell, tool_window_button_id(id), cx);
        (look(shell, id, cx), button.checked())
    };
    let shown = (Look::Shown, Some(true));
    let hidden = (Look::Hidden, Some(false));
    let with_focus = (Look::Focused, Some(true));
    assert_eq!(state(&shell, TREE, cx), shown, "the focus is in the editor");
    assert_eq!(state(&shell, &behind, cx), hidden, "behind the tree");
    assert_eq!(state(&shell, LIST, cx), shown);
    assert_eq!(state(&shell, TEXT, cx), shown);
    assert!(focused(&shell, cx).is_empty());

    for id in [TREE, LIST, TEXT, behind.as_str()] {
        shell.focus(id, cx);
        if id == behind {
            // A hidden window with the focus is still hidden.
            assert_eq!(state(&shell, id, cx), hidden);
            assert!(focused(&shell, cx).is_empty());
            continue;
        }
        assert_eq!(state(&shell, id, cx), with_focus, "{id}");
        assert_eq!(focused(&shell, cx), [id], "one at most");
        for other in [TREE, LIST, TEXT].into_iter().filter(|other| *other != id) {
            assert_eq!(state(&shell, other, cx), shown, "{id}: {other}");
        }
    }
    shell.command(HIDE_ALL_TOOL_WINDOWS, cx);
    for id in [TREE, LIST, TEXT, behind.as_str()] {
        assert_eq!(state(&shell, id, cx), hidden, "{id}");
    }
}

/// The look follows the focus by itself, without a click or a command: the focus is moved and one frame is drawn,
/// not one asked for. From the window to the editor the button turns muted, back it has the accent again, and so
/// between windows of different sides; with the focus in a palette no button has it.
#[gpui_kit::test]
fn ui11_the_look_follows_the_focus_without_a_click(cx: &mut TestAppContext) {
    let shell = open("title-focus", windows(SIDES.map(first)), cx);
    let tab = shell.tab("a.ts", cx).expect("it is open");
    let move_focus = |shell: &Shell, to: Option<&str>, cx: &mut TestAppContext| {
        shell.update(cx, |window, cx| {
            let handle = match to {
                Some(id) => {
                    let main_window = shell.main_window.read(cx);
                    let panel = main_window.tool_window(id, cx).expect("contributed");
                    panel.read(cx).focus_handle(cx)
                }
                None => tab.read(cx).editor().read(cx).focus_handle(cx),
            };
            window.focus(&handle, cx);
        });
        // One frame, as the system draws it: no refresh asked for by the test.
        shell.update(cx, |window, cx| window.draw(cx).clear(cx));
    };
    let steps = [
        Some(TREE),
        None,
        Some(TREE),
        Some(LIST),
        Some(TEXT),
        Some(TREE),
        None,
    ];
    for to in steps {
        move_focus(&shell, to, cx);
        let expected: Vec<String> = to.iter().map(|id| id.to_string()).collect();
        assert_eq!(focused(&shell, cx), expected, "{to:?}");
        for id in [TREE, LIST, TEXT] {
            let look = look(&shell, id, cx);
            match Some(id) == to {
                true => assert_eq!(look, Look::Focused, "{to:?}"),
                false => assert_eq!(look, Look::Shown, "{to:?}: {id}"),
            }
        }
    }
    shell.focus(LIST, cx);
    assert_eq!(focused(&shell, cx), [LIST]);
    shell.command(FIND_ACTION, cx);
    assert!(
        try_find(&shell, FIND_ACTION_ID, cx).is_some(),
        "the palette is open"
    );
    assert!(
        focused(&shell, cx).is_empty(),
        "the focus is in the palette"
    );
    assert_eq!(look(&shell, LIST, cx), Look::Shown);
}

/// Every window of every side is reached: by its button, by its command and by its keys, from the editor and from
/// another window of its side, and it is in front, with the focus, its name in the title.
#[gpui_kit::test]
fn ui11_every_window_of_a_side_is_reached_by_its_button_its_command_and_its_keys(
    cx: &mut TestAppContext,
) {
    let all: Vec<_> = SIDES
        .map(first)
        .into_iter()
        .chain(SIDES.map(second))
        .collect();
    let mut contributions = windows(all.clone());
    for (number, window) in all.iter().enumerate() {
        let binding = KeyBinding {
            command: window.toggle_command.clone(),
            keys: format!("ctrl-alt-{}", number + 1),
            platforms: Vec::new(),
            context: None,
        };
        contributions.push(binding.into());
    }
    let shell = open("title-reach", contributions, cx);
    let in_front = |shell: &Shell, window: &ToolWindow, how: &str, cx: &mut TestAppContext| {
        assert!(
            shell.panel(&window.id, cx).is_some(),
            "{}: {how}",
            window.id
        );
        assert!(shell.is_focused(&window.id, cx), "{}: {how}", window.id);
        let name = find(shell, tool_window_name_id(&window.id), cx);
        assert_eq!(name.label(), Some(title_of(window)), "{how}");
        assert_eq!(
            focused(shell, cx),
            std::slice::from_ref(&window.id),
            "{how}"
        );
    };
    for from_editor in [true, false] {
        for (number, window) in all.iter().enumerate() {
            let hide = |shell: &Shell, cx: &mut TestAppContext| match from_editor {
                true => focus_editor(shell, cx),
                false => {
                    // From the other window of the side, in front with the focus.
                    let dock = window.location;
                    let other = match first(dock).id == window.id {
                        true => second(dock),
                        false => first(dock),
                    };
                    click(shell, tool_window_button_id(&other.id), cx);
                    if !shell.is_focused(&other.id, cx) {
                        click(shell, tool_window_button_id(&other.id), cx);
                    }
                    assert!(shell.is_focused(&other.id, cx));
                }
            };
            hide(&shell, cx);
            click(&shell, tool_window_button_id(&window.id), cx);
            in_front(&shell, window, "the button", cx);
            hide(&shell, cx);
            shell.command(&window.toggle_command, cx);
            in_front(&shell, window, "the command", cx);
            hide(&shell, cx);
            shell.press(&[format!("ctrl-alt-{}", number + 1).as_str()], cx);
            in_front(&shell, window, "the keys", cx);
        }
    }
}

//! The status bar (UI-7) and the notifications of plugins (PL-9): what the document of the editor says,
//! the items and the notifications of a plugin through the services of the host.

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::api::{
    diagnostics::Severity,
    manifest::Contribution,
    notifications::{Notification, NotificationAction, Notifications as _},
    status_bar::{Side, Status, StatusBar as _, StatusItem, StatusLevel},
    texts::{Message, MessageArgument},
};
use webcyclone_ui::{
    NEXT_SPLIT, SPLIT_AND_MOVE_RIGHT,
    notification_cards::{notification_action_id, notification_close_id, notification_id},
    status_bar::{BUSY_ID, CARET_ID, ENCODING_ID, LINE_BREAKS_ID, status_item_id},
};

use crate::{
    harness::{self, Shell},
    sample,
};

impl Shell {
    fn element(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        cx: &mut TestAppContext,
    ) -> Option<ElementSnapshot> {
        let id = id.into();
        self.update(cx, |window, _| window.try_find(id))
    }

    fn label_of(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        cx: &mut TestAppContext,
    ) -> Option<String> {
        let element = self.element(id, cx)?;
        Some(element.label().unwrap_or_default().to_owned())
    }

    /// The items of the core: caret, line breaks, encoding.
    fn document_status(&self, cx: &mut TestAppContext) -> [Option<String>; 3] {
        [CARET_ID, LINE_BREAKS_ID, ENCODING_ID].map(|id| self.label_of(id, cx))
    }

    fn write_and_open(&self, name: &str, bytes: &[u8], cx: &mut TestAppContext) {
        std::fs::write(self.project.join(name), bytes).unwrap();
        self.run("editor.open-file", "path", name, cx).unwrap();
    }
}

fn status(caret: &str, line_breaks: &str, encoding: &str) -> [Option<String>; 3] {
    [caret, line_breaks, encoding].map(|text| Some(text.to_owned()))
}

/// UI-7: the line and the column of the caret from 1, the column in UTF-16 units as the contract counts;
/// what is selected; how many carets there are; the encoding and the line breaks of the file.
#[gpui_kit::test]
fn ui7_the_status_bar_shows_the_caret_the_encoding_and_the_line_breaks(cx: &mut TestAppContext) {
    let shell = harness::open_project("status-caret", Vec::new(), |_| {}, cx);
    assert_eq!(shell.document_status(cx), [None, None, None], "no document");

    shell.write_and_open("a.ts", "\u{feff}let a;\r\nlet bb;\r\n".as_bytes(), cx);
    assert_eq!(
        shell.document_status(cx),
        status("1:1", "CRLF", "UTF-8 with BOM")
    );
    shell.press(&["down", "right", "right"], cx);
    assert_eq!(shell.document_status(cx)[0].as_deref(), Some("2:3"));
    shell.press(&["shift-right"], cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("2:4 (1 char)")
    );
    shell.press(&["shift-right", "shift-right"], cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("2:6 (3 chars)")
    );
    let tab = shell.tab("a.ts", cx).unwrap();
    shell.update(cx, |_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.add_selection(0..3, cx));
    });
    shell.settle(cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("2 carets (6 chars)")
    );

    shell.write_and_open("b.ts", "a😀b\n".as_bytes(), cx);
    assert_eq!(shell.document_status(cx), status("1:1", "LF", "UTF-8"));
    shell.press(&["right", "right"], cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("1:4"),
        "😀 is two units"
    );
    shell.press(&["shift-left"], cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("1:2 (1 char)")
    );

    // The other tab again: what it had.
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    assert_eq!(
        shell.document_status(cx),
        status("2 carets (6 chars)", "CRLF", "UTF-8 with BOM")
    );
}

/// UI-7, step 13 of stage 2: the place of the caret is counted when the text or the carets change, not in
/// every frame. The count itself does not grow with the file (`tabs::tests` of the editor).
#[gpui_kit::test]
fn ui7_the_status_bar_counts_again_only_when_the_text_or_the_carets_change(
    cx: &mut TestAppContext,
) {
    let shell = harness::open_project("status-counted", Vec::new(), |_| {}, cx);
    shell.write_and_open("a.ts", "let a;\nlet b;\n".as_bytes(), cx);
    let counted =
        |cx: &mut TestAppContext| shell.update(cx, |_, cx| shell.tabs.read(cx).status_counted());
    assert_eq!(shell.document_status(cx)[0].as_deref(), Some("1:1"));
    let first = counted(cx);
    assert!(first > 0, "counted for the first frame");
    for _ in 0..5 {
        shell.frame(cx);
    }
    assert_eq!(counted(cx), first, "frames without a change count nothing");

    shell.press(&["x"], cx);
    assert_eq!(shell.document_status(cx)[0].as_deref(), Some("1:2"));
    let typed = counted(cx);
    assert!(typed > first, "a letter changes the text");
    shell.frame(cx);
    shell.frame(cx);
    assert_eq!(counted(cx), typed);

    shell.press(&["shift-left"], cx);
    assert_eq!(
        shell.document_status(cx)[0].as_deref(),
        Some("1:1 (1 char)")
    );
    assert!(counted(cx) > typed, "a selection changes the carets");
}

/// UI-7: the bar follows the current tab, also across splits.
#[gpui_kit::test]
fn ui7_the_status_bar_follows_the_current_tab(cx: &mut TestAppContext) {
    let shell = harness::open_project("status-tabs", Vec::new(), |_| {}, cx);
    shell.write_and_open("a.ts", b"a\r\n", cx);
    let utf16 = [0xfe, 0xff, 0x00, b'b', 0x00, b'\n'];
    shell.write_and_open("b.ts", &utf16, cx);
    assert_eq!(shell.document_status(cx), status("1:1", "LF", "UTF-16 BE"));
    shell.command(SPLIT_AND_MOVE_RIGHT, cx);
    assert_eq!(shell.document_status(cx), status("1:1", "LF", "UTF-16 BE"));
    shell.command(NEXT_SPLIT, cx);
    assert_eq!(shell.document_status(cx), status("1:1", "CRLF", "UTF-8"));
    shell.press(&["end"], cx);
    assert_eq!(shell.document_status(cx)[0].as_deref(), Some("1:2"));
    shell.command(NEXT_SPLIT, cx);
    assert_eq!(shell.document_status(cx)[1].as_deref(), Some("LF"));
    shell.command("editor.close-tab", cx);
    assert_eq!(shell.document_status(cx), status("1:2", "CRLF", "UTF-8"));
    shell.command("editor.close-tab", cx);
    assert_eq!(shell.document_status(cx), [None, None, None]);
}

fn status_item(id: &str, side: Side, order: i32) -> Contribution {
    StatusItem {
        id: id.into(),
        side,
        order,
    }
    .into()
}

fn shown(text: Message, level: StatusLevel, command: Option<&str>) -> Status {
    Status {
        text,
        tooltip: Some(Message::new("status.tooltip")),
        level,
        command: command.map(str::to_owned),
        icon: None,
    }
}

/// PL-9, UI-7: the items of a plugin on their side, by their order from the edge, among the ones of the
/// core (10, 20, 30); its text with arguments, busy, pressed: its command.
#[gpui_kit::test]
fn ui7_the_items_of_plugins_are_shown_on_their_side_by_order(cx: &mut TestAppContext) {
    let contributions = vec![
        status_item("sample.server", Side::Right, 15),
        status_item("sample.far", Side::Right, 40),
        status_item("sample.left", Side::Left, 5),
        sample::command("sample.status-click".into()),
    ];
    let shell = harness::open_project("status-items", contributions, |_| {}, cx);
    shell.write_and_open("a.ts", b"let a;\n", cx);
    assert!(
        shell.element(status_item_id("sample.server"), cx).is_none(),
        "nothing yet"
    );

    let starting = Message::new("status.server").with("state", "starting");
    let update = |id: &str, status| shell.status_items.update(id.into(), status).unwrap();
    update(
        "sample.server",
        Some(shown(
            starting,
            StatusLevel::Busy,
            Some("sample.status-click"),
        )),
    );
    update(
        "sample.far",
        Some(shown(Message::new("status.far"), StatusLevel::Normal, None)),
    );
    update(
        "sample.left",
        Some(shown(
            Message::new("status.left"),
            StatusLevel::Warning,
            None,
        )),
    );
    shell.settle(cx);
    let server = shell
        .element(status_item_id("sample.server"), cx)
        .expect("shown");
    assert_eq!(server.label(), Some("Server: starting"));
    let busy = shell.update(cx, |window, _| {
        window
            .within(status_item_id("sample.server"))
            .try_find(BUSY_ID)
    });
    assert!(busy.is_some(), "it says that it is busy");

    let left_of = |id: gpui_kit::SharedString, cx: &mut TestAppContext| {
        let element = shell
            .element(id.clone(), cx)
            .unwrap_or_else(|| panic!("{id}"));
        f32::from(element.bounds().left())
    };
    let order = [
        status_item_id("sample.far"),
        CARET_ID.into(),
        LINE_BREAKS_ID.into(),
        status_item_id("sample.server"),
        ENCODING_ID.into(),
    ];
    let lefts: Vec<_> = order.into_iter().map(|id| left_of(id, cx)).collect();
    assert!(lefts.is_sorted(), "from the right edge by order: {lefts:?}");
    let left = left_of(status_item_id("sample.left"), cx);
    assert!(left < lefts[0], "on the left side");

    // Pressed: its command; updated: in place; hidden: gone.
    shell.update(cx, |window, cx| {
        window.click(status_item_id("sample.server"), cx)
    });
    shell.settle(cx);
    assert_eq!(shell.sample.take_commands(), ["sample.status-click"]);
    let ready = Message::new("status.server").with("state", "ready");
    update(
        "sample.server",
        Some(shown(ready, StatusLevel::Normal, None)),
    );
    shell.settle(cx);
    assert_eq!(
        shell
            .label_of(status_item_id("sample.server"), cx)
            .as_deref(),
        Some("Server: ready")
    );
    let busy = shell.update(cx, |window, _| {
        window
            .within(status_item_id("sample.server"))
            .try_find(BUSY_ID)
    });
    assert!(busy.is_none());
    update("sample.far", None);
    shell.settle(cx);
    assert!(shell.element(status_item_id("sample.far"), cx).is_none());

    // The plugin goes, its items with it; the ones of the core stay.
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert!(shell.element(status_item_id("sample.server"), cx).is_none());
    assert!(shell.element(status_item_id("sample.left"), cx).is_none());
    assert!(shell.element(CARET_ID, cx).is_some());
}

fn notification(id: &str, text_key: &str, actions: &[(&str, &str)]) -> Contribution {
    Notification {
        id: id.into(),
        severity: Severity::Warning,
        text_key: text_key.into(),
        actions: actions
            .iter()
            .map(|(title_key, command)| NotificationAction {
                title_key: (*title_key).into(),
                command: (*command).into(),
            })
            .collect(),
    }
    .into()
}

fn language(name: &str) -> Vec<MessageArgument> {
    vec![MessageArgument {
        name: "language".into(),
        value: name.into(),
    }]
}

/// PL-9: several notifications at once, in the order they came; a button runs its command and hides its
/// notification, the cross only hides it; shown again, it changes in place.
#[gpui_kit::test]
fn pl9_notifications_are_shown_with_buttons_that_run_commands(cx: &mut TestAppContext) {
    let contributions = vec![
        notification(
            "sample.missing",
            "notices.missing",
            &[
                ("notices.install", "sample.install"),
                ("notices.trust", "sample.trust"),
            ],
        ),
        notification("sample.other", "notices.other", &[]),
        sample::command("sample.install".into()),
        sample::command("sample.trust".into()),
    ];
    let shell = harness::open(contributions, |_| {}, cx);
    let show = |id: &str, arguments| shell.notifications.show(id.into(), arguments).unwrap();
    show("sample.missing", language("TypeScript"));
    show("sample.other", Vec::new());
    shell.settle(cx);
    let missing = shell
        .element(notification_id("sample.missing"), cx)
        .expect("shown");
    let other = shell
        .element(notification_id("sample.other"), cx)
        .expect("shown");
    assert_eq!(
        missing.label(),
        Some("The server for TypeScript is missing")
    );
    assert_eq!(other.label(), Some("Something else"));
    assert!(
        missing.bounds().top() < other.bounds().top(),
        "the later one lower"
    );
    let buttons =
        [0, 1].map(|index| shell.label_of(notification_action_id("sample.missing", index), cx));
    assert_eq!(
        buttons,
        [
            Some("Install".to_owned()),
            Some("Trust the Project".to_owned())
        ]
    );
    assert!(
        shell
            .element(notification_action_id("sample.other", 0), cx)
            .is_none()
    );

    // Shown again: the same card, other words.
    show("sample.missing", language("JavaScript"));
    shell.settle(cx);
    assert_eq!(
        shell
            .label_of(notification_id("sample.missing"), cx)
            .as_deref(),
        Some("The server for JavaScript is missing")
    );

    shell.update(cx, |window, cx| {
        window.click(notification_action_id("sample.missing", 1), cx)
    });
    shell.settle(cx);
    assert_eq!(shell.sample.take_commands(), ["sample.trust"]);
    assert!(
        shell
            .element(notification_id("sample.missing"), cx)
            .is_none(),
        "hidden"
    );
    assert!(shell.element(notification_id("sample.other"), cx).is_some());

    shell.update(cx, |window, cx| {
        window.click(notification_close_id("sample.other"), cx)
    });
    shell.settle(cx);
    assert!(shell.element(notification_id("sample.other"), cx).is_none());
    assert_eq!(
        shell.sample.take_commands(),
        [""; 0],
        "the cross runs nothing"
    );

    // The plugin goes, its notifications with it.
    show("sample.other", Vec::new());
    shell.settle(cx);
    assert!(shell.element(notification_id("sample.other"), cx).is_some());
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert!(shell.element(notification_id("sample.other"), cx).is_none());
}

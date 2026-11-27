//! A key pressed in a text field inside an editor tab or over it is the field's (ED-3, NAV-4; finding 2 of
//! the review of stage 2, docs/decisions/0029): the text actions work in the field, the document and its
//! undo do not change. Every command of the editor that works on the document and has keys in the default
//! keymap is pressed in every field; `--no-capture` prints who got each key, the table of
//! `docs/plans/stage-2/report-step-13-fixes-2.md`.

use std::{path::Path, sync::Arc};

use gpui_kit::{
    ClipboardItem, Role, TestAppContext,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_core::api::{
    languages::{RenameCheck, RenameTarget},
    text::{Position, Range},
};
use webcyclone_editor::{
    CLOSE_QUESTION_ID, COMPLETE, EditorTabs, FIND_USAGES, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION,
    GO_TO_TYPE_DECLARATION, NEXT_ERROR, OPTIMIZE_IMPORTS, PARAMETER_INFO, PREVIOUS_ERROR,
    QUICK_DOCUMENTATION, REFORMAT, RENAME, REPLACE_FIELD_ID, SHOW_ERROR_DESCRIPTION,
    SHOW_INTENTIONS, SHOW_USAGES,
};

use crate::window::{Fake, Running, with_fake};

const FILE: &str = "src/главная.ts";
const TEXT: &str = "const a = 1;\nlet user = { имя: 1 };\nuser.имя;\nconst b = a;\n";
/// What the user typed above [`TEXT`] and can undo.
const TYPED: &str = "// mine\n";
const CLIPBOARD: &str = "zz-clip";

/// The commands of the language at the caret of the document (`language/assist.rs`).
const LANGUAGE: [&str; 15] = [
    COMPLETE,
    PARAMETER_INFO,
    QUICK_DOCUMENTATION,
    GO_TO_DECLARATION,
    GO_TO_IMPLEMENTATION,
    GO_TO_TYPE_DECLARATION,
    FIND_USAGES,
    SHOW_USAGES,
    RENAME,
    SHOW_INTENTIONS,
    OPTIMIZE_IMPORTS,
    REFORMAT,
    NEXT_ERROR,
    PREVIOUS_ERROR,
    SHOW_ERROR_DESCRIPTION,
];

/// The text actions, which work in a field (`Run::Field` of `crates/editor/src/actions.rs`).
const TEXT_ACTIONS: [&str; 6] = [
    "editor.undo",
    "editor.redo",
    "editor.cut",
    "editor.copy",
    "editor.paste",
    "editor.select-all",
];

/// The actions of the search and Go to Line, which work from the fields of their bars.
const BAR_ACTIONS: [&str; 7] = [
    "editor.find",
    "editor.replace",
    "editor.find-next",
    "editor.find-previous",
    "editor.replace-match",
    "editor.replace-all",
    "editor.go-to-line",
];

/// The fields where the user types, inside the tab of the document and over it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    /// The query of the find panel (Cmd+F).
    Find,
    /// The replacement of the find panel (Cmd+R, then the second field).
    Replace,
    GoToLine,
    /// The new name of Rename, over the text.
    Rename,
    FindAction,
    SearchEverywhere,
    FindInFiles,
    /// The search of the settings window.
    Settings,
}

impl Field {
    /// Of a bar of the tab: the actions of the search work from there.
    fn is_bar(self) -> bool {
        matches!(self, Self::Find | Self::Replace | Self::GoToLine)
    }

    /// Opens the field by the keys of the default keymap, the focus in it.
    fn open(self, running: &Running) {
        match self {
            Self::Find => press_command(running, "editor.find"),
            Self::Replace => {
                press_command(running, "editor.replace");
                running.update(|window, cx| window.click(REPLACE_FIELD_ID, cx));
                running.settle();
            }
            Self::GoToLine => press_command(running, "editor.go-to-line"),
            Self::Rename => press_command(running, RENAME),
            Self::FindAction => press_command(running, webcyclone_ui::FIND_ACTION),
            Self::SearchEverywhere => {
                running.execute(webcyclone_ui::search::GO_TO_FILE, Vec::new())
            }
            Self::FindInFiles => press_command(running, webcyclone_ui::search::FIND_IN_FILES),
            Self::Settings => press_command(running, "ui.open-settings"),
        }
    }
}

fn press_command(running: &Running, command: &str) {
    running.press(&running.shortcut(command));
}

/// The value of the text field that has the focus.
fn value(running: &Running) -> Option<String> {
    running.update(|window, _| {
        let fields = window.find_all_by_role(Role::TextInput);
        let focused = fields.iter().find(|field| field.focused() == Some(true))?;
        Some(focused.value().unwrap_or_default().to_owned())
    })
}

/// What the user sees of the document: its text, its selections, whether it is saved.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    text: String,
    selections: String,
    modified: bool,
}

fn seen(running: &Running) -> Seen {
    let document = running.document(FILE);
    let tab = running.read(|cx| {
        let tabs: &EditorTabs = running.app.tabs.read(cx);
        tabs.tab(FILE).cloned().unwrap()
    });
    running.read(|cx| Seen {
        text: document.read(cx).editor().read(cx).text().to_string(),
        selections: format!("{:?}", tab.read(cx).state(cx).selections),
        modified: document.read(cx).is_modified(),
    })
}

fn clipboard(running: &Running) -> Option<String> {
    running.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

/// The document typed into, with an edit undone that redo makes again, a text on the clipboard and the
/// caret in `user`, where the provider renames; the documents do not save themselves.
fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    *fake.rename_check.lock().unwrap() = Some(RenameCheck::Possible(RenameTarget {
        range: Range::new(Position::new(2, 4), Position::new(2, 8)),
        placeholder: "user".into(),
    }));
    let no_autosave = |_: &Path, config: &Path| {
        let settings = webcyclone_core::Paths::new(config).settings();
        std::fs::write(settings, "[editor]\nautosave = false\n").unwrap();
    };
    let running = Running::start(&[(FILE, TEXT)], no_autosave, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    running.caret_after(FILE, "");
    running.type_text(TYPED);
    running.type_text("x");
    press_command(&running, "editor.undo");
    assert_eq!(running.text(FILE), format!("{TYPED}{TEXT}"));
    running.caret_after(FILE, "let us");
    running.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(CLIPBOARD.into())));
    fake.take_log();
    (running, fake)
}

/// The document still undoes what was typed and redoes what was undone.
fn undo_is_kept(running: &Running) {
    running.caret_after(FILE, "let us");
    press_command(running, "editor.redo");
    assert_eq!(running.text(FILE), format!("{TYPED}x{TEXT}"), "redo");
    press_command(running, "editor.undo");
    assert_eq!(running.text(FILE), format!("{TYPED}{TEXT}"), "undo");
    press_command(running, "editor.undo");
    assert_ne!(
        running.text(FILE),
        format!("{TYPED}{TEXT}"),
        "undo of the typing"
    );
}

/// Undo, redo, select all, copy, cut and paste work in the field; the document stays as it was.
fn text_actions_work_in(field: Field, cx: &TestAppContext) {
    let (running, fake) = started(cx);
    let before = seen(&running);
    field.open(&running);
    fake.take_log();
    let check = |step: &str| {
        assert_eq!(seen(&running), before, "{field:?}, {step}: the document");
    };
    // The field may start with a value of its own, such as the old name: typing replaces what is selected.
    running.type_text("abc");
    let typed = value(&running).unwrap_or_else(|| panic!("{field:?}: no field has the focus"));
    assert!(typed.ends_with("abc"), "{field:?}: {typed:?}");
    running.type_text("d");
    assert_eq!(value(&running), Some(format!("{typed}d")), "{field:?}");
    press_command(&running, "editor.undo");
    check("undo");
    // The field takes back what was typed last; how much is its own affair.
    let undone = value(&running).unwrap_or_else(|| panic!("{field:?}: the field is gone"));
    assert!(
        undone.len() < typed.len() + 1,
        "{field:?}: undo in the field: {undone:?}"
    );
    press_command(&running, "editor.redo");
    check("redo");
    assert_eq!(
        value(&running),
        Some(format!("{typed}d")),
        "{field:?}: redo"
    );
    press_command(&running, "editor.select-all");
    check("select all");
    running.type_text("Q");
    assert_eq!(
        value(&running).as_deref(),
        Some("Q"),
        "{field:?}: select all"
    );
    press_command(&running, "editor.select-all");
    press_command(&running, "editor.copy");
    check("copy");
    assert_eq!(clipboard(&running).as_deref(), Some("Q"), "{field:?}: copy");
    running.type_text("W");
    press_command(&running, "editor.select-all");
    press_command(&running, "editor.cut");
    check("cut");
    assert_eq!(value(&running).as_deref(), Some(""), "{field:?}: cut");
    assert_eq!(clipboard(&running).as_deref(), Some("W"), "{field:?}: cut");
    press_command(&running, "editor.paste");
    check("paste");
    assert_eq!(value(&running).as_deref(), Some("W"), "{field:?}: paste");
    assert_eq!(
        fake.take_log(),
        [""; 0],
        "{field:?}: nothing asked the provider"
    );
    running.press("escape");
    if running.update(|window, _| window.try_find(CLOSE_QUESTION_ID).is_none()) {
        undo_is_kept(&running);
    }
}

/// Every other command of the editor with keys: who got the key.
fn every_command_in(field: Field, cx: &TestAppContext) {
    let (running, fake) = started(cx);
    let keymap = running.app.keymap.keymap();
    let commands = webcyclone_editor::editor_actions().into_iter();
    let commands = commands
        .chain(LANGUAGE)
        .filter(|id| !TEXT_ACTIONS.contains(id));
    let mut table = Vec::new();
    for command in commands {
        let Some(keys) = keymap.shortcuts(command).first().cloned() else {
            continue; // no keys: nothing to press
        };
        if value(&running).is_none() {
            running.press("escape");
            running.caret_after(FILE, "let us");
            field.open(&running);
            fake.take_log();
        }
        running.type_text("abc");
        let (document, typed) = (seen(&running), value(&running));
        assert!(
            typed.is_some(),
            "{field:?} before {command}: no field has the focus"
        );
        running.press(&keys.to_string());
        let after = seen(&running);
        let asked = fake.take_log();
        let field_now = value(&running);
        let got = match () {
            _ if after.text != document.text => "the text of the document".to_owned(),
            _ if !asked.is_empty() => format!("the provider of the document: {}", asked.join(", ")),
            _ if after != document => "the selection of the document".to_owned(),
            _ if field_now != typed => match &field_now {
                Some(value) => format!("the field: {value:?}"),
                None => "the focus left the field".to_owned(),
            },
            _ => "nobody".to_owned(),
        };
        table.push(format!("| {field:?} | `{command}` | `{keys}` | {got} |"));
        assert_eq!(after.text, document.text, "{field:?}, {command}: the text");
        assert_eq!(asked, [""; 0], "{field:?}, {command}: the provider");
        if !(field.is_bar() && BAR_ACTIONS.contains(&command)) {
            assert_eq!(after, document, "{field:?}, {command}: the document");
        }
    }
    println!("{}", table.join("\n"));
}

#[gpui_kit::test]
fn ed3_nav4_the_text_actions_work_in_the_field_of_a_new_name(cx: &mut TestAppContext) {
    text_actions_work_in(Field::Rename, cx);
}

#[gpui_kit::test]
fn ed3_nav4_the_keys_of_the_editor_in_the_field_of_a_new_name_leave_the_document(
    cx: &mut TestAppContext,
) {
    every_command_in(Field::Rename, cx);
}

#[gpui_kit::test]
fn ed3_the_text_actions_work_in_the_fields_of_the_tab(cx: &mut TestAppContext) {
    for field in [Field::Find, Field::Replace, Field::GoToLine] {
        text_actions_work_in(field, cx);
    }
}

#[gpui_kit::test]
fn ed3_the_keys_of_the_editor_in_the_find_panel_leave_the_document(cx: &mut TestAppContext) {
    every_command_in(Field::Find, cx);
    every_command_in(Field::Replace, cx);
}

#[gpui_kit::test]
fn ed3_the_keys_of_the_editor_in_go_to_line_leave_the_document(cx: &mut TestAppContext) {
    every_command_in(Field::GoToLine, cx);
}

#[gpui_kit::test]
fn ed3_ui4_the_text_actions_work_in_the_fields_over_the_tab(cx: &mut TestAppContext) {
    for field in [
        Field::FindAction,
        Field::SearchEverywhere,
        Field::FindInFiles,
        Field::Settings,
    ] {
        text_actions_work_in(field, cx);
    }
}

#[gpui_kit::test]
fn ed3_ui4_the_keys_of_the_editor_in_the_fields_over_the_tab_leave_the_document(
    cx: &mut TestAppContext,
) {
    for field in [
        Field::FindAction,
        Field::SearchEverywhere,
        Field::FindInFiles,
        Field::Settings,
    ] {
        every_command_in(field, cx);
    }
}

/// Undo in the field of a new name is not an undo of the document behind it: the next change of the
/// document, which makes its text the one before a rename of several files, does not take the rename back
/// in the other file (NAV-4, ED-3).
#[gpui_kit::test]
fn nav4_an_undo_in_the_field_of_a_new_name_is_not_an_undo_of_the_document(cx: &mut TestAppContext) {
    const OTHER: &str = "src/другой.ts";
    const OTHER_TEXT: &str = "import { user } from './главная';\n";
    let fake = Arc::new(Fake::default());
    let files = [(FILE, TEXT), (OTHER, OTHER_TEXT)];
    let running = Running::start(&files, |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(OTHER);
    running.open_file(FILE);
    running.caret_after(FILE, "let us");
    let range = |line, start, end| Range::new(Position::new(line, start), Position::new(line, end));
    *fake.rename_check.lock().unwrap() = Some(RenameCheck::Possible(RenameTarget {
        range: range(1, 4, 8),
        placeholder: "user".into(),
    }));
    press_command(&running, RENAME);
    running.type_text("клиент");
    let edit = |at, text: &str| webcyclone_core::api::text::TextEdit::new(at, text.to_owned());
    let version = |path| Some(running.record(path).version);
    *fake.renamed.lock().unwrap() =
        Some(webcyclone_core::api::languages::RenameAnswer::Edits(vec![
            webcyclone_core::api::documents::DocumentEdits {
                path: FILE.into(),
                version: version(FILE),
                edits: vec![
                    edit(range(1, 4, 8), "клиент"),
                    edit(range(2, 0, 4), "клиент"),
                ],
            },
            webcyclone_core::api::documents::DocumentEdits {
                path: OTHER.into(),
                version: version(OTHER),
                edits: vec![edit(range(0, 9, 13), "клиент")],
            },
        ]));
    running.press("enter");
    let renamed = OTHER_TEXT.replace("user", "клиент");
    assert_eq!(running.text(OTHER), renamed);

    // Again, and the user takes back what was typed in the field, then leaves it.
    running.caret_after(FILE, "let кл");
    press_command(&running, RENAME);
    running.type_text("zz");
    press_command(&running, "editor.undo");
    running.press("escape");
    assert_eq!(running.text(OTHER), renamed);
    // One change of the document makes its text the one before the rename.
    running.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(TEXT.into())));
    running.caret_after(FILE, "");
    press_command(&running, "editor.select-all");
    press_command(&running, "editor.paste");
    assert_eq!(running.text(FILE), TEXT);
    assert_eq!(
        running.text(OTHER),
        renamed,
        "the rename stays in the other file"
    );
}

/// The keys of the editor while a question is open, whether to save a document that is closed: they do
/// not change the document behind it (ED-3, ED-5, UI-3).
#[gpui_kit::test]
fn ed3_ed5_the_keys_of_the_editor_leave_the_document_behind_a_question(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    let keymap = running.app.keymap.keymap();
    let commands = webcyclone_editor::editor_actions()
        .into_iter()
        .chain(LANGUAGE);
    let mut table = Vec::new();
    for command in commands {
        let Some(keys) = keymap.shortcuts(command).first().cloned() else {
            continue;
        };
        if running.update(|window, _| window.try_find(CLOSE_QUESTION_ID).is_none()) {
            running.caret_after(FILE, "let us");
            press_command(&running, "editor.close-tab");
        }
        assert!(
            running.update(|window, _| window.try_find(CLOSE_QUESTION_ID).is_some()),
            "{command}: the question is open"
        );
        let before = (seen(&running), clipboard(&running));
        running.press(&keys.to_string());
        let after = (seen(&running), clipboard(&running));
        let asked = fake.take_log();
        let open = running.update(|window, _| window.try_find(CLOSE_QUESTION_ID).is_some());
        let got = match () {
            _ if after.0.text != before.0.text => "the text of the document",
            _ if !asked.is_empty() => "the provider of the document",
            _ if after != before => "the selection of the document or the clipboard",
            _ if !open => "the question closed",
            _ => "nobody",
        };
        table.push(format!("| Question | `{command}` | `{keys}` | {got} |"));
        assert_eq!(after, before, "{command}: the document");
        assert_eq!(asked, [""; 0], "{command}: the provider");
    }
    println!("{}", table.join("\n"));
    running.press("escape");
    undo_is_kept(&running);
}

/// The completion list has no field: the focus stays in the text, so the text actions are the
/// document's, and the list does not stay over a text that changed under it (ED-3, NAV-2).
#[gpui_kit::test]
fn ed3_nav2_the_text_actions_with_the_completion_list_are_the_documents(cx: &mut TestAppContext) {
    use webcyclone_core::api::languages::{CompletionItem, CompletionList, SymbolKind};
    let (running, fake) = started(cx);
    let item = CompletionItem {
        label: "username".into(),
        kind: SymbolKind::Variable,
        detail: None,
        origin: None,
        filter_text: None,
        sort_text: None,
        edit: None,
        preselected: false,
        deprecated: false,
        data: String::new(),
    };
    *fake.completion.lock().unwrap() = Some(CompletionList {
        items: vec![item],
        incomplete: false,
    });
    let list_is_open = |running: &Running| {
        running.update(|window, _| {
            window
                .try_find(webcyclone_editor::COMPLETION_LIST_ID)
                .is_some()
        })
    };
    let mut table = Vec::new();
    for command in TEXT_ACTIONS {
        running.caret_after(FILE, "let us");
        press_command(&running, COMPLETE);
        assert!(list_is_open(&running), "{command}: the list is open");
        let before = (seen(&running), clipboard(&running));
        let keys = running.shortcut(command);
        running.press(&keys);
        let after = (seen(&running), clipboard(&running));
        let got = match () {
            _ if after.0.text != before.0.text => "the text of the document",
            _ if after.0 != before.0 => "the selection of the document",
            _ if after.1 != before.1 => "the clipboard, from the document",
            _ => "nobody",
        };
        let list = match list_is_open(&running) {
            true => "the list stays",
            false => "the list closes",
        };
        table.push(format!(
            "| Completion list | `{command}` | `{keys}` | {got}; {list} |"
        ));
        if after.0.text != before.0.text {
            assert!(
                !list_is_open(&running),
                "{command}: the list over a changed text"
            );
        }
        running.press("escape");
        // What undo took back, redo makes again: the next action starts where the others did.
        if command == "editor.undo" {
            press_command(&running, "editor.redo");
        }
    }
    println!("{}", table.join("\n"));
    fake.take_log();
}

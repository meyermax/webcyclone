//! The tools of step 7 in the editor of the application, against a provider that the test plays: the places
//! of a name and Cmd+click (NAV-3), Find Usages and its window (NAV-3), Rename and the code actions
//! (NAV-4), the problems in the editor and in their window (NAV-5), Reformat Code and formatting on save
//! (ED-6); a provider that hangs holds nothing (AR-4). The keys are the ones of the default keymap.

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use gpui_kit::{
    MouseButton, TestAppContext,
    component::input::Undo,
    test::{TestEventExt as _, TestWindowExt as _},
};
use webcyclone_core::{
    SettingsLayer,
    api::{
        diagnostics::{Diagnostic, DiagnosticTag, Severity},
        documents::DocumentEdits,
        languages::{
            CodeAction, CodeActionKind, Location, RenameAnswer, RenameCheck, RenameTarget,
        },
        text::{Position, Range, TextEdit},
        texts::Message,
    },
};
use webcyclone_editor::{
    FIND_USAGES, FIND_WINDOW, FORMAT_ON_SAVE, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION,
    GO_TO_TYPE_DECLARATION, NEXT_ERROR, OPTIMIZE_IMPORTS, PREVIOUS_ERROR, PROBLEMS_WINDOW,
    REFORMAT, RENAME, SHOW_ERROR_DESCRIPTION, SHOW_INTENTIONS, TOGGLE_FIND, TOGGLE_PROBLEMS,
};

use crate::window::{Fake, Running, with_fake};

const FILE: &str = "src/главная.ts";
/// The emoji and the Cyrillic before the places: bytes, characters and UTF-16 do not agree.
const TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\nuser.имя;\n";
/// Not open: the core edits it on the disk.
const OTHER: &str = "src/другой.ts";
const OTHER_TEXT: &str = "import { user } from './главная';\nexport const x = user;\n";

fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let files = [(FILE, TEXT), (OTHER, OTHER_TEXT)];
    let running = Running::start(&files, |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    running.caret_after(FILE, "let us");
    fake.take_log();
    (running, fake)
}

fn place(path: &str, start: (u32, u32), end: (u32, u32)) -> Location {
    Location {
        path: path.into(),
        range: range(start, end),
    }
}

fn range(start: (u32, u32), end: (u32, u32)) -> Range {
    Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1))
}

fn press(running: &Running, command: &str) {
    running.press(&running.shortcut(command));
}

fn note(running: &Running) -> Option<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).note())
}

fn pick(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_rows())
}

#[gpui_kit::test]
fn nav3_nav7_one_place_opens_and_more_places_are_a_list_at_the_caret(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.locations.lock().unwrap() = vec![place(OTHER, (1, 13), (1, 14))];
    press(&running, GO_TO_DECLARATION);
    assert_eq!(fake.take_log(), ["locate declaration 1:6 v1"]);
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 13)
    );
    // The jump is in the history of the places (NAV-7): Back returns, Forward goes again.
    assert_eq!(running.active().as_deref(), Some(OTHER));
    press(&running, "navigation.back");
    assert_eq!(running.active().as_deref(), Some(FILE), "back");
    assert_eq!(running.caret_line(FILE).1, 6);
    press(&running, "navigation.forward");
    assert_eq!(running.active().as_deref(), Some(OTHER), "forward");
    assert_eq!(running.caret_line(OTHER).1, 13);

    running.open_file(FILE);
    running.caret_after(FILE, "let us");
    *fake.locations.lock().unwrap() = vec![
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 17), (1, 21)),
        place(FILE, (0, 6), (0, 8)),
    ];
    press(&running, GO_TO_IMPLEMENTATION);
    assert_eq!(
        pick(&running),
        ["> src/главная.ts:3", "src/другой.ts:2", "src/главная.ts:1"]
    );
    running.press("up");
    assert_eq!(
        pick(&running),
        ["src/главная.ts:3", "src/другой.ts:2", "> src/главная.ts:1"],
        "around the start"
    );
    running.press("up");
    running.press("down");
    running.press("up");
    assert_eq!(
        pick(&running),
        ["src/главная.ts:3", "> src/другой.ts:2", "src/главная.ts:1"]
    );
    running.press("enter");
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 17)
    );

    // Escape closes the list; nothing found is said.
    running.open_file(FILE);
    press(&running, GO_TO_IMPLEMENTATION);
    assert_eq!(pick(&running).len(), 3);
    running.press("escape");
    assert_eq!(pick(&running), Vec::<String>::new());
    *fake.locations.lock().unwrap() = Vec::new();
    press(&running, GO_TO_TYPE_DECLARATION);
    assert_eq!(
        note(&running).as_deref(),
        Some("No type declaration of user found")
    );
    running.press("escape");
    assert_eq!(note(&running), None);

    // A jump of one line in the document is a jump too: Back returns to where the caret was.
    running.caret_after(FILE, "let us");
    *fake.locations.lock().unwrap() = vec![place(FILE, (2, 0), (2, 4))];
    press(&running, GO_TO_DECLARATION);
    assert_eq!(running.caret_line(FILE), ("user.имя;".to_owned(), 0));
    press(&running, "navigation.back");
    assert_eq!(
        running.caret_line(FILE),
        ("let user = { имя: 1 };".to_owned(), 6),
        "back in the document"
    );
}

/// The tools are items of the menu of the editor (PL-5), drawn by the editor among its own actions: the
/// context actions on top, the usages and the renaming after the clipboard, the formatting with the code,
/// the places last.
#[gpui_kit::test]
fn pl5_nav3_nav4_ed6_the_tools_are_in_the_menu_of_the_editor(cx: &mut TestAppContext) {
    let (running, _fake) = started(cx);
    let at = running.update(|window, _| window.find(webcyclone_editor::EDITOR_TEXT_ID).bounds());
    running.update(|window, cx| {
        window.pointer_down(at.center(), MouseButton::Right, cx);
        window.pointer_up(at.center(), MouseButton::Right, cx);
    });
    running.settle();
    let menu = running.read(|cx| {
        let tab = running.app.tabs.read(cx).tab(FILE).unwrap();
        tab.read(cx).state(cx).menu
    });
    let menu: Vec<String> = menu
        .expect("the menu is open")
        .into_iter()
        .map(|(title, _)| title)
        .collect();
    let at = |title: &str| {
        menu.iter()
            .position(|item| item == title)
            .unwrap_or_else(|| panic!("{title} is not in {menu:?}"))
    };
    assert_eq!(at("Show Context Actions"), 0, "{menu:?}");
    assert!(at("Paste") < at("Find Usages"), "{menu:?}");
    assert_eq!(at("Rename…"), at("Find Usages") + 1, "{menu:?}");
    assert!(at("Find Usages") < at("Reformat Code"), "{menu:?}");
    assert_eq!(at("Optimize Imports"), at("Reformat Code") + 1, "{menu:?}");
    let places = [
        "Go to Declaration",
        "Go to Implementation",
        "Go to Type Declaration",
        // NAV-8 (stage 2a).
        "Go to Super Method",
    ];
    assert_eq!(menu[menu.len() - 4..], places, "{menu:?}");
    running.press("escape");
}

/// Cmd+click is Go to Declaration: the editor asks under the pointer while Cmd is held and underlines the
/// name; the click puts the caret there and runs the command, which opens the place.
#[gpui_kit::test]
fn nav3_cmd_click_asks_under_the_pointer_and_opens_the_place(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.locations.lock().unwrap() = vec![place(OTHER, (1, 13), (1, 14))];
    let at = running.point_after(FILE, "let us");
    fake.take_log();
    let cmd = running.read(gpui_kit::Modifiers::secondary_key);
    running.click_with(at, cmd, |running| {
        assert_eq!(
            fake.take_log(),
            ["locate declaration 1:6 v1"],
            "asked under the pointer, in UTF-16 after the emoji"
        );
        running.settle();
    });
    assert_eq!(
        fake.take_log(),
        ["locate declaration 1:6 v1"],
        "the command asks at the caret"
    );
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 13)
    );
}

/// The declaration is not among the usages (the owner, docs/decisions/0037): its place, which the question
/// of the declaration names, is left out of the window, its count and its summary.
#[gpui_kit::test]
fn nav3_find_usages_fills_the_window_find_and_a_usage_opens(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.locations.lock().unwrap() = vec![
        place(FILE, (1, 4), (1, 8)),
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 17), (1, 21)),
    ];
    let declaration = vec![place(FILE, (1, 4), (1, 8))];
    let located = &fake.located;
    located
        .lock()
        .unwrap()
        .insert("declaration".into(), declaration);
    let before = running.rows(FIND_WINDOW).unwrap_or_default();
    assert_eq!(
        before,
        Vec::<String>::new(),
        "nothing before it has something"
    );
    press(&running, FIND_USAGES);
    assert_eq!(
        fake.take_log(),
        ["locate usages 1:6 v1", "locate declaration 1:6 v1"]
    );
    let rows = running.rows(FIND_WINDOW).expect("the window is shown");
    assert_eq!(
        rows,
        [
            "2 usages of user in 2 files",
            "src/главная.ts",
            "user.имя;",
            "src/другой.ts",
            "export const x = user;",
        ]
    );
    // The files with the number of their usages, the usages with their line and column.
    assert_eq!(running.details(FIND_WINDOW), ["1", "3:1", "1", "2:18"]);
    // A usage in a file that is not open opens it there.
    running.click_row(FIND_WINDOW, "export const x = user;", 2);
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 17)
    );

    // A new search replaces the results.
    running.open_file(FILE);
    running.caret_after(FILE, "let us");
    *fake.locations.lock().unwrap() =
        vec![place(FILE, (1, 4), (1, 8)), place(FILE, (2, 0), (2, 4))];
    press(&running, FIND_USAGES);
    let rows = running.rows(FIND_WINDOW).unwrap();
    assert_eq!(
        rows,
        ["1 usage of user in 1 file", "src/главная.ts", "user.имя;"]
    );
}

#[gpui_kit::test]
fn nav4_rename_takes_the_new_name_at_the_caret_and_edits_every_file_at_once(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    *fake.rename_check.lock().unwrap() = Some(RenameCheck::Possible(RenameTarget {
        range: range((1, 4), (1, 8)),
        placeholder: "user".into(),
    }));
    press(&running, RENAME);
    assert_eq!(fake.take_log(), ["prepare-rename 1:6"]);
    let assist = running.assist(FILE);
    let value = || running.read(|cx| assist.read(cx).rename_value(cx));
    assert_eq!(value().as_deref(), Some("user"));
    // The name is selected: typing replaces it, the document does not change.
    running.type_text("пользователь");
    assert_eq!(value().as_deref(), Some("пользователь"));
    assert_eq!(running.text(FILE), TEXT);
    let version = running.record(FILE).version;
    let edit = |at: Range| TextEdit::new(at, "пользователь".to_owned());
    *fake.renamed.lock().unwrap() = Some(RenameAnswer::Edits(vec![
        DocumentEdits {
            path: FILE.into(),
            version: Some(version),
            edits: vec![edit(range((1, 4), (1, 8))), edit(range((2, 0), (2, 4)))],
        },
        DocumentEdits {
            path: OTHER.into(),
            version: None,
            edits: vec![edit(range((0, 9), (0, 13))), edit(range((1, 17), (1, 21)))],
        },
    ]));
    running.press("enter");
    assert_eq!(fake.take_log(), ["rename 1:4 to пользователь"]);
    assert_eq!(value(), None, "the field is gone");
    let renamed = TEXT.replace("user", "пользователь");
    assert_eq!(running.text(FILE), renamed);
    assert_eq!(
        running.file(OTHER),
        OTHER_TEXT.replace("user", "пользователь")
    );
    // The focus is in the editor again; one undo takes the edits of the document back.
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(running.text(FILE), TEXT);

    // The text changed meanwhile: nothing is renamed, the user is told.
    press(&running, RENAME);
    *fake.renamed.lock().unwrap() = Some(RenameAnswer::Edits(vec![DocumentEdits {
        path: FILE.into(),
        version: Some(version),
        edits: vec![edit(range((1, 4), (1, 8)))],
    }]));
    running.press("enter");
    assert_eq!(running.text(FILE), TEXT);
    let said = note(&running).unwrap_or_default();
    assert!(said.contains("nothing was renamed"), "{said}");
    running.press("escape");

    // A refusal of the provider is its text.
    *fake.rename_check.lock().unwrap() = Some(RenameCheck::Refused(Message::new("cannot")));
    press(&running, RENAME);
    assert_eq!(value(), None);
    assert!(note(&running).is_some_and(|said| said.contains("cannot")));
}

#[gpui_kit::test]
fn nav4_alt_enter_lists_the_fixes_first_and_makes_the_chosen_action(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    let action = |title: &str, kind, preferred, data: &str| CodeAction {
        title: title.into(),
        kind,
        preferred,
        data: data.into(),
    };
    *fake.actions.lock().unwrap() = vec![
        action(
            "Extract to function",
            CodeActionKind::Refactoring,
            false,
            "extract",
        ),
        action(
            "Add import from \"./u\"",
            CodeActionKind::QuickFix,
            true,
            "import",
        ),
    ];
    let version = running.record(FILE).version;
    let import = "import { u } from './u';\n";
    *fake.action_edits.lock().unwrap() = vec![DocumentEdits {
        path: FILE.into(),
        version: Some(version),
        edits: vec![TextEdit::new(range((0, 0), (0, 0)), import.to_owned())],
    }];
    press(&running, SHOW_INTENTIONS);
    assert_eq!(fake.take_log(), ["code-actions 1:6-1:6 any"]);
    assert_eq!(
        pick(&running),
        ["> Add import from \"./u\"", "Extract to function"]
    );
    running.press("enter");
    assert_eq!(fake.take_log(), ["resolve-action import"]);
    assert_eq!(running.text(FILE), format!("{import}{TEXT}"));

    // Optimize Imports makes the action of its kind at once.
    *fake.actions.lock().unwrap() = vec![action(
        "Organize Imports",
        CodeActionKind::OrganizeImports,
        false,
        "organize",
    )];
    *fake.action_edits.lock().unwrap() = vec![DocumentEdits {
        path: FILE.into(),
        version: Some(running.record(FILE).version),
        edits: vec![TextEdit::new(range((0, 0), (1, 0)), String::new())],
    }];
    press(&running, OPTIMIZE_IMPORTS);
    assert_eq!(
        fake.take_log(),
        [
            "code-actions 0:0-0:0 OrganizeImports",
            "resolve-action organize"
        ]
    );
    assert_eq!(running.text(FILE), TEXT);
    *fake.actions.lock().unwrap() = Vec::new();
    press(&running, OPTIMIZE_IMPORTS);
    assert_eq!(note(&running).as_deref(), Some("The imports are in order"));
}

fn diagnostic(
    at: Range,
    severity: Severity,
    message: &str,
    tags: Vec<DiagnosticTag>,
) -> Diagnostic {
    Diagnostic {
        range: at,
        severity,
        message: message.into(),
        code: Some("2322".into()),
        source: Some("ts".into()),
        tags,
        related: Vec::new(),
    }
}

#[gpui_kit::test]
fn nav5_the_problems_are_marked_walked_and_listed_in_their_window(cx: &mut TestAppContext) {
    let (running, _fake) = started(cx);
    let version = running.record(FILE).version;
    running.publish(
        FILE,
        Some(version),
        vec![
            diagnostic(
                range((1, 13), (1, 16)),
                Severity::Error,
                "Тип 😀",
                Vec::new(),
            ),
            diagnostic(
                range((0, 6), (0, 8)),
                Severity::Warning,
                "unused 👋",
                vec![DiagnosticTag::Unnecessary],
            ),
            diagnostic(
                range((2, 0), (2, 4)),
                Severity::Hint,
                "old",
                vec![DiagnosticTag::Deprecated],
            ),
        ],
    );
    let assist = running.assist(FILE);
    let marked = running.read(|cx| assist.read(cx).marked_problems());
    assert_eq!(marked.len(), 3);
    let editor = running.editor(FILE);
    let underlined = running.read(|cx| {
        let set = editor.read(cx).diagnostics().unwrap();
        set.iter()
            .map(|entry| (entry.range.clone(), entry.message.to_string()))
            .collect::<Vec<_>>()
    });
    let at = |marker: &str| TEXT.find(marker).unwrap();
    assert!(
        underlined.contains(&(at("имя")..at(": 1"), "Тип 😀".to_owned())),
        "bytes after the emoji: {underlined:?}"
    );

    // F2 and Shift+F2: errors and warnings, around the end; the message is said there.
    press(&running, NEXT_ERROR);
    assert_eq!(
        running.caret_line(FILE),
        ("let user = { имя: 1 };".to_owned(), 13)
    );
    assert_eq!(note(&running).as_deref(), Some("Тип 😀"));
    press(&running, NEXT_ERROR);
    assert_eq!(running.caret_line(FILE).1, 6, "the hint is not walked");
    press(&running, PREVIOUS_ERROR);
    assert_eq!(running.caret_line(FILE).1, 13);
    press(&running, SHOW_ERROR_DESCRIPTION);
    assert_eq!(note(&running).as_deref(), Some("Тип 😀"));

    // The window: no hints, a count, a problem opens.
    press(&running, TOGGLE_PROBLEMS);
    let rows = running.rows(PROBLEMS_WINDOW).expect("shown");
    assert_eq!(
        rows,
        [
            "1 error, 1 warning",
            "src/главная.ts",
            "unused 👋",
            "Тип 😀"
        ]
    );
    // The file with the number of its problems, a problem with its place, source and code.
    assert_eq!(
        running.details(PROBLEMS_WINDOW),
        ["2", "1:7 ts(2322)", "2:14 ts(2322)"]
    );
    running.caret_after(FILE, "con");
    running.click_row(PROBLEMS_WINDOW, "Тип 😀", 2);
    assert_eq!(running.caret_line(FILE).1, 13);

    // Of an older text: not marked, the next one is waited for.
    running.caret_after(FILE, "user.");
    running.type_text("x");
    running.publish(
        FILE,
        Some(version),
        vec![diagnostic(
            range((0, 0), (0, 1)),
            Severity::Error,
            "old",
            Vec::new(),
        )],
    );
    assert_eq!(
        running.read(|cx| assist.read(cx).marked_problems()).len(),
        0
    );
}

#[gpui_kit::test]
fn ed6_reformat_makes_the_edits_in_one_step_and_the_caret_stays(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.formatted.lock().unwrap() = Some(Ok(vec![TextEdit::new(
        range((0, 11), (0, 19)),
        "\"привет\"".to_owned(),
    )]));
    press(&running, REFORMAT);
    assert_eq!(fake.take_log(), ["format v1"]);
    let formatted = TEXT.replace("'привет'", "\"привет\"");
    assert_eq!(running.text(FILE), formatted);
    assert_eq!(
        running.caret_line(FILE),
        ("let user = { имя: 1 };".to_owned(), 6)
    );
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(running.text(FILE), TEXT);

    // An error of the provider is the answer.
    *fake.formatted.lock().unwrap() = Some(Err("SyntaxError 😀 (1:7)".into()));
    press(&running, REFORMAT);
    assert_eq!(
        note(&running).as_deref(),
        Some("Reformat Code: SyntaxError 😀 (1:7)")
    );
    assert_eq!(running.text(FILE), TEXT);
}

/// With the setting, Save formats first; a provider that does not answer in time does not keep the
/// document from being saved, and typing goes on meanwhile (AR-4).
#[gpui_kit::test]
fn ed6_save_formats_first_when_the_setting_says_so_within_its_limit(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    // Without the setting: saved as it is.
    running.type_text("w");
    running.execute("editor.save-all", Vec::new());
    assert!(fake.take_log().iter().all(|line| !line.contains("format")));
    assert!(running.file(FILE).contains("let usw"));
    running.press("backspace");
    let set = running
        .app
        .settings
        .set(SettingsLayer::User, FORMAT_ON_SAVE, true);
    set.unwrap().detach();
    running.settle();
    *fake.formatted.lock().unwrap() = Some(Ok(vec![TextEdit::new(
        range((0, 11), (0, 19)),
        "\"привет\"".to_owned(),
    )]));
    running.type_text("x");
    running.execute("editor.save-all", Vec::new());
    assert!(
        fake.take_log()
            .iter()
            .any(|line| line.starts_with("format"))
    );
    let expected = TEXT
        .replace("'привет'", "\"привет\"")
        .replace("let us", "let usx");
    assert_eq!(running.file(FILE), expected);

    fake.hangs.store(true, Ordering::SeqCst);
    running.type_text("y");
    running.execute("editor.save-all", Vec::new());
    running.type_text("z");
    assert!(running.text(FILE).contains("usxyz"), "typing goes on");
    assert_eq!(running.file(FILE), expected, "not yet");
    running.advance(Duration::from_secs(2));
    let log = fake.take_log();
    let formats: Vec<&String> = log.iter().filter(|line| line.contains("format")).collect();
    assert_eq!(formats.len(), 2, "{log:?}");
    assert!(
        formats[0].starts_with("format v") && formats[1] == "cancelled format",
        "{log:?}"
    );
    assert!(
        running.file(FILE).contains("usxyz"),
        "saved without the formatting"
    );
}

/// A provider that hangs: typing goes on, Escape and the limit of the core cancel the question.
#[gpui_kit::test]
fn ar4_a_tool_that_waits_for_its_provider_holds_nothing(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    fake.hangs.store(true, Ordering::SeqCst);
    press(&running, GO_TO_DECLARATION);
    running.type_text("x");
    assert!(running.text(FILE).contains("let usx"));
    running.press("escape");
    assert_eq!(
        located(&fake),
        ["locate declaration 1:6 v1", "cancelled locate"]
    );
    press(&running, FIND_USAGES);
    running.advance(Duration::from_secs(30));
    // With the usages, the declaration that is left out of them.
    assert_eq!(
        located(&fake),
        [
            "locate usages 1:7 v2",
            "locate declaration 1:7 v2",
            "cancelled locate",
            "cancelled locate"
        ]
    );
    assert!(note(&running).is_some_and(|said| said.starts_with("Find Usages: ")));
}

/// What the log says about the places of names: typing asks for completions too.
fn located(fake: &Fake) -> Vec<String> {
    let log = fake.take_log().into_iter();
    log.filter(|line| line.contains("locate")).collect()
}

/// After Find Usages the first usage is selected and Enter opens it; Enter on a file opens its first usage,
/// and the file stays expanded (NAV-3, finding 4 of the review of stage 2). Only the keys of the default
/// keymap.
#[gpui_kit::test]
fn nav3_the_first_usage_is_selected_and_enter_opens_it(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.locations.lock().unwrap() = vec![
        place(FILE, (1, 4), (1, 8)),
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 17), (1, 21)),
    ];
    // The declaration is elsewhere: every place is a usage.
    let located = &fake.located;
    located
        .lock()
        .unwrap()
        .insert("declaration".into(), Vec::new());
    running.caret_after(FILE, "user.и");
    press(&running, FIND_USAGES);
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some("let user = { имя: 1 };"),
        "the first usage"
    );
    running.press("enter");
    assert_eq!(
        running.caret_line(FILE),
        ("let user = { имя: 1 };".to_owned(), 4)
    );

    // The selection stays where it was: on the first usage.
    press(&running, TOGGLE_FIND);
    running.press("down down");
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some("src/другой.ts")
    );
    running.press("enter");
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 17),
        "the first usage of the file"
    );
    let rows = running.rows(FIND_WINDOW).expect("the window is shown");
    assert_eq!(
        rows.last().map(String::as_str),
        Some("export const x = user;"),
        "expanded: {rows:?}"
    );
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some("export const x = user;")
    );
}

/// NAV-5 (finding 10 of the review of stage 2): an error in a line that a hint covers, as the hint of
/// unreachable code does, is underlined as an error; the hint is the rest of the line.
#[gpui_kit::test]
fn nav5_an_error_is_underlined_over_a_hint_that_covers_its_line(cx: &mut TestAppContext) {
    let (running, _fake) = started(cx);
    let version = running.record(FILE).version;
    running.publish(
        FILE,
        Some(version),
        vec![
            diagnostic(
                range((1, 0), (1, 22)),
                Severity::Hint,
                "Unreachable code",
                vec![DiagnosticTag::Unnecessary],
            ),
            diagnostic(range((1, 4), (1, 8)), Severity::Error, "Тип 😀", Vec::new()),
        ],
    );
    let editor = running.editor(FILE);
    let line = TEXT.find("let user").unwrap();
    let underlined = running.read(|cx| {
        let set = editor.read(cx).diagnostics().unwrap();
        set.iter()
            .map(|entry| {
                (
                    entry.range.start - line..entry.range.end - line,
                    entry.message.to_string(),
                )
            })
            .collect::<Vec<_>>()
    });
    let hint = "Unreachable code".to_owned();
    let error = "Тип 😀".to_owned();
    assert_eq!(
        underlined,
        [(0..4, hint.clone()), (4..8, error), (8..line_bytes(), hint)]
    );
}

/// The length of the second line of [`TEXT`] in bytes, without its break.
fn line_bytes() -> usize {
    TEXT.lines().nth(1).unwrap().len()
}

/// NAV-3 (finding 7 of the review of stage 2): after an edit of a file with usages the window Find says
/// that they are outdated and keeps the lines it showed; a file without usages does not; Find Usages again
/// is fresh.
#[gpui_kit::test]
fn nav3_the_usages_are_outdated_after_an_edit_of_their_file(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.locations.lock().unwrap() =
        vec![place(FILE, (1, 4), (1, 8)), place(FILE, (2, 0), (2, 4))];
    // The declaration is elsewhere: every place is a usage.
    let located = &fake.located;
    located
        .lock()
        .unwrap()
        .insert("declaration".into(), Vec::new());
    press(&running, FIND_USAGES);
    let before = running.rows(FIND_WINDOW).expect("the window is shown");
    assert_eq!(before[0], "2 usages of user in 1 file");
    running.caret_after(FILE, "");
    running.type_text("// edited\n");
    let after = running.rows(FIND_WINDOW).unwrap();
    assert_eq!(
        after[0],
        "2 usages of user in 1 file: outdated, the files changed since. Find Usages again for the new places"
    );
    assert_eq!(after[1..], before[1..], "the lines as they were found");

    running.caret_after(FILE, "let us");
    *fake.locations.lock().unwrap() = vec![place(FILE, (2, 4), (2, 8))];
    press(&running, FIND_USAGES);
    let again = running.rows(FIND_WINDOW).unwrap();
    assert_eq!(
        again,
        [
            "1 usage of user in 1 file",
            "src/главная.ts",
            "let user = { имя: 1 };"
        ]
    );
}

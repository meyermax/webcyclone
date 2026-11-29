//! NAV-2 in the editor of the application: the completion list, the hover and the signature, against a
//! provider that the test plays; AR-4, a provider that hangs does not hold typing.

use std::{sync::Arc, sync::atomic::Ordering, time::Duration};

use gpui_kit::{TestAppContext, component::input::Undo, test::TestWindowExt as _};
use webcyclone_core::api::{
    languages::{
        CompletionDetails, CompletionItem, CompletionList, HoverText, Signature, SignatureHelp,
        SignatureParameter, SymbolKind,
    },
    text::{Position, Range, Span, TextEdit},
};
use webcyclone_editor::{COMPLETE, PARAMETER_INFO, QUICK_DOCUMENTATION};

use webcyclone_core::Calls;
use webcyclone_ui::GpuiRuntime;

use crate::window::{Fake, Running, with_fake};

const FILE: &str = "src/главная.ts";
/// The emoji and the Cyrillic before the places: bytes, characters and UTF-16 do not agree.
const TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\n";

fn item(label: &str, sort_text: &str) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        kind: SymbolKind::Function,
        detail: Some(format!("{label}(): void")),
        origin: Some("./модуль".into()),
        filter_text: None,
        sort_text: Some(sort_text.into()),
        edit: None,
        preselected: false,
        deprecated: false,
        data: format!("data of {label}"),
    }
}

fn list(items: Vec<CompletionItem>) -> CompletionList {
    CompletionList {
        items,
        incomplete: false,
    }
}

fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let running = Running::start(&[(FILE, TEXT)], |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    running.caret_after(FILE, "1 };\n");
    (running, fake)
}

fn labels(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).completion_labels())
}

fn chosen(running: &Running) -> Option<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).chosen_label())
}

#[gpui_kit::test]
fn nav2_typing_a_name_shows_the_list_filtered_and_in_order(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![
        item("greeting", "2"),
        item("Greet", "1"),
        item("ungreet", "0"),
        item("other", "0"),
    ]));
    running.type_text("g");
    assert_eq!(
        fake.take_log(),
        ["complete 2:1 - v2", "resolve data of greeting v2"]
    );
    // The start of the name in its case first, then in another case, then the letters in order.
    assert_eq!(labels(&running), ["greeting", "Greet", "ungreet"]);
    running.type_text("re");
    assert_eq!(
        labels(&running),
        ["greeting", "Greet", "ungreet"],
        "the same answer, refined"
    );
    running.type_text("et");
    assert_eq!(labels(&running), ["greeting", "Greet", "ungreet"]);
    running.type_text("i");
    assert_eq!(labels(&running), ["greeting"]);
    let element = running.update(|window, _| {
        window
            .try_find(webcyclone_editor::COMPLETION_LIST_ID)
            .is_some()
    });
    assert!(element, "the list is drawn");
    // Back in the word it is refined, out of it the list goes.
    running.press("left");
    assert_eq!(labels(&running), ["greeting", "Greet", "ungreet"]);
    running.press("left left left left left left");
    assert_eq!(labels(&running), Vec::<String>::new());
    running.press(&running.shortcut(COMPLETE));
    assert_eq!(labels(&running).len(), 4);
    running.press("escape");
    assert_eq!(labels(&running), Vec::<String>::new());
}

#[gpui_kit::test]
fn nav2_a_character_that_is_not_a_part_of_a_name_closes_the_list(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("al(x)", "0")]));
    running.type_text("al");
    assert_eq!(labels(&running), ["al(x)"]);
    running.type_text("(");
    assert_eq!(labels(&running), Vec::<String>::new(), "the name ended");
}

#[gpui_kit::test]
fn nav2_a_trigger_character_and_the_command_ask_for_the_list(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("имя", "0")]));
    running.type_text("user.");
    let log = fake.take_log();
    assert!(log.contains(&"complete 2:5 . v6".to_owned()), "{log:?}");
    assert_eq!(labels(&running), ["имя"]);
    running.press("escape");
    fake.take_log();

    // The command at the caret: no character typed.
    running.press(&running.shortcut(COMPLETE));
    let log = fake.take_log();
    assert_eq!(
        log.first().map(String::as_str),
        Some("complete 2:5 - v6"),
        "{log:?}"
    );
    assert_eq!(labels(&running), ["имя"]);
}

#[gpui_kit::test]
fn nav2_enter_inserts_the_item_and_tab_replaces_the_word(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    running.type_text("grexx");
    running.press("left left");
    fake.take_log();
    *fake.completion.lock().unwrap() = Some(list(vec![item("greeting", "0")]));
    running.press(&running.shortcut(COMPLETE));
    assert_eq!(labels(&running), ["greeting"]);
    // Shift+Enter is the editor's.
    running.press("shift-enter");
    assert!(
        !running.text(FILE).contains("greeting"),
        "{:?}",
        running.text(FILE)
    );
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    running.press(&running.shortcut(COMPLETE));
    running.press("enter");
    assert!(
        running.text(FILE).ends_with("\ngreetingxx"),
        "{:?}",
        running.text(FILE)
    );

    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert!(
        running.text(FILE).ends_with("\ngrexx"),
        "{:?}",
        running.text(FILE)
    );
    running.caret_after(FILE, "gre");
    running.press(&running.shortcut(COMPLETE));
    running.press("tab");
    assert!(
        running.text(FILE).ends_with("\ngreeting"),
        "{:?}",
        running.text(FILE)
    );
}

#[gpui_kit::test]
fn nav2_the_details_of_the_chosen_item_come_with_its_import_in_one_step_of_undo(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() =
        Some(list(vec![item("alpha", "0"), item("приветствовать", "1")]));
    *fake.details.lock().unwrap() = Some(CompletionDetails {
        detail: Some("Add import from \"./a\"".into()),
        documentation: Some("**Приветствует** 😀".into()),
        additional_edits: vec![TextEdit::new(
            Range::at(Position::new(0, 0)),
            "import { приветствовать } from \"./a\";\n".to_owned(),
        )],
    });
    running.type_text("п");
    // The chosen one is asked about at once; the next one when it is chosen.
    let log = fake.take_log();
    assert!(
        log.iter()
            .any(|line| line.starts_with("resolve data of приветствовать")),
        "{log:?}"
    );
    assert_eq!(chosen(&running).as_deref(), Some("приветствовать"));
    let assist = running.assist(FILE);
    let documentation = running.read(|cx| assist.read(cx).chosen_documentation());
    assert_eq!(documentation.as_deref(), Some("**Приветствует** 😀"));
    let shown = running.update(|window, _| {
        window
            .try_find(webcyclone_editor::COMPLETION_DOCUMENTATION_ID)
            .is_some()
    });
    assert!(shown, "the documentation is next to the list");

    running.press("enter");
    let text = running.text(FILE);
    assert_eq!(
        text,
        format!("import {{ приветствовать }} from \"./a\";\n{TEXT}приветствовать")
    );
    // The caret is after the name, the import moved it.
    running.type_text("(");
    assert!(
        running.text(FILE).ends_with("приветствовать()"),
        "{:?}",
        running.text(FILE)
    );
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(
        running.text(FILE),
        format!("{TEXT}п"),
        "one step for the item and its import"
    );
}

#[gpui_kit::test]
fn nav2_moving_through_the_list_asks_about_the_item_that_is_chosen(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![
        item("a1", "0"),
        item("a2", "1"),
        item("a3", "2"),
    ]));
    running.type_text("a");
    fake.take_log();
    running.press("down");
    assert_eq!(chosen(&running).as_deref(), Some("a2"));
    running.press("down down");
    assert_eq!(chosen(&running).as_deref(), Some("a1"), "around");
    running.press("up");
    assert_eq!(chosen(&running).as_deref(), Some("a3"));
    let log = fake.take_log();
    assert_eq!(
        log,
        ["resolve data of a2 v2", "resolve data of a3 v2"],
        "a1 has its details already"
    );
    // The text of the editor did not change with the arrows.
    assert!(running.text(FILE).ends_with("\na"));
}

#[gpui_kit::test]
fn nav2_an_incomplete_list_is_asked_again_and_the_old_question_is_cancelled(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(CompletionList {
        items: vec![item("alpha", "0"), item("alphabet", "1")],
        incomplete: true,
    });
    running.type_text("a");
    fake.take_log();
    running.type_text("l");
    let log = fake.take_log();
    assert!(
        log.contains(&"complete 2:2 - v3".to_owned()),
        "asked again: {log:?}"
    );

    // The next key comes before the answer: the question that waits is dropped.
    fake.hangs.store(true, Ordering::SeqCst);
    running.type_text("p");
    running.type_text("h");
    let log = fake.take_log();
    assert!(log.contains(&"cancelled complete".to_owned()), "{log:?}");
    // The list does not blink meanwhile: it stays with what still fits.
    assert_eq!(labels(&running), ["alpha", "alphabet"]);
}

/// AR-4: the provider never answers. Typing goes on, no list comes, the core drops the question.
#[gpui_kit::test]
fn ar4_a_provider_that_hangs_does_not_hold_typing(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    fake.hangs.store(true, Ordering::SeqCst);
    for letter in ["п", "р", "и", "в"] {
        running.type_text(letter);
    }
    assert!(running.text(FILE).ends_with("\nприв"));
    assert_eq!(labels(&running), Vec::<String>::new());
    let log = fake.take_log();
    let cancelled = log
        .iter()
        .filter(|line| *line == "cancelled complete")
        .count();
    assert_eq!(
        cancelled, 3,
        "each key dropped the question before it: {log:?}"
    );
    // A character that ends the name drops the last one at once.
    running.type_text(" ");
    assert_eq!(fake.take_log(), ["cancelled complete"]);
    // Otherwise the limit of the core while the user types, 5 s.
    running.type_text("x");
    assert_eq!(fake.take_log(), ["complete 2:6 - v7"]);
    running.advance(Duration::from_secs(5));
    assert_eq!(fake.take_log(), ["cancelled complete"]);
    // The window answers: a command of the core still runs.
    running.press("escape");
    running.type_text("!");
    assert!(running.text(FILE).ends_with("\nприв x!"));
}

#[gpui_kit::test]
fn nav2_several_carets_get_no_list(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("alpha", "0")]));
    let editor = running.editor(FILE);
    running.update(|window, cx| {
        let _ = window;
        editor.update(cx, |editor, cx| editor.add_selection(0..0, cx));
    });
    running.type_text("a");
    assert!(
        fake.take_log()
            .iter()
            .all(|line| !line.starts_with("complete"))
    );
    assert_eq!(labels(&running), Vec::<String>::new());
    running.press(&running.shortcut(COMPLETE));
    running.type_text("(");
    let log = fake.take_log();
    assert!(
        log.iter()
            .all(|line| !line.starts_with("complete") && !line.starts_with("signatures")),
        "{log:?}"
    );
    assert_eq!(labels(&running), Vec::<String>::new());
}

/// The details are of the text they were asked about: after another key they are asked again, and an
/// item accepted before they come goes in without its import.
#[gpui_kit::test]
fn nav2_the_details_of_an_older_text_do_not_go_in(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("приветствовать", "1")]));
    *fake.details.lock().unwrap() = Some(CompletionDetails {
        detail: Some("Add import from \"./a\"".into()),
        documentation: None,
        additional_edits: vec![TextEdit::new(
            Range::at(Position::new(0, 0)),
            "import { приветствовать } from \"./a\";\n".to_owned(),
        )],
    });
    running.type_text("п");
    let assist = running.assist(FILE);
    let current =
        |running: &Running| running.read(|cx| assist.read(cx).chosen_details_are_current(cx));
    assert!(current(&running));
    fake.take_log();
    fake.hangs.store(true, Ordering::SeqCst);
    running.type_text("р");
    assert_eq!(fake.take_log(), ["resolve data of приветствовать v3"]);
    // The details of the text before are still next to the list, but they do not go in.
    let detail = running.read(|cx| assist.read(cx).chosen_detail());
    assert_eq!(detail.as_deref(), Some("Add import from \"./a\""));
    assert!(!current(&running));
    running.press("enter");
    assert_eq!(running.text(FILE), format!("{TEXT}приветствовать"));
    assert_eq!(fake.take_log(), ["cancelled resolve"]);
}

/// Another plugin runs the commands too, through the core (the palette of a plugin, a macro).
#[gpui_kit::test]
fn nav2_the_commands_of_the_editor_run_for_another_plugin(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("alpha", "0")]));
    let runtime = running.read(|cx| GpuiRuntime::new(cx.background_executor().clone()));
    let calls = Calls::new(running.app.registry.clone(), Arc::new(runtime));
    for command in [COMPLETE, PARAMETER_INFO, QUICK_DOCUMENTATION] {
        let call = calls.run_command(command, Vec::new()).unwrap();
        running.settle();
        drop(call);
    }
    let log = fake.take_log();
    let asked: Vec<&str> = log
        .iter()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    assert_eq!(
        asked,
        ["complete", "resolve", "signatures", "hover"],
        "{log:?}"
    );
}

fn help(active_parameter: u32) -> SignatureHelp {
    let label = "приветствовать(имя: string, раз: number): string".to_owned();
    SignatureHelp {
        signatures: vec![Signature {
            label,
            documentation: Some("Приветствует".into()),
            parameters: vec![
                SignatureParameter {
                    label: Span { start: 15, end: 26 },
                    documentation: None,
                },
                SignatureParameter {
                    label: Span { start: 28, end: 39 },
                    documentation: None,
                },
            ],
        }],
        active_signature: 0,
        active_parameter: Some(active_parameter),
    }
}

#[gpui_kit::test]
fn nav2_the_signature_comes_with_its_trigger_follows_the_caret_and_goes_with_escape(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    *fake.signature.lock().unwrap() = Some(help(0));
    running.type_text("f(");
    let log = fake.take_log();
    assert!(
        log.contains(&"signatures 2:2 typed (".to_owned()),
        "{log:?}"
    );
    let assist = running.assist(FILE);
    let (label, active) = running
        .read(|cx| assist.read(cx).signature())
        .expect("shown");
    assert_eq!(
        &label[active.clone().unwrap()],
        "имя: string",
        "in bytes of the label"
    );
    let shown =
        running.update(|window, _| window.try_find(webcyclone_editor::SIGNATURE_ID).is_some());
    assert!(shown);

    *fake.signature.lock().unwrap() = Some(help(1));
    // One key at a time, as the user types: two in one update make the second edit come before the
    // document tells the first, and whether the question that is dropped then reaches the provider
    // depends on the order of the tasks.
    running.type_text("1");
    running.type_text(",");
    let log = fake.take_log();
    assert!(
        log.contains(&"signatures 2:4 typed ,".to_owned()),
        "{log:?}"
    );
    let (label, active) = running.read(|cx| assist.read(cx).signature()).unwrap();
    assert_eq!(&label[active.unwrap()], "раз: number");

    // The caret moves inside the call.
    running.press("left");
    assert!(fake.take_log().contains(&"signatures 2:3 moved".to_owned()));
    running.press("escape");
    assert!(running.read(|cx| assist.read(cx).signature()).is_none());

    // The command.
    running.press(&running.shortcut(PARAMETER_INFO));
    assert!(fake.take_log().contains(&"signatures 2:3 asked".to_owned()));
    assert!(running.read(|cx| assist.read(cx).signature()).is_some());
    // Out of the call the provider has nothing to say: it goes.
    *fake.signature.lock().unwrap() = None;
    running.press("end");
    assert!(running.read(|cx| assist.read(cx).signature()).is_none());
}

#[gpui_kit::test]
fn nav2_the_hover_comes_from_the_keyboard_and_under_the_pointer_and_goes_with_escape_and_typing(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    *fake.hover.lock().unwrap() = Some(HoverText {
        contents: "```typescript\nlet user: { имя: number }\n```".into(),
        range: Some(Range::new(Position::new(1, 4), Position::new(1, 8))),
    });
    running.caret_after(FILE, "let us");
    fake.take_log();
    running.press(&running.shortcut(QUICK_DOCUMENTATION));
    assert_eq!(fake.take_log(), ["hover 1:6"]);
    let editor = running.editor(FILE);
    let hover = running.read(|cx| editor.read(cx).hover_popover().cloned());
    let hover = hover.expect("the hover is shown");
    let start = TEXT.find("user").unwrap();
    assert_eq!(
        hover.symbol_range,
        start..start + 4,
        "the range of the provider, in bytes"
    );
    running.press("escape");
    assert!(running.read(|cx| editor.read(cx).hover_popover().is_none()));

    running.press(&running.shortcut(QUICK_DOCUMENTATION));
    assert!(running.read(|cx| editor.read(cx).hover_popover().is_some()));
    running.type_text("x");
    assert!(
        running.read(|cx| editor.read(cx).hover_popover().is_none()),
        "typing closes it"
    );

    // Under the pointer the editor asks the provider of the assistant after its pause.
    let provider = running
        .read(|cx| editor.read(cx).lsp().hover_provider.clone())
        .expect("a provider");
    let text = running.read(|cx| editor.read(cx).text().clone());
    let offset = TEXT.find("имя").unwrap();
    let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
    let put = answer.clone();
    running.update(|window, cx| {
        let task = provider.hover(&text, offset, window, cx);
        cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
            .detach();
    });
    running.settle();
    let answer = answer.borrow_mut().take().expect("the provider answered");
    let answer = format!("{:?}", answer.unwrap().expect("something to say"));
    let log = fake.take_log();
    assert_eq!(
        log.last().map(String::as_str),
        Some("hover 1:13"),
        "UTF-16 of the place under the pointer: {log:?}"
    );
    assert!(
        answer.contains("Markdown") && answer.contains("имя: number"),
        "{answer}"
    );
}

#[gpui_kit::test]
fn nav2_without_the_list_while_typing_only_the_command_shows_it(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("alpha", "0")]));
    let layer = webcyclone_core::SettingsLayer::User;
    let set = running
        .app
        .settings
        .set(layer, webcyclone_editor::COMPLETE_WHILE_TYPING, false);
    set.unwrap().detach();
    running.settle();
    running.type_text("al.");
    assert!(
        fake.take_log()
            .iter()
            .all(|line| !line.starts_with("complete"))
    );
    assert_eq!(labels(&running), Vec::<String>::new());
    running.press(&running.shortcut(COMPLETE));
    assert_eq!(labels(&running), ["alpha"]);
}

/// TypeScript 7.0.2 resolves the detail of an item that brings its import, without documentation: the
/// user sees where the import is from before the item goes in.
#[gpui_kit::test]
fn nav2_the_import_of_the_chosen_item_is_seen_before_it_goes_in(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    *fake.completion.lock().unwrap() = Some(list(vec![item("приветствовать", "1")]));
    let shown = |running: &Running| {
        running.update(|window, _| {
            window
                .try_find(webcyclone_editor::COMPLETION_DOCUMENTATION_ID)
                .is_some()
        })
    };
    // Nothing is known about the item yet: nothing next to the list.
    *fake.details.lock().unwrap() = None;
    running.type_text("п");
    assert_eq!(labels(&running), ["приветствовать"]);
    assert!(!shown(&running));

    *fake.details.lock().unwrap() = Some(CompletionDetails {
        detail: Some("Add import from \"./a\"".into()),
        documentation: None,
        additional_edits: Vec::new(),
    });
    running.press("escape");
    running.press(&running.shortcut(COMPLETE));
    let assist = running.assist(FILE);
    let detail = running.read(|cx| assist.read(cx).chosen_detail());
    assert_eq!(detail.as_deref(), Some("Add import from \"./a\""));
    assert!(shown(&running), "the detail is next to the list");
}

/// A lone carriage return ends a line, as the protocol says (PL-7): of the file, which the editor reads as
/// `\n`, and one inserted in the editor, which stays (docs/decisions/0024).
#[gpui_kit::test]
fn nav2_the_place_of_a_question_counts_a_lone_carriage_return_as_a_line_end(
    cx: &mut TestAppContext,
) {
    let fake = Arc::new(Fake::default());
    let text = "const 👋 = 1;\rlet имя = 👋;\r\n";
    let running = Running::start(&[(FILE, text)], |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    running.caret_after(FILE, "имя = 👋;");
    running.press(&running.shortcut(COMPLETE));
    let log = fake.take_log();
    assert_eq!(
        log.first().map(String::as_str),
        Some("complete 1:13 - v1"),
        "{log:?}"
    );

    running.press("escape");
    running.type_text("\r👋 = ");
    assert!(
        running.text(FILE).contains("👋;\r👋 = "),
        "the editor keeps it"
    );
    fake.take_log();
    running.press(&running.shortcut(COMPLETE));
    let log = fake.take_log();
    assert_eq!(
        log.first().map(String::as_str),
        Some("complete 2:5 - v6"),
        "{log:?}"
    );
}

/// A slow provider: the signature asked by `(` is not there yet when the next key comes. It is asked
/// again where the caret is, the old question is cancelled.
#[gpui_kit::test]
fn nav2_a_signature_on_its_way_is_asked_again_after_the_next_key(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    running.type_text("f");
    fake.hangs.store(true, Ordering::SeqCst);
    fake.take_log();
    running.type_text("(");
    running.type_text("a");
    let log = fake.take_log();
    let mut signatures: Vec<&str> = log
        .iter()
        .map(String::as_str)
        .filter(|line| line.contains("signatures"))
        .collect();
    assert_eq!(
        signatures.first(),
        Some(&"signatures 2:2 typed ("),
        "{log:?}"
    );
    // The new question and the end of the old one: in either order.
    signatures[1..].sort();
    assert_eq!(
        signatures[1..],
        ["cancelled signatures", "signatures 2:3 moved"],
        "{log:?}"
    );
}

/// Overloads: the one the provider calls active is shown, with its own active parameter.
#[gpui_kit::test]
fn nav2_the_active_overload_is_the_signature_shown(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    let mut overloads = help(0);
    let second = Signature {
        label: "f(раз: number)".into(),
        documentation: None,
        parameters: vec![SignatureParameter {
            label: Span { start: 2, end: 13 },
            documentation: None,
        }],
    };
    overloads.signatures.push(second);
    overloads.active_signature = 1;
    *fake.signature.lock().unwrap() = Some(overloads);
    running.type_text("f(");
    let assist = running.assist(FILE);
    let (label, active) = running
        .read(|cx| assist.read(cx).signature())
        .expect("shown");
    assert_eq!(label, "f(раз: number)");
    assert_eq!(&label[active.unwrap()], "раз: number");
}

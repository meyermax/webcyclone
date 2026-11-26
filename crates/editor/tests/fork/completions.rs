//! The completion list stays while somebody types the word it is for: what was shown and still fits is shown
//! until the provider answers for the next character.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    App, Task, TestAppContext, Window,
    base::input::Enter,
    component::input::{CompletionProvider, Rope, RopeExt as _},
    test::TestQueryExt as _,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, InsertReplaceEdit,
    Range, TextEdit,
};

use crate::harness::{Probe, open};

type Answer = gpui_kit::Result<CompletionResponse>;

/// A question of the editor and the way to answer it.
struct Question {
    text: Rope,
    offset: usize,
    answer: async_channel::Sender<Answer>,
}

#[derive(Default)]
struct Provider(RefCell<Vec<Question>>);

impl CompletionProvider for Provider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Answer> {
        let (answer, answers) = async_channel::bounded(1);
        self.0.borrow_mut().push(Question {
            text: text.clone(),
            offset,
            answer,
        });
        cx.spawn(async move |_| match answers.recv().await {
            Ok(answer) => answer,
            Err(_) => Err(std::io::Error::other("the provider is gone").into()),
        })
    }

    fn is_completion_trigger(&self, _: usize, typed: &str, _: &mut App) -> bool {
        !typed.contains('!')
    }
}

/// An item that replaces the word before the cursor, as a language server says it.
fn replacing(label: &str, question: &Question) -> CompletionItem {
    let text = question.text.to_string();
    let before = &text[..question.offset];
    let word = before.trim_end_matches(|it: char| it.is_alphanumeric() || it == '_');
    let range = Range {
        start: question.text.offset_to_position(word.len()),
        end: question.text.offset_to_position(question.offset),
    };
    CompletionItem {
        label: label.to_owned(),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range,
            new_text: format!("{label}()"),
        })),
        ..Default::default()
    }
}

struct Typing {
    probe: Probe,
    provider: Rc<Provider>,
}

/// Types a word in the middle of a text whose characters are more bytes than one.
const BEFORE: &str = "const сыр = \"🚀\"; ";
const AFTER: &str = " // 👩‍👩‍👧\n";

impl Typing {
    fn start(cx: &mut TestAppContext) -> Self {
        let probe = open("typescript", &format!("{BEFORE}{AFTER}"), cx);
        let provider = Rc::new(Provider::default());
        probe.edit(cx, |editor, _, cx| {
            editor.lsp_mut().completion_provider = Some(provider.clone());
            editor.set_selected_range(BEFORE.len()..BEFORE.len(), cx);
        });
        Self { probe, provider }
    }

    /// Types and draws the frame the user sees before the provider had time to answer.
    fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        self.probe.type_text(text, cx);
        self.probe.draw(cx);
    }

    /// Answers the last question.
    fn answer_with(
        &self,
        items: impl FnOnce(&Question) -> Vec<CompletionItem>,
        cx: &mut TestAppContext,
    ) {
        let question = self.provider.0.borrow_mut().pop().expect("it was asked");
        let items = items(&question);
        let answer = Ok(CompletionResponse::Array(items));
        // The editor may have lost interest.
        let _ = question.answer.try_send(answer);
        cx.run_until_parked();
        self.probe.draw(cx);
    }

    fn answer(&self, labels: &[&str], cx: &mut TestAppContext) {
        let items = |question: &Question| {
            let items = labels.iter().map(|label| replacing(label, question));
            items.collect()
        };
        self.answer_with(items, cx);
    }

    /// The labels on the screen.
    fn shown(&self, cx: &mut TestAppContext) -> Vec<String> {
        let is_open = self
            .probe
            .read(cx, |editor| editor.completion_menu_state().open);
        let items = self.probe.update(cx, |window, _| {
            window.find_all_by_role(gpui_kit::Role::MenuItem)
        });
        let labels = items.iter().filter(|item| item.visible());
        let labels: Vec<_> = labels
            .map(|item| item.label().unwrap().to_owned())
            .collect();
        assert_eq!(is_open, !labels.is_empty(), "{labels:?}");
        labels
    }

    /// What is in the text where the word is typed.
    fn word(&self, cx: &TestAppContext) -> String {
        let text = self.probe.text(cx);
        let word = text
            .strip_prefix(BEFORE)
            .and_then(|rest| rest.strip_suffix(AFTER));
        word.unwrap_or_else(|| panic!("only the word changes: {text}"))
            .to_owned()
    }

    /// What Enter does while the list is open. Enter itself would go on to the input as text: that is how a
    /// test window handles a key that the menu leaves to the others too.
    fn accept(&self, cx: &mut TestAppContext) {
        self.probe.edit(cx, |editor, window, cx| {
            let enter = Enter {
                secondary: false,
                shift: false,
            };
            assert!(editor.route_overlay_action(Box::new(enter), window, cx));
        });
        cx.run_until_parked();
        self.probe.draw(cx);
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        self.probe.press(keys, cx);
        cx.run_until_parked();
        self.probe.draw(cx);
    }
}

#[gpui_kit::test]
async fn nav2_the_list_stays_while_the_word_is_typed(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    assert!(typing.shown(cx).is_empty(), "nothing has been shown yet");
    typing.answer(&["total", "Table", "текст", "print"], cx);
    assert_eq!(typing.shown(cx), ["total", "Table", "текст", "print"]);

    // What cannot be meant any more goes at once, the rest waits for the answer.
    typing.type_text("a", cx);
    assert_eq!(typing.shown(cx), ["total", "Table"]);
    typing.type_text("b", cx);
    assert_eq!(typing.shown(cx), ["Table"]);
    // The provider knows better.
    typing.answer(&["Table", "tabs", "stable"], cx);
    assert_eq!(typing.shown(cx), ["Table", "tabs", "stable"]);
    assert_eq!(typing.word(cx), "tab");
}

#[gpui_kit::test]
async fn nav2_the_list_goes_when_there_is_nothing_to_show(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    typing.answer(&["total"], cx);
    typing.type_text("x", cx);
    assert!(typing.shown(cx).is_empty(), "nothing has `tx`");
    typing.answer(&["text"], cx);
    assert_eq!(typing.shown(cx), ["text"], "a list that comes is shown");
    typing.type_text("y", cx);
    typing.answer(&[], cx);
    assert!(typing.shown(cx).is_empty());

    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    typing.answer(&["total"], cx);
    typing.type_text("o", cx);
    assert_eq!(typing.shown(cx), ["total"]);
    typing.answer(&[], cx);
    assert!(
        typing.shown(cx).is_empty(),
        "the provider says there is nothing"
    );
}

/// What was shown says nothing about another word or another place.
#[gpui_kit::test]
async fn nav2_the_list_goes_when_the_word_is_not_continued(cx: &mut TestAppContext) {
    type Act = fn(&Typing, &mut TestAppContext);
    let acts: [(&str, Act); 10] = [
        ("a space", |typing, cx| typing.type_text(" ", cx)),
        ("a bracket that is closed", |typing, cx| {
            typing.type_text("(", cx)
        }),
        ("a point", |typing, cx| typing.type_text(".", cx)),
        ("not a trigger", |typing, cx| typing.type_text("!", cx)),
        ("backspace", |typing, cx| typing.press("backspace", cx)),
        ("escape", |typing, cx| typing.press("escape", cx)),
        ("the cursor moved", |typing, cx| typing.press("left", cx)),
        ("another line", |typing, cx| {
            typing.press("escape enter", cx)
        }),
        ("undo", |typing, cx| typing.press("cmd-z", cx)),
        ("pasted text", |typing, cx| {
            typing
                .probe
                .edit(cx, |editor, window, cx| editor.insert("o", window, cx));
            typing.probe.draw(cx);
        }),
    ];
    for (what, act) in acts {
        let typing = Typing::start(cx);
        typing.type_text("to", cx);
        typing.answer(&["total", "to (!)"], cx);
        assert_eq!(typing.shown(cx).len(), 2);
        act(&typing, cx);
        assert!(typing.shown(cx).is_empty(), "{what}");
        typing.type_text("t", cx);
        assert!(typing.shown(cx).is_empty(), "{what}, then a letter");
    }
}

/// A selection and other cursors: the edit is not only the character.
#[gpui_kit::test]
async fn nav2_the_list_goes_when_more_than_the_word_changes(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    typing.probe.edit(cx, |editor, _, cx| {
        let at = BEFORE.len() + 1;
        editor.set_selected_range(at..at, cx);
        editor.add_selection(0..0, cx);
    });
    typing.answer(&["total"], cx);
    typing.type_text("o", cx);
    assert!(typing.shown(cx).is_empty());
    assert!(typing.probe.text(cx).starts_with('o'));
}

/// The provider has not seen the last characters, and what is accepted replaces them too.
#[gpui_kit::test]
async fn nav2_an_item_that_was_shown_before_the_last_characters_is_accepted(
    cx: &mut TestAppContext,
) {
    let plain = |label: &str| CompletionItem {
        label: label.to_owned(),
        ..Default::default()
    };
    type Item = fn(&Question) -> CompletionItem;
    let items: [(&str, Item, &str); 4] = [
        (
            "an edit",
            |question| replacing("total", question),
            "total()",
        ),
        (
            "an edit that inserts or replaces",
            |question| {
                let item = replacing("total", question);
                let Some(CompletionTextEdit::Edit(edit)) = item.text_edit else {
                    unreachable!()
                };
                let edit = InsertReplaceEdit {
                    new_text: edit.new_text,
                    insert: edit.range,
                    replace: edit.range,
                };
                CompletionItem {
                    text_edit: Some(CompletionTextEdit::InsertAndReplace(edit)),
                    ..item
                }
            },
            "total()",
        ),
        (
            "the rest of the word",
            |_| CompletionItem {
                label: "total".to_owned(),
                insert_text: Some("otal".to_owned()),
                ..Default::default()
            },
            "total",
        ),
        (
            "only a label",
            |_| CompletionItem {
                label: "total".to_owned(),
                ..Default::default()
            },
            "total",
        ),
    ];
    for (what, item, expected) in items {
        for typed in ["", "o", "ot"] {
            let typing = Typing::start(cx);
            typing.type_text("t", cx);
            typing.answer_with(|question| vec![item(question), plain("other")], cx);
            for character in typed.chars() {
                typing.type_text(&character.to_string(), cx);
            }
            assert_eq!(typing.shown(cx)[0], "total", "{what}, {typed}");
            typing.accept(cx);
            assert_eq!(typing.word(cx), expected, "{what}, {typed}");
            assert!(typing.shown(cx).is_empty(), "{what}, {typed}");
        }
    }
}

/// Before the frame that shows the character: the list on the screen is for the word without it.
#[gpui_kit::test]
async fn nav2_an_item_is_accepted_before_the_next_frame(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    let plain = CompletionItem {
        label: "total".to_owned(),
        ..Default::default()
    };
    typing.answer_with(|_| vec![plain], cx);
    typing.probe.type_text("o", cx);
    typing.accept(cx);
    assert_eq!(typing.word(cx), "total");
}

/// A range that ends behind the cursor, and one before the word.
#[gpui_kit::test]
async fn nav2_the_text_around_the_word_is_replaced_as_the_provider_said(cx: &mut TestAppContext) {
    let item = |question: &Question, start: usize, end: usize| CompletionItem {
        label: "total".to_owned(),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range: Range {
                start: question.text.offset_to_position(start),
                end: question.text.offset_to_position(end),
            },
            new_text: "[total]".to_owned(),
        })),
        ..Default::default()
    };
    let end = BEFORE.len() + 1;
    for (start, end, expected) in [
        // The space behind the cursor too; the quoted string before it too; only text before it.
        (end - 1, end + 1, format!("{BEFORE}[total]// 👩‍👩‍👧\n")),
        (14, end, format!("const сыр =[total]{AFTER}")),
        (0, 5, format!("[total]{}to{AFTER}", &BEFORE[5..])),
    ] {
        let typing = Typing::start(cx);
        typing.type_text("t", cx);
        typing.answer_with(|question| vec![item(question, start, end)], cx);
        typing.type_text("o", cx);
        typing.accept(cx);
        assert_eq!(typing.probe.text(cx), expected);
    }
}

/// Whoever moves in the list is asked what to accept; the answer to an older question does not change it.
#[gpui_kit::test]
async fn nav2_only_the_answer_to_the_last_question_is_shown(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    typing.answer(&["total", "table"], cx);
    typing.type_text("o", cx);
    let older = typing.provider.0.borrow_mut().pop().unwrap();
    typing.type_text("t", cx);
    let late = Ok(CompletionResponse::Array(vec![replacing("late", &older)]));
    let _ = older.answer.try_send(late);
    cx.run_until_parked();
    typing.probe.draw(cx);
    assert_eq!(typing.shown(cx), ["total"]);
    typing.answer(&["total", "totals"], cx);
    assert_eq!(typing.shown(cx), ["total", "totals"]);
    typing.press("down", cx);
    typing.accept(cx);
    assert_eq!(typing.word(cx), "totals()");
}

/// The application gives the items itself.
#[gpui_kit::test]
async fn nav2_a_list_the_application_presents_stays_too(cx: &mut TestAppContext) {
    let typing = Typing::start(cx);
    typing.type_text("t", cx);
    let question = typing.provider.0.borrow_mut().pop().unwrap();
    typing.probe.edit(cx, |editor, _, cx| {
        let items = vec![replacing("total", &question), replacing("print", &question)];
        editor.present_completion_items(BEFORE.len(), "t", items, cx);
    });
    typing.probe.draw(cx);
    assert_eq!(typing.shown(cx), ["total", "print"]);
    typing.type_text("o", cx);
    assert_eq!(typing.shown(cx), ["total"]);
    typing.accept(cx);
    assert_eq!(typing.word(cx), "total()");
}

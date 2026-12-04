//! Forms of tool windows (PL-9, AR-4, AR-5, UI-1, QA-4): the core draws the fields that the plugin gives,
//! checks them while the user types and runs the command of the plugin with their values.

use std::time::Duration;

use gpui_kit::{
    Focusable as _, Role, TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::api::{
    commands::{Command, Parameter},
    manifest::Contribution,
    texts::{Label, Message},
    tool_windows::{
        ChoiceField, FieldChoice, FieldKind, FormContent, FormField, FormSubmit, NumberField,
        TextField,
    },
    values::ValueKind,
};
use webcyclone_ui::{FIELD_PROBLEM_ID, FORM_SUBMIT_ID, form_field_id, tool_window_element_id};

use crate::{
    harness::{self, Shell},
    sample::{APPLY, FORM, Sample, form},
};

/// What selects all text in a field.
const SELECT_ALL: &str = if cfg!(target_os = "macos") {
    "cmd-a"
} else {
    "ctrl-a"
};

/// The command of the button: a parameter for each field.
fn apply() -> Contribution {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    Command {
        id: APPLY.into(),
        title_key: "commands.run".into(),
        condition: None,
        parameters: vec![
            parameter("pattern", ValueKind::Text, true),
            parameter("limit", ValueKind::Integer, false),
            parameter("done", ValueKind::Boolean, false),
            parameter("severity", ValueKind::Text, false),
        ],
    }
    .into()
}

/// The filter of TODO: a pattern, a limit, a check box and a choice.
fn filter(pattern: &str) -> FormContent {
    let field = |id: &str, kind| FormField {
        id: id.into(),
        label_key: format!("fields.{id}"),
        description_key: None,
        required: false,
        kind,
        error: None,
    };
    let severity = |value: &str| FieldChoice {
        value: value.into(),
        label: Label::Message(Message::new(format!("fields.{value}"))),
    };
    FormContent {
        fields: vec![
            FormField {
                required: true,
                description_key: Some("fields.pattern-hint".into()),
                ..field(
                    "pattern",
                    FieldKind::Text(TextField {
                        value: pattern.into(),
                        placeholder_key: Some("fields.pattern-placeholder".into()),
                    }),
                )
            },
            field(
                "limit",
                FieldKind::Number(NumberField {
                    value: Some(200.),
                    min: Some(1.),
                    max: Some(10_000.),
                    integer: true,
                }),
            ),
            field("done", FieldKind::Check(false)),
            field(
                "severity",
                FieldKind::Choice(ChoiceField {
                    value: Some("warning".into()),
                    choices: vec![severity("warning"), severity("error")],
                }),
            ),
        ],
        submit: FormSubmit {
            title_key: "fields.apply".into(),
            command: APPLY.into(),
        },
    }
}

fn open(answer: Option<Result<FormContent, &'static str>>, cx: &mut TestAppContext) -> Shell {
    let prepare = |sample: &Sample| *sample.form.lock().unwrap() = answer;
    harness::open(vec![form().into(), apply()], prepare, cx)
}

fn find(shell: &Shell, id: gpui_kit::ElementId, cx: &mut TestAppContext) -> ElementSnapshot {
    shell.update(cx, |window, _| {
        window.within(tool_window_element_id(FORM)).find(id)
    })
}

/// What is wrong with a field, under it.
fn problem(shell: &Shell, field: &str, cx: &mut TestAppContext) -> Option<String> {
    shell.update(cx, |window, _| {
        let mut window = window.within(tool_window_element_id(FORM));
        let problem = window
            .within(form_field_id(field))
            .try_find(FIELD_PROBLEM_ID)?;
        problem.label().map(str::to_owned)
    })
}

fn is_button_on(shell: &Shell, cx: &mut TestAppContext) -> bool {
    find(shell, FORM_SUBMIT_ID.into(), cx).disabled() != Some(true)
}

/// The keys go to the field of a form that has the focus.
fn press(shell: &Shell, keys: &[&str], cx: &mut TestAppContext) {
    shell.press(keys, cx);
}

fn type_text(shell: &Shell, text: &str, cx: &mut TestAppContext) {
    shell.update(cx, |window, cx| {
        window.press(SELECT_ALL, cx);
        window.input(text, cx);
    });
    shell.settle(cx);
}

#[gpui_kit::test]
fn pl9_qa4_a_form_shows_its_fields_with_the_texts_of_the_plugin(cx: &mut TestAppContext) {
    let shell = open(Some(Ok(filter("TODO"))), cx);
    let field = |id: &str, cx: &mut TestAppContext| find(&shell, form_field_id(id), cx);
    let pattern = field("pattern", cx);
    assert_eq!(pattern.role(), Some(Role::Group));
    assert_eq!(pattern.label(), Some("Pattern"));
    assert_eq!(pattern.description(), Some("A regular expression"));
    assert_eq!(field("limit", cx).label(), Some("At most"));
    assert_eq!(field("done", cx).label(), Some("Show done"));
    assert_eq!(field("severity", cx).label(), Some("Severity"));
    let button = find(&shell, FORM_SUBMIT_ID.into(), cx);
    assert_eq!(button.label(), Some("Apply"));
    assert!(is_button_on(&shell, cx));
    // The choice says its value with the text of the plugin.
    let texts = shell.update(cx, |window, _| {
        let elements = window.within(tool_window_element_id(FORM)).elements();
        elements
            .into_iter()
            .filter_map(|element| element.label().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    assert!(texts.contains(&"Warning".to_owned()), "{texts:?}");
    assert_eq!(shell.sample.take_log(), ["form"]);
}

#[gpui_kit::test]
fn pl9_ui1_the_core_checks_the_fields_and_the_button_runs_the_command(cx: &mut TestAppContext) {
    let shell = open(Some(Ok(filter("TODO"))), cx);
    shell.focus(FORM, cx);
    // The focus of the window is in its first field; Tab goes to the next one.
    press(&shell, &["tab"], cx);
    type_text(&shell, "0", cx);
    assert_eq!(problem(&shell, "limit", cx).as_deref(), Some("At least 1"));
    assert!(!is_button_on(&shell, cx));
    type_text(&shell, "2.5", cx);
    assert_eq!(
        problem(&shell, "limit", cx).as_deref(),
        Some("Not a whole number")
    );
    type_text(&shell, "10001", cx);
    assert_eq!(
        problem(&shell, "limit", cx).as_deref(),
        Some("At most 10000")
    );
    // Enter does not run the command with a value the core does not take.
    press(&shell, &["enter"], cx);
    assert!(shell.sample.take_commands().is_empty());
    type_text(&shell, "300", cx);
    assert_eq!(problem(&shell, "limit", cx), None);
    assert!(is_button_on(&shell, cx));
    // Enter in a field of one line is the button.
    press(&shell, &["enter"], cx);
    assert_eq!(
        shell.sample.take_commands(),
        ["sample.apply pattern=TODO limit=300 done=false severity=warning"]
    );

    // A required field that the user emptied.
    press(&shell, &["shift-tab"], cx);
    type_text(&shell, "", cx);
    press(&shell, &["backspace"], cx);
    assert_eq!(problem(&shell, "pattern", cx).as_deref(), Some("Required"));
    assert!(!is_button_on(&shell, cx));
    type_text(&shell, "FIXME", cx);
    shell.update(cx, |window, cx| {
        let mut form = window.within(tool_window_element_id(FORM));
        let mut field = form.within(form_field_id("done"));
        let elements = field.elements().into_iter();
        let mut check = elements.filter(|element| element.role() == Some(Role::CheckBox));
        let check = check
            .next()
            .expect("a check box")
            .path()
            .last()
            .unwrap()
            .clone();
        field.click(check, cx);
    });
    shell.settle(cx);
    shell.update(cx, |window, cx| {
        window
            .within(tool_window_element_id(FORM))
            .click(FORM_SUBMIT_ID, cx);
    });
    shell.settle(cx);
    assert_eq!(
        shell.sample.take_commands(),
        ["sample.apply pattern=FIXME limit=300 done=true severity=warning"]
    );
    // The plugin was not called while the user typed: only for the button.
    assert_eq!(shell.sample.take_log(), ["form"]);
}

#[gpui_kit::test]
fn pl9_what_the_user_typed_stays_when_the_plugin_gives_the_form_again(cx: &mut TestAppContext) {
    let shell = open(Some(Ok(filter("TODO"))), cx);
    shell.focus(FORM, cx);
    press(&shell, &["tab"], cx);
    type_text(&shell, "42", cx);
    *shell.sample.form.lock().unwrap() = Some(Ok(filter("FIXME")));
    shell.refresh(FORM, cx);
    let value = |id: &str, cx: &mut TestAppContext| {
        shell.update(cx, |window, _| {
            let mut form = window.within(tool_window_element_id(FORM));
            let field = form.within(form_field_id(id)).elements();
            let input = field.into_iter().find(|element| element.value().is_some());
            input.and_then(|input| input.value().map(str::to_owned))
        })
    };
    assert_eq!(
        value("pattern", cx).as_deref(),
        Some("FIXME"),
        "the plugin's"
    );
    assert_eq!(value("limit", cx).as_deref(), Some("42"), "the user's");
}

/// The plugin describes a form that contradicts its command: the window says so (`tool-windows.invalid-form`).
#[gpui_kit::test]
fn pl9_rel1_a_form_that_contradicts_itself_says_why(cx: &mut TestAppContext) {
    let mut contradicting = filter("TODO");
    contradicting.fields[0].required = false;
    let shell = open(Some(Ok(contradicting)), cx);
    assert_eq!(
        shell.rows(FORM, cx),
        [
            "Cannot show the content: the command requires the parameter `pattern`, and its field may be left empty"
        ]
    );
    let shell = open(Some(Err("no settings")), cx);
    assert_eq!(
        shell.rows(FORM, cx),
        ["Cannot show the content: no settings"]
    );
}

/// AR-4: the window waits for nobody; at the limit it says why it shows nothing.
#[gpui_kit::test]
fn ar4_a_form_whose_plugin_does_not_answer_keeps_the_window_alive(cx: &mut TestAppContext) {
    let shell = open(None, cx);
    assert_eq!(shell.rows(FORM, cx), ["Loading…"]);
    shell.focus(FORM, cx);
    shell.press(&["enter", "space", "down"], cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    shell.settle(cx);
    assert_eq!(shell.rows(FORM, cx), ["The plugin did not answer in time"]);
    // The focus stays in the window.
    let focused = shell.update(cx, |window, cx| {
        let panel = shell.main_window.read(cx).tool_window(FORM, cx).unwrap();
        panel.read(cx).focus_handle(cx).contains_focused(window, cx)
    });
    assert!(focused);
}

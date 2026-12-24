use webcyclone_core::api::{
    texts::{Label, Message},
    tool_windows::{ChoiceField, FieldChoice, FormField, FormSubmit, NumberField, TextField},
};

use super::*;

fn parameter(name: &str, kind: ValueKind) -> Parameter {
    Parameter {
        name: name.into(),
        kind,
        required: false,
    }
}

fn field(id: &str, required: bool, kind: FieldKind) -> FormField {
    FormField {
        id: id.into(),
        label_key: format!("labels.{id}"),
        description_key: None,
        required,
        kind,
        error: None,
    }
}

fn number(value: Option<f64>, integer: bool) -> FieldKind {
    FieldKind::Number(NumberField {
        value,
        min: Some(1.),
        max: Some(10_000.),
        integer,
    })
}

fn choice(value: Option<&str>) -> FieldKind {
    let choice = |value: &str| FieldChoice {
        value: value.into(),
        label: Label::Message(Message::new(format!("severity.{value}"))),
    };
    FieldKind::Choice(ChoiceField {
        value: value.map(str::to_owned),
        choices: vec![choice("warning"), choice("error")],
    })
}

/// The form of the filter of TODO: a pattern, a limit, a ratio, a check box and a choice.
fn content(limit: Option<f64>) -> FormContent {
    let pattern = FieldKind::Text(TextField {
        value: "TODO".into(),
        placeholder_key: Some("labels.hint".into()),
    });
    FormContent {
        fields: vec![
            FormField {
                description_key: Some("labels.regex".into()),
                ..field("pattern", true, pattern)
            },
            field("limit", false, number(limit, true)),
            field("ratio", false, number(None, false)),
            field("done", false, FieldKind::Check(false)),
            FormField {
                error: Some(Label::Data("not\nnow".into())),
                ..field("severity", false, choice(Some("error")))
            },
        ],
        submit: FormSubmit {
            title_key: "labels.apply".into(),
            command: "acme.todo.apply".into(),
        },
    }
}

fn keys(key: &str) -> String {
    format!("<{key}>")
}

fn texts(label: Label) -> String {
    match label {
        Label::Data(data) => data,
        Label::Message(message) => keys(&message.key),
    }
}

fn form(limit: Option<f64>) -> Form {
    let parameters = [
        parameter("pattern", ValueKind::Text),
        parameter("limit", ValueKind::Integer),
        parameter("ratio", ValueKind::Number),
        parameter("done", ValueKind::Boolean),
        parameter("severity", ValueKind::Text),
    ];
    Form::of(content(limit), &parameters, &keys, &texts)
}

fn argument(name: &str, value: impl Into<Value>) -> Argument {
    Argument {
        name: name.into(),
        value: value.into(),
    }
}

#[test]
fn ru4_qa4_a_form_says_what_the_resources_of_the_plugin_say() {
    let form = form(Some(200.));
    assert_eq!(form.submit_title, "<labels.apply>");
    let pattern = &form.fields[0];
    assert_eq!(pattern.label, "<labels.pattern>");
    assert_eq!(pattern.description.as_deref(), Some("<labels.regex>"));
    assert_eq!(
        pattern.kind,
        Kind::Text {
            placeholder: Some("<labels.hint>".into())
        }
    );
    assert_eq!(form.fields[1].value, Input::Number("200".into()));
    assert_eq!(
        form.fields[4].kind,
        Kind::Choice(vec![
            ("warning".into(), "<severity.warning>".into()),
            ("error".into(), "<severity.error>".into()),
        ])
    );
    assert_eq!(form.fields[4].value, Input::Choice(Some(1)));
    assert_eq!(form.fields[4].plugin_error.as_deref(), Some("not now"));
}

#[test]
fn ru4_pl9_the_button_runs_the_command_with_the_values_of_the_fields() {
    let mut form = form(Some(200.));
    assert!(form.can_submit());
    form.set(3, Input::Check(true));
    form.set(2, Input::Number(" 1.5 ".into()));
    assert_eq!(
        form.submit(),
        Some(vec![
            argument("pattern", "TODO"),
            argument("limit", Value::Integer(200)),
            argument("ratio", Value::Number(1.5)),
            argument("done", true),
            argument("severity", "error"),
        ])
    );
    // An empty field has no argument.
    form.set(1, Input::Number(String::new()));
    form.set(4, Input::Choice(None));
    let arguments = form.submit().unwrap();
    let names: Vec<&str> = arguments
        .iter()
        .map(|argument| argument.name.as_str())
        .collect();
    assert_eq!(names, ["pattern", "ratio", "done"]);
}

#[test]
fn ru4_pl9_the_core_checks_the_fields_while_the_user_types() {
    let mut form = form(None);
    let cases = [
        (1, "12x", Some(Problem::NotANumber)),
        (1, "2.5", Some(Problem::NotWhole)),
        (1, "0", Some(Problem::Below(1.))),
        (1, "10001", Some(Problem::Above(10_000.))),
        (1, "10000", None),
        (2, "0.25", Some(Problem::Below(1.))),
        (2, "1.25", None),
        (1, "", None),
    ];
    for (index, text, problem) in cases {
        form.set(index, Input::Number(text.into()));
        assert_eq!(form.shown_problem(index), problem, "{text}");
    }

    // A required field that is empty: the button is inactive, and the user is told once they emptied it.
    let mut form = self::form(None);
    form.fields[0].value = Input::Text(String::new());
    assert!(!form.can_submit());
    assert_eq!(form.shown_problem(0), None, "nothing typed yet");
    form.set(0, Input::Text("x".into()));
    form.set(0, Input::Text("  ".into()));
    assert_eq!(form.shown_problem(0), Some(Problem::Required));
    form.set(1, Input::Number("0".into()));
    assert_eq!(form.submit(), None, "the command is not run");
    assert_eq!(form.shown_problem(1), Some(Problem::Below(1.)));
}

#[test]
fn ru4_pl9_what_the_user_changed_stays_when_the_plugin_gives_the_form_again() {
    let mut before = form(Some(200.));
    before.set(1, Input::Number("300".into()));
    before.set(4, Input::Choice(Some(0)));
    // The plugin gives other values and the choices in another order.
    let mut content = content(Some(50.));
    if let FieldKind::Choice(choice) = &mut content.fields[4].kind {
        choice.choices.reverse();
    }
    content.fields[0].kind = FieldKind::Text(TextField {
        value: "FIXME".into(),
        placeholder_key: None,
    });
    // `ratio` is a check box now: not the same field.
    before.set(2, Input::Number("3".into()));
    content.fields[2].kind = FieldKind::Check(true);
    let parameters = [parameter("ratio", ValueKind::Boolean)];
    let mut after = Form::of(content, &parameters, &keys, &texts);
    after.keep_changes(&before);
    assert_eq!(
        after.fields[0].value,
        Input::Text("FIXME".into()),
        "not changed"
    );
    assert_eq!(after.fields[1].value, Input::Number("300".into()));
    assert_eq!(after.fields[2].value, Input::Check(true));
    assert_eq!(after.fields[4].value, Input::Choice(Some(1)), "`warning`");

    // What was sent is the plugin's to change.
    let mut sent = form(Some(200.));
    sent.set(1, Input::Number("300".into()));
    assert!(sent.submit().is_some());
    let mut again = form(Some(50.));
    again.keep_changes(&sent);
    assert_eq!(again.fields[1].value, Input::Number("50".into()));
}

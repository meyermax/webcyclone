//! The command that writes a code style into the settings of the project (L46, LG-104, docs/decisions/0209), with the plugins
//! that have the settings: the editor and `lsp`.

use webcyclone_core::api::{commands::Argument, settings::Settings as _, values::Value};
use webcyclone_ui::{
    State,
    editor::code_style::TAKE,
    testing::{headless, wait_until},
};

use crate::shell::support;

/// What is said goes into the file of the project; the rest stays as the person has it.
#[test]
fn l46_lg104_a_code_style_goes_into_the_settings_of_the_project() {
    let project = support::project().file("src/a.ts", "export const a = 1;\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    let take = |rt: &rune::Runtime<State>, arguments: Vec<Argument>| {
        let opened = rt.state.project.as_ref().unwrap();
        opened
            .host
            .commands
            .execute(TAKE.into(), arguments)
            .unwrap();
    };
    let is = |s: &State, key: &str, value: Value| {
        let settings = &s.project.as_ref().unwrap().settings;
        settings.get(key.into()) == Ok(value)
    };
    let from = || Argument::new("from", "ESLint");
    take(
        &rt,
        vec![
            from(),
            Argument::new("indent-size", 3.),
            Argument::new("indent-with-tabs", false),
            Argument::new("quotes", "single"),
            Argument::new("semicolons", "remove"),
        ],
    );
    wait_until(&mut rt, "the style", |s| {
        is(s, "editor.indent-size", Value::Number(3.))
            && is(s, "editor.indent-with-tabs", Value::Boolean(false))
            && is(s, "lsp.quotes", Value::Text("single".into()))
            && is(s, "lsp.semicolons", Value::Text("remove".into()))
    });
    take(&rt, vec![from(), Argument::new("quotes", "double")]);
    wait_until(&mut rt, "the quotes", |s| {
        is(s, "lsp.quotes", Value::Text("double".into()))
    });
    assert!(is(
        &rt.state,
        "lsp.semicolons",
        Value::Text("remove".into())
    ));
    // A value counts at once, the file has it a moment later.
    let file = project.root().join(".webcyclone/settings.toml");
    wait_until(&mut rt, "the file of the project", |_| {
        let written = std::fs::read_to_string(&file).unwrap_or_default();
        [
            "quotes = \"double\"",
            "semicolons = \"remove\"",
            "indent-size = 3",
        ]
        .iter()
        .all(|line| written.contains(line))
    });
}

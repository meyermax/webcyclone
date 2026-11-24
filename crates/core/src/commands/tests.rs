use std::sync::{Arc, Mutex};

use super::*;
use crate::{
    api::{commands::Parameter, manifest::StringResource, values::ValueKind},
    point::TrustLevel,
    testing::{self, ManualRuntime},
};

struct Fixture {
    catalog: CommandCatalog,
    runtime: Arc<ManualRuntime>,
    /// The calls of the handlers.
    log: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    fn new(commands: Vec<Command>) -> Self {
        let registry = Registry::new();
        let runtime = ManualRuntime::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let commands = commands.into_iter().map(Into::into);
        let mut plugin = testing::plugin("a", commands.collect());
        plugin.handlers = testing::handlers({
            let log = log.clone();
            move |call| {
                log.lock().unwrap().push(call);
                std::future::ready(Ok(()))
            }
        });
        plugin.manifest.strings.push(StringResource {
            locale: "ru".into(),
            toml: "title = \"Заголовок\"".into(),
        });
        registry.register(plugin, TrustLevel::ThirdParty).unwrap();
        Self {
            catalog: CommandCatalog::new(Calls::new(registry, runtime.clone())),
            runtime,
            log,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.runtime.run();
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

fn command(id: &str, condition: Option<&str>) -> Command {
    Command {
        condition: condition.map(str::to_owned),
        ..testing::command(id)
    }
}

fn parameter(name: &str, required: bool) -> Parameter {
    Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    }
}

fn context(keys: &[&str]) -> ContextKeys {
    let mut context = ContextKeys::new();
    for key in keys {
        context.add(*key);
    }
    context
}

#[test]
fn ui1_commands_are_listed_with_titles_and_availability() {
    let mut open = command("a.open", None);
    open.parameters = vec![parameter("path", true)];
    let mut find = command("a.find", Some("editor"));
    find.parameters = vec![parameter("text", false)];
    let fixture = Fixture::new(vec![open, find, command("a.quit", None)]);

    let listed = |keys: &[&str]| {
        let commands = fixture.catalog.commands(&context(keys), "en").into_iter();
        let commands = commands.map(|it| (it.id, it.is_action, it.is_available));
        commands.collect::<Vec<_>>()
    };
    let row = |id: &str, is_action, is_available| (id.to_owned(), is_action, is_available);
    assert_eq!(
        listed(&[]),
        [
            row("a.open", false, true),
            row("a.find", true, false),
            row("a.quit", true, true)
        ]
    );
    assert_eq!(listed(&["editor"])[1], row("a.find", true, true));

    // QA-4: the title is a text of the plugin in the language.
    for (locale, title) in [("en", "Title"), ("ru", "Заголовок"), ("de", "Title")] {
        let commands = fixture.catalog.commands(&context(&[]), locale);
        assert_eq!(commands[0].title, title, "{locale}");
        assert_eq!(commands[0].plugin.as_str(), "a");
    }
}

/// "Action": what Find Action shows and keys can run.
#[test]
fn ui1_an_action_is_a_command_without_required_parameters() {
    let mut open = command("a.open", None);
    open.parameters = vec![parameter("line", false), parameter("path", true)];
    let mut find = command("a.find", Some("editor"));
    find.parameters = vec![parameter("text", false)];
    let fixture = Fixture::new(vec![open, find, command("a.quit", None)]);

    let actions = fixture.catalog.actions(&context(&[]), "en").into_iter();
    let ids: Vec<_> = actions.map(|action| action.id).collect();
    assert_eq!(
        ids,
        ["a.find", "a.quit"],
        "not available ones are shown too"
    );
}

#[test]
fn ui1_a_command_runs_in_a_context_where_it_is_available() {
    let fixture = Fixture::new(vec![command("a.find", Some("editor && !read-only"))]);

    let call = fixture
        .catalog
        .run("a.find", Vec::new(), &context(&["editor"]));
    let mut call = call.expect("the command is available");
    assert_eq!(fixture.calls(), ["run a.find"]);
    assert_eq!(fixture.runtime.result(&mut call), Some(Ok(())));
}

#[test]
fn ag6_a_command_that_is_not_available_is_refused() {
    let fixture = Fixture::new(vec![command("a.find", Some("editor&&!read-only"))]);

    for keys in [&[][..], &["editor", "read-only"]] {
        let context = context(keys);
        let error = fixture.catalog.run("a.find", Vec::new(), &context);
        let error = error.err().expect("the command is refused");
        assert_eq!(error.code, "commands.unavailable");
        assert_eq!(error.place, "plugin a, command a.find");
        assert_eq!(
            error.expected,
            "a context where `editor && !read-only` holds"
        );
        assert_eq!(fixture.catalog.check("a.find", &context), Err(error));
    }
    assert_eq!(fixture.calls(), [""; 0], "the handler is not called");
    assert_eq!(fixture.catalog.registry().stats("a").unwrap().calls, 0);
}

#[test]
fn ag6_an_unknown_command_is_refused() {
    let fixture = Fixture::new(Vec::new());
    let error = fixture.catalog.run("a.none", Vec::new(), &context(&[]));
    let error = error.err().expect("the command is refused");
    assert_eq!(error.code, "commands.unknown");
    assert_eq!(fixture.catalog.check("a.none", &context(&[])), Err(error));
}

#[test]
fn ag6_arguments_are_checked_when_a_command_is_run() {
    let mut open = command("a.open", None);
    open.parameters = vec![parameter("path", true)];
    let fixture = Fixture::new(vec![open]);

    let error = fixture.catalog.run("a.open", Vec::new(), &context(&[]));
    assert_eq!(error.err().unwrap().code, "commands.invalid-arguments");
    let args = vec![Argument::new("path", "x")];
    let call = fixture.catalog.run("a.open", args, &context(&[]));
    call.expect("the arguments fit").detach();
    assert_eq!(fixture.calls(), ["run a.open path"]);
}

/// REL-1: a wrong condition concerns the command that has it and nothing else.
#[test]
fn rel1_a_command_with_a_wrong_condition_is_never_available() {
    let fixture = Fixture::new(vec![
        command("a.broken", Some("editor &&")),
        command("a.quit", None),
    ]);

    let error = fixture
        .catalog
        .run("a.broken", Vec::new(), &context(&["editor"]));
    let error = error.err().expect("the command is refused");
    assert_eq!(error.code, "conditions.syntax");
    assert_eq!(
        error.place,
        "plugin a, command a.broken, condition, column 10"
    );
    assert_eq!(fixture.catalog.problems(), [error]);

    let available = fixture.catalog.commands(&context(&["editor"]), "en");
    let available: Vec<_> = available
        .iter()
        .map(|command| command.is_available)
        .collect();
    assert_eq!(available, [false, true]);
    let call = fixture.catalog.run("a.quit", Vec::new(), &context(&[]));
    call.expect("the other command works").detach();
    assert_eq!(fixture.calls(), ["run a.quit"]);
}

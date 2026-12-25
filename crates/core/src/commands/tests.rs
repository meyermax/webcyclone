use std::sync::{Arc, Mutex};

use super::*;
use crate::{
    api::{
        commands::Parameter,
        manifest::{Contribution, StringResource},
        menus::TitleItem,
        values::ValueKind,
    },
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
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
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

/// AG-6 (review B of stage 5): the refusal of an unknown command names the ids that were likely meant, and why a
/// command of a plugin may be missing — not "enable the plugin", which an agent cannot do.
#[test]
fn ag6_an_unknown_command_names_the_nearest_ones() {
    let fixture = Fixture::new(vec![command("a.open", None), command("a.close", None)]);
    let error = fixture.catalog.check("a.opne", &context(&[])).unwrap_err();
    assert_eq!(error.code, "commands.unknown");
    assert!(
        error
            .fix
            .starts_with("correct the id; the nearest are `a.open`, `a.close`."),
        "{error}"
    );
    assert!(error.fix.contains("waits for permissions"), "{error}");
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

/// PL-5: what plugins add to a menu, whoever has the commands.
#[test]
fn pl5_a_menu_lists_its_items_by_groups_with_titles_and_availability() {
    let mut open = command("a.open", None);
    open.parameters = vec![parameter("path", true)];
    let mut element = command("a.element", None);
    element.parameters = vec![parameter("element", true), parameter("more", false)];
    let fixture = Fixture::new(vec![
        command("a.copy", None),
        command("a.find", Some("editor")),
        open,
        element,
    ]);
    let window = || Menu::ToolWindow("b.window".into());
    let title = |window: &str, setting: Option<&str>| {
        Menu::ToolWindowTitle(TitleItem {
            window: window.into(),
            setting: setting.map(str::to_owned),
            value: None,
        })
    };
    let one_of_several = Menu::ToolWindowTitle(TitleItem {
        window: "b.window".into(),
        setting: Some("b.order".into()),
        value: Some("time".into()),
    });
    let item = |command: &str, menu, group, order| -> Contribution {
        MenuItem {
            command: command.into(),
            menu,
            group,
            order,
        }
        .into()
    };
    let items = vec![
        item("a.find", Menu::Editor, 20, 1),
        item("a.copy", Menu::Editor, 10, 2),
        item("a.find", Menu::Editor, 10, 1),
        item("a.copy", Menu::Editor, 10, 1),
        // Nothing to pass, and nobody who has it.
        item("a.open", Menu::Editor, 1, 1),
        item("a.element", Menu::Editor, 1, 1),
        item("absent.command", Menu::Editor, 1, 1),
        item("a.element", window(), 5, 1),
        item("a.open", window(), 1, 1),
        item("a.copy", window(), 1, 1),
        item("a.copy", Menu::ToolWindow("b.other".into()), 1, 1),
        item("a.element", title("b.window", None), 2, 1),
        item("a.copy", title("b.window", Some("b.mark")), 1, 1),
        item("a.find", one_of_several, 3, 1),
        item("a.open", title("b.window", None), 1, 1),
        item("a.find", title("b.other", None), 1, 1),
    ];
    let registry = fixture.catalog.registry();
    registry
        .register(testing::plugin("b", items), TrustLevel::BuiltIn)
        .unwrap();

    let menu = |menu: Menu, keys: &[&str], locale: &str| {
        let entries = fixture.catalog.menu(&menu, &context(keys), locale);
        let entries = entries.into_iter().map(|entry| {
            let MenuEntry {
                command,
                title,
                group,
                is_available,
                takes_element,
                mark,
            } = entry;
            assert_eq!(
                title,
                if locale == "ru" {
                    "Заголовок"
                } else {
                    "Title"
                }
            );
            let inactive = if is_available { "" } else { " inactive" };
            let element = if takes_element { " element" } else { "" };
            let mark = mark.map_or_else(String::new, |mark| match mark.value {
                Some(value) => format!(" [{} = {value}]", mark.setting),
                None => format!(" [{}]", mark.setting),
            });
            format!("{group} {command}{inactive}{element}{mark}")
        });
        entries.collect::<Vec<_>>()
    };
    assert_eq!(
        menu(Menu::Editor, &["editor"], "en"),
        ["10 a.find", "10 a.copy", "10 a.copy", "20 a.find"]
    );
    assert_eq!(
        menu(Menu::Editor, &[], "ru"),
        [
            "10 a.find inactive",
            "10 a.copy",
            "10 a.copy",
            "20 a.find inactive"
        ]
    );
    assert_eq!(
        menu(window(), &[], "en"),
        ["1 a.copy", "5 a.element element"]
    );
    // The menu in the title of the window, whatever marks its items have.
    assert_eq!(
        menu(title("b.window", None), &[], "en"),
        [
            "1 a.copy [b.mark]",
            "2 a.element element",
            "3 a.find inactive [b.order = time]"
        ]
    );
}

/// U7: the mark of an item is a setting that is yes, or the one of several values that the setting has.
#[test]
fn u7_the_mark_of_an_item_is_the_value_of_its_setting() {
    struct Known;
    impl Settings for Known {
        fn get(&self, key: String) -> Result<Value, ApiError> {
            match key.as_str() {
                "b.shown" => Ok(Value::Boolean(true)),
                "b.hidden" => Ok(Value::Boolean(false)),
                "b.order" => Ok(Value::Text("time".into())),
                _ => {
                    Err(ErrorCode::SettingsUnknown.error("test", "no such setting", "one", "none"))
                }
            }
        }
    }
    let is_on = |setting: &str, value: Option<&str>| {
        let mark = Mark {
            setting: setting.into(),
            value: value.map(str::to_owned),
        };
        mark.is_on(&Known)
    };
    assert_eq!(is_on("b.shown", None), Some(true));
    assert_eq!(is_on("b.hidden", None), Some(false));
    assert_eq!(is_on("b.order", Some("time")), Some(true));
    assert_eq!(is_on("b.order", Some("name")), Some(false));
    // The setting is of another kind, or is not there: no mark at all.
    assert_eq!(is_on("b.order", None), None);
    assert_eq!(is_on("b.shown", Some("true")), None);
    assert_eq!(is_on("b.absent", None), None);
}

/// A command that the core does itself is checked and counted like any other.
#[test]
fn ar4_a_command_that_is_run_here_is_checked_and_counted() {
    let mut find = command("a.find", Some("editor"));
    find.parameters = vec![parameter("text", false)];
    let fixture = Fixture::new(vec![find]);
    let done = std::cell::RefCell::new(Vec::new());
    let run = |id: &str, args, keys: &[&str]| {
        fixture
            .catalog
            .run_here(id, args, &context(keys), |args: Vec<Argument>| {
                done.borrow_mut().push(args.len());
                Ok(())
            })
    };
    let text = || vec![Argument::new("text", "x")];
    assert_eq!(run("a.find", text(), &["editor"]), Ok(Ok(())));
    assert_eq!(*done.borrow(), [1], "at once");
    assert!(fixture.calls().is_empty(), "not with the handler");
    for (error, code) in [
        (run("a.find", text(), &[]), "commands.unavailable"),
        (run("a.absent", text(), &[]), "commands.unknown"),
        (
            run("a.find", vec![Argument::new("word", "x")], &["editor"]),
            "commands.invalid-arguments",
        ),
    ] {
        assert_eq!(error.unwrap_err().code, code);
    }
    assert_eq!(*done.borrow(), [1]);
    let stats = || fixture.catalog.registry().stats("a").unwrap();
    assert_eq!((stats().calls, stats().errors), (1, 0));

    let broken = |code: fn(Vec<Argument>) -> Result<(), ApiError>| {
        let context = context(&["editor"]);
        let result = fixture
            .catalog
            .run_here("a.find", Vec::new(), &context, code);
        result.unwrap().unwrap_err()
    };
    let error = broken(|_| panic!("broken on purpose"));
    assert_eq!(error.code, "call.panic");
    assert_eq!(error.place, "plugin a, command a.find");
    assert!(error.message.contains("broken on purpose"), "{error}");
    let failed = broken(|_| {
        Err(crate::error::ErrorCode::CommandsUnknown.error("command a.other", "none", "one", "fix"))
    });
    assert_eq!(failed.code, "commands.unknown");
    assert_eq!((stats().calls, stats().errors), (3, 2));
    assert_eq!(stats().last_error, Some(failed));
}

/// UI-2, PL-5: a command with the parameter `element` gets the node selected in the tool window of the
/// context, whoever runs it with the context (its keys, a button of the window, Find Action); one that was
/// given an element keeps it, a command without the parameter, or with another kind, gets none. No condition
/// sees the element.
#[test]
fn ui2_a_command_with_the_parameter_element_gets_the_selected_node_of_the_context() {
    let mut run = command("a.run", Some("tool-window == a.scripts"));
    run.parameters = vec![parameter(ELEMENT, false)];
    let mut number = command("a.number", None);
    number.parameters = vec![Parameter {
        name: ELEMENT.into(),
        kind: ValueKind::Integer,
        required: false,
    }];
    let fixture = Fixture::new(vec![run, command("a.other", None), number]);
    let mut selected = ContextKeys::new();
    selected.set("tool-window", "a.scripts");
    selected.set_element("package.json::build");
    assert_eq!(selected.element(), Some("package.json::build"));
    assert!(!selected.contains(ELEMENT));
    for id in ["a.run", "a.other", "a.number"] {
        fixture
            .catalog
            .run(id, Vec::new(), &selected)
            .unwrap()
            .detach();
    }
    assert_eq!(
        fixture.calls(),
        ["run a.run element", "run a.other", "run a.number"]
    );

    let mut nothing = ContextKeys::new();
    nothing.set("tool-window", "a.scripts");
    let got = std::cell::RefCell::new(Vec::new());
    let run_here = |args: Vec<Argument>, context: &ContextKeys| {
        let done = fixture.catalog.run_here("a.run", args, context, |args| {
            got.borrow_mut().push(args);
            Ok(())
        });
        assert_eq!(done, Ok(Ok(())));
    };
    run_here(Vec::new(), &selected);
    run_here(vec![Argument::new(ELEMENT, "given")], &selected);
    run_here(Vec::new(), &nothing);
    let expected = [
        vec![Argument::new(ELEMENT, "package.json::build")],
        vec![Argument::new(ELEMENT, "given")],
        Vec::new(),
    ];
    assert_eq!(*got.borrow(), expected);
    assert_eq!(
        selected.values("tool-window").collect::<Vec<_>>(),
        ["a.scripts"]
    );
}

/// U10: where several nodes are selected, a command with the parameter `elements` gets them all besides the one of `element`;
/// a command without it, or one that was given an element, does not.
#[test]
fn u10_a_command_with_the_parameter_elements_gets_all_the_selected_nodes() {
    let elements = |kind| Parameter {
        name: ELEMENTS.into(),
        kind,
        required: false,
    };
    let mut all = command("a.all", None);
    all.parameters = vec![parameter(ELEMENT, false), elements(ValueKind::Texts)];
    let mut one = command("a.one", None);
    one.parameters = vec![parameter(ELEMENT, false)];
    let mut other = command("a.other", None);
    other.parameters = vec![parameter(ELEMENT, false), elements(ValueKind::Text)];
    let fixture = Fixture::new(vec![all, one, other]);
    let got = |id: &str, args: Vec<Argument>, context: &ContextKeys| {
        let got = std::cell::RefCell::new(Vec::new());
        let done = fixture.catalog.run_here(id, args, context, |args| {
            *got.borrow_mut() = args;
            Ok(())
        });
        assert_eq!(done, Ok(Ok(())));
        got.into_inner()
    };
    let several = vec!["a.ts".to_owned(), "b.ts".to_owned()];
    let mut selected = ContextKeys::new();
    selected.set_element("b.ts");
    let b = Argument::new(ELEMENT, "b.ts");
    assert_eq!(
        got("a.all", Vec::new(), &selected),
        std::slice::from_ref(&b)
    );
    selected.set_elements(several.clone());
    let both = [b.clone(), Argument::new(ELEMENTS, several)];
    assert_eq!(got("a.all", Vec::new(), &selected), both);
    assert_eq!(
        got("a.one", Vec::new(), &selected),
        std::slice::from_ref(&b)
    );
    assert_eq!(got("a.other", Vec::new(), &selected), [b]);
    let given = Argument::new(ELEMENT, "c.ts");
    assert_eq!(got("a.all", vec![given.clone()], &selected), [given]);
}

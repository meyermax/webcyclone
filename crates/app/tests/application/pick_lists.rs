//! GIT-4, AR-4, AR-5, UI-8: the core side of the lists of choices and of the prompts for a line of text
//! (docs/decisions/0057) with the sample `minigit` (`crates/app/tests/plugin_api/stage3.rs`) and a list of
//! a test plugin that answers late: above a status item and in the middle of the window, loading without
//! holding what is typed, the filter, the choice, Escape, a prompt that asks again with what was typed, a
//! contribution that goes, the windows of two projects. They need no built-in plugin (AR-1).

use std::{rc::Rc, sync::Arc};

use gpui_kit::{Entity, TestAppContext};
use webcyclone_app::Startup;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        search::CommandTarget,
        texts::{Label, Message},
    },
};
use webcyclone_ui::pick_lists::{PickListView, TextPromptView};

use crate::{
    stage3,
    support::{Profile, Running},
};

/// Without the built-in plugins: the provider of version control is one (`contribution.only-one`), and the
/// built-in `git` has one.
fn with_minigit(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut problems = Vec::new();
    let late = Late::plugin(host.clone());
    for plugin in [stage3::git(host.clone()), late] {
        problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    }
    assert!(problems.is_empty(), "{problems:?}");
    problems
}

fn start_with_minigit(profile: &Rc<Profile>, cx: &TestAppContext) -> Running {
    let startup = Startup {
        register_plugins: with_minigit,
        ..profile.startup()
    };
    profile.start_with(startup, cx)
}

/// A plugin whose list answers after a second, with its items in two groups.
struct Late {
    host: Host,
}

const LATE_LIST: &str = "late.list";
const LATE_SHOW: &str = "late.show";
const LATE_CHOOSE: &str = "late.choose";

impl Late {
    fn plugin(host: Host) -> Plugin {
        let late = Arc::new(Self { host });
        let command = |id: &str, parameters| -> webcyclone_core::api::manifest::Contribution {
            Command {
                id: id.into(),
                title_key: "title".into(),
                condition: None,
                parameters,
            }
            .into()
        };
        Plugin {
            manifest: Manifest {
                id: "late".into(),
                name_key: "title".into(),
                version: "0.1.0".into(),
                api_version: "0.4.0".into(),
                contributions: vec![
                    PickList {
                        id: LATE_LIST.into(),
                        title_key: "list".into(),
                        placeholder_key: Some("filter".into()),
                    }
                    .into(),
                    command(LATE_SHOW, Vec::new()),
                    command(
                        LATE_CHOOSE,
                        vec![webcyclone_core::api::commands::Parameter {
                            name: "name".into(),
                            kind: webcyclone_core::api::values::ValueKind::Text,
                            required: true,
                        }],
                    ),
                ],
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "title = \"Late\"\nlist = \"Fruits\"\nfilter = \"Filter fruits\"\n\
                           add = \"Add a fruit…\"\nsweet = \"Sweet\"\nsour = \"Sour\""
                        .into(),
                }],
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers {
                command_handler: Some(late.clone()),
                pick_list_handler: Some(late),
                ..Handlers::default()
            },
        }
    }
}

impl CommandHandler for Late {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                LATE_SHOW => self
                    .host
                    .pick_lists
                    .show(LATE_LIST.into(), None, PickAnchor::Center),
                // What was chosen is told with a list of what it was.
                _ => {
                    let chosen = args
                        .into_iter()
                        .next()
                        .map(|arg| format!("{:?}", arg.value));
                    self.host
                        .pick_lists
                        .show(LATE_LIST.into(), chosen, PickAnchor::Center)
                }
            }
        })
    }
}

impl PickListHandler for Late {
    fn items(
        &self,
        _list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            self.host.background.sleep(1000).await;
            let item = |name: &str, group: &str, pinned| PickItem {
                label: match pinned {
                    true => Label::Message(Message::new("add")),
                    false => Label::Data(name.into()),
                },
                detail: (name == "lemon").then(|| "yellow".into()),
                icon: None,
                group_key: (!group.is_empty()).then(|| group.into()),
                pinned,
                command: CommandTarget {
                    command: LATE_CHOOSE.into(),
                    arguments: vec![Argument::new("name", name)],
                },
            };
            let mut items = vec![
                item("apple", "sweet", false),
                item("lemon", "sour", false),
                item("add", "", true),
                item("pear", "sweet", false),
                item("lime", "sour", false),
            ];
            if let Some(chosen) = context {
                items.insert(0, item(&format!("chosen {chosen}"), "", false));
            }
            Ok(items)
        })
    }
}

impl Running {
    fn pick_list(&self) -> Option<Entity<PickListView>> {
        let list = self.update(|_, cx| self.app.main_window.read(cx).pick_list());
        list.filter(|list| self.update(|_, cx| list.read(cx).is_open()))
    }

    /// The rows of the open list, its title first.
    fn picks(&self) -> Option<Vec<String>> {
        let list = self.pick_list()?;
        self.update(|_, cx| {
            let list = list.read(cx);
            let mut rows = vec![format!("[{}]", list.title())];
            rows.extend(list.rows());
            Some(rows)
        })
    }

    fn picked(&self) -> Option<String> {
        let list = self.pick_list()?;
        self.update(|_, cx| list.read(cx).highlighted(cx))
    }

    /// A list in the middle of the window: the palette of the window.
    fn in_the_middle(&self) -> bool {
        self.update(|_, cx| {
            let main_window = self.app.main_window.read(cx);
            main_window.palette::<PickListView>().is_some()
        })
    }

    fn anchor(&self) -> Option<String> {
        self.update(|_, cx| {
            let main_window = self.app.main_window.read(cx);
            main_window.pick_list_anchor().map(str::to_owned)
        })
    }

    fn prompt(&self) -> Option<Entity<TextPromptView>> {
        let prompt = self.update(|_, cx| self.app.main_window.read(cx).text_prompt());
        prompt.filter(|prompt| self.update(|_, cx| prompt.read(cx).is_open()))
    }

    /// The title, the text and the error of the open prompt.
    fn asked(&self) -> Option<(String, String, Option<String>)> {
        let prompt = self.prompt()?;
        self.update(|_, cx| {
            let prompt = prompt.read(cx);
            let error = prompt.error().map(str::to_owned);
            Some((prompt.title().to_owned(), prompt.text(cx), error))
        })
    }

    fn status_item(&self, id: &str) -> Option<String> {
        let items = self.app.services.status_items.items("en");
        let item = items.into_iter().find(|item| item.id == id)?;
        Some(item.text)
    }

    fn wait_a_second(&self) {
        self.cx
            .borrow()
            .executor()
            .advance_clock(std::time::Duration::from_millis(1100));
        self.settle();
    }
}

fn branch(name: &str) -> Vec<Argument> {
    vec![Argument::new("branch", name)]
}

/// GIT-4, UI-7, AR-5: the list of a plugin opens above its status item, its texts from the resources of the
/// plugin, the pinned action first, the branches in their group with their details; typing filters, Enter runs
/// the command of the item, which shows the actions of the branch, and their command changes the item.
#[gpui_kit::test]
fn git4_a_list_opens_above_the_status_item_and_runs_what_is_chosen(cx: &mut TestAppContext) {
    let running = start_with_minigit(&Profile::new(), cx);
    // The status item of the sample shows the branch it checked out last.
    running.execute("minigit.checkout", branch("main"));
    assert_eq!(
        running.status_item("minigit.branch").as_deref(),
        Some("main")
    );

    running.execute("minigit.show-branches", Vec::new());
    assert_eq!(running.anchor().as_deref(), Some("minigit.branch"));
    assert_eq!(
        running.picks().unwrap(),
        [
            "[Git Branches]",
            "New Branch…",
            "# Local",
            "main — origin",
            "feature — origin",
        ]
    );
    assert_eq!(running.picked().as_deref(), Some("New Branch…"));
    running.type_text("fea");
    assert_eq!(
        running.picks().unwrap(),
        [
            "[Git Branches]",
            "New Branch…",
            "# Local",
            "feature — origin"
        ]
    );
    assert_eq!(running.picked().as_deref(), Some("feature — origin"));
    running.press("enter");
    // The actions of the branch: the same list with the branch as its context, above the same item.
    assert_eq!(running.anchor().as_deref(), Some("minigit.branch"));
    assert_eq!(running.picks().unwrap(), ["[Git Branches]", "Checkout"]);
    running.press("enter");
    assert!(running.pick_list().is_none(), "closed by the choice");
    assert_eq!(
        running.status_item("minigit.branch").as_deref(),
        Some("feature")
    );
}

/// GIT-4: Escape closes the list and runs nothing; a list without its status item is shown in the middle.
#[gpui_kit::test]
fn git4_escape_closes_the_list_and_a_list_without_its_item_is_in_the_middle(
    cx: &mut TestAppContext,
) {
    let running = start_with_minigit(&Profile::new(), cx);
    // The item says nothing yet, so it is not shown.
    assert_eq!(running.status_item("minigit.branch"), None);
    running.execute("minigit.show-branches", Vec::new());
    assert_eq!(running.anchor(), None);
    assert!(running.in_the_middle(), "in the middle, as a palette");
    assert_eq!(running.picks().unwrap()[0], "[Git Branches]");
    // With something typed: one Escape closes the list, it does not only clear the field.
    running.type_text("ma");
    running.press("escape");
    assert!(running.pick_list().is_none(), "one Escape closes it");
    assert!(!running.in_the_middle());
    assert_eq!(running.status_item("minigit.branch"), None, "nothing ran");

    running.execute("minigit.checkout", branch("main"));
    running.execute("minigit.show-branches", Vec::new());
    assert_eq!(running.anchor().as_deref(), Some("minigit.branch"));
    running.type_text("fe");
    running.press("escape");
    assert!(running.pick_list().is_none(), "one Escape closes it");
    assert_eq!(running.anchor(), None);
    assert_eq!(
        running.status_item("minigit.branch").as_deref(),
        Some("main")
    );
}

/// AR-4, GIT-4: the list opens at once and says that it loads; what is typed meanwhile stays in its field and
/// filters the items when they come; the pinned item is shown whatever is typed, the groups keep their order.
#[gpui_kit::test]
fn ar4_a_list_says_that_it_loads_and_takes_what_is_typed_meanwhile(cx: &mut TestAppContext) {
    let running = start_with_minigit(&Profile::new(), cx);
    running.execute(LATE_SHOW, Vec::new());
    assert_eq!(running.picks().unwrap(), ["[Fruits]", "(Loading…)"]);
    running.type_text("l");
    assert_eq!(running.picks().unwrap(), ["[Fruits]", "(Loading…)"]);
    running.wait_a_second();
    assert_eq!(
        running.picks().unwrap(),
        [
            "[Fruits]",
            "Add a fruit…",
            "# Sweet",
            "apple",
            "# Sour",
            "lemon — yellow",
            "lime",
        ]
    );
    assert_eq!(running.picked().as_deref(), Some("apple"), "the best match");
    running.type_text("im");
    assert_eq!(
        running.picks().unwrap(),
        ["[Fruits]", "Add a fruit…", "# Sour", "lime"]
    );
    running.press("enter");
    // The command of the item got its arguments: it shows the list again with what was chosen.
    running.wait_a_second();
    let picks = running.picks().unwrap();
    assert_eq!(picks[1], "Add a fruit…");
    assert_eq!(picks[2], "chosen Text(\"lime\")");
    running.type_text("zzz");
    assert_eq!(
        running.picks().unwrap(),
        ["[Fruits]", "Add a fruit…", "(Nothing matches)"]
    );
}

/// GIT-4: the prompt shows its title and field; an answer the plugin does not take is asked again with what
/// was typed and why; Escape runs nothing; Enter gives the command the text.
#[gpui_kit::test]
fn git4_a_prompt_asks_again_with_what_was_typed_and_why(cx: &mut TestAppContext) {
    let running = start_with_minigit(&Profile::new(), cx);
    running.execute("minigit.ask-new-branch", Vec::new());
    assert_eq!(
        running.asked(),
        Some(("New Branch".to_owned(), String::new(), None))
    );
    running.type_text("   ");
    running.press("enter");
    // Asked again: the text is the one typed, the error says why.
    assert_eq!(
        running.asked(),
        Some((
            "New Branch".to_owned(),
            "   ".to_owned(),
            Some("A branch needs a name".to_owned())
        ))
    );
    // The text is selected: typing replaces it.
    running.type_text("topic");
    assert_eq!(running.asked().unwrap().1, "topic");
    running.press("escape");
    assert!(running.prompt().is_none());
    assert_eq!(running.status_item("minigit.branch"), None, "nothing ran");

    running.execute("minigit.ask-new-branch", Vec::new());
    running.type_text("topic");
    running.press("enter");
    assert!(running.prompt().is_none());
    assert_eq!(
        running.status_item("minigit.branch").as_deref(),
        Some("topic")
    );
}

/// REL-1, GIT-4: a list and a prompt whose plugin is removed close; nothing is left over the window.
#[gpui_kit::test]
fn rel1_a_list_and_a_prompt_close_when_their_plugin_goes(cx: &mut TestAppContext) {
    let running = start_with_minigit(&Profile::new(), cx);
    running.execute("minigit.checkout", branch("main"));
    running.execute("minigit.show-branches", Vec::new());
    assert!(running.pick_list().is_some());
    running.app.registry.unregister("minigit").unwrap();
    running.settle();
    assert!(running.pick_list().is_none());
    assert_eq!(running.anchor(), None);

    running.execute(LATE_SHOW, Vec::new());
    assert!(running.pick_list().is_some());
    running.app.registry.unregister("late").unwrap();
    running.settle();
    assert!(running.pick_list().is_none());
    assert!(!running.in_the_middle());
}

/// UI-8: each project shows what its plugins ask in its own window.
#[gpui_kit::test]
fn ui8_a_list_is_shown_in_the_window_of_its_project(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let one = start_with_minigit(&profile, cx);
    let other = profile.of_the_same_user();
    let startup = Startup {
        register_plugins: with_minigit,
        ..other.startup()
    };
    let two = other.open_with_in(startup, &one);
    two.execute("minigit.checkout", branch("two"));
    two.execute("minigit.show-branches", Vec::new());
    one.settle();
    assert!(two.pick_list().is_some());
    assert!(one.pick_list().is_none(), "not in the other window");
    assert_eq!(one.status_item("minigit.branch"), None);
    one.execute("minigit.ask-new-branch", Vec::new());
    two.settle();
    assert!(one.prompt().is_some());
    assert!(two.prompt().is_none());
    assert!(
        two.pick_list().is_some(),
        "the list of the other window stays"
    );
}

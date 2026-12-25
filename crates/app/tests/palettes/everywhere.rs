//! What a query of Search Everywhere can be besides a name, and what of the results is shown: the steps between the
//! groups with the rows for more, the calculator, the groups of commands, the filter and the tab Git (N56, NV-58,
//! NV-64, NV-66, NV-67, GT-24, docs/decisions/0185).

use std::sync::Arc;

use super::*;
use webcyclone_core::api::{
    BoxFuture, Handlers, Host,
    commands::Argument,
    errors::ApiError,
    search::{CommandTarget, SearchQuery, SearchResult},
    search_handler::SearchHandler,
};
use webcyclone_ui::{
    palettes::filter,
    plugin::{GIT_TAB_SETTING, RECENT_FILES_FIRST_SETTING},
    settings_window::{SETTINGS_WINDOW_ID, setting_key},
    testing::{click, element, press_keys},
};

fn everywhere(project: &TestProject, tab: Tab, query: &str) -> Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, Kind::Everywhere(tab));
    typed(&mut rt, query);
    rt
}

/// Types the text; the rows are the ones for it.
fn typed(rt: &mut Runtime<State>, text: &str) {
    type_at_once(rt, text);
    settle(rt, 2);
}

fn query(s: &State) -> Option<&str> {
    Some(s.palettes.open.as_ref()?.query.text.as_str())
}

/// The highlighted row with the group it is in: the first row of a group has its name, even when it cannot be chosen.
fn highlighted(rt: &Runtime<State>) -> (String, Option<String>) {
    let palette = rt.state.palettes.open.as_ref().unwrap();
    let to_the_row = &palette.rows[..=palette.selected.unwrap()];
    let group = to_the_row.iter().rev().find_map(|row| row.group.clone());
    (to_the_row.last().unwrap().label.clone(), group)
}

/// A plugin that finds an action of its own for any query.
struct Another(Host);

impl SearchHandler for Another {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let found = SearchResult {
                label: "The cart of another".into(),
                matches: Vec::new(),
                detail: None,
                icon: None,
                rank: i32::MAX,
                target: SearchTarget::Command(CommandTarget {
                    command: "another.open".into(),
                    arguments: vec![Argument::new("path", "")],
                }),
            };
            self.0.search.add(query.run, vec![found]).map(|_| ())
        })
    }
}

fn add_another(rt: &Runtime<State>) {
    let opened = rt.state.project.as_ref().unwrap();
    let source = search_source("another.actions", SearchKind::Actions);
    let mut plugin = webcyclone_core::testing::plugin("another", vec![source.into()]);
    let host = opened.registry.host_of(&opened.host, "another");
    plugin.handlers = Handlers {
        search_handler: Some(Arc::new(Another(host))),
        ..Handlers::default()
    };
    let registered = opened.registry.register(plugin, TrustLevel::BuiltIn);
    registered.unwrap();
}

/// N56, NV-64: eight files and a row for the others; Page Down and Command with an arrow go from group to group; Enter
/// on the row for the others puts the ninth file in its place, and the palette stays.
#[test]
fn n56_nv64_the_groups_and_what_more_they_have() {
    let project = (10..22).fold(support::project(), |project, number| {
        project.file(&format!("find{number}.ts"), "let x;\n")
    });
    let mut rt = everywhere(&project, Tab::All, "find");
    let files = |s: &State| {
        let labels = palettes::labels(s).into_iter();
        let files = labels.filter(|label| label.ends_with(".ts"));
        files.count()
    };
    wait_until(&mut rt, "the first files", |s| {
        files(s) == 8 && palettes::labels(s)[8] == "… more"
    });
    // The highlight has stayed on the row it was on when the files came.
    rt.update(|s, _| s.palettes.open.as_mut().unwrap().selected = Some(0));
    assert_eq!(highlighted(&rt).1.as_deref(), Some("Files"));
    press(&mut rt, Key::PageDown);
    assert_eq!(highlighted(&rt).1.as_deref(), Some("Actions"));
    let selected = |s: &State| s.palettes.open.as_ref().and_then(|it| it.selected);
    press_keys(&mut rt, "cmd-up");
    assert_eq!(selected(&rt.state), Some(0), "the first of the files");
    press_keys(&mut rt, "cmd-down");
    assert_eq!(highlighted(&rt).1.as_deref(), Some("Actions"));
    press(&mut rt, Key::PageUp);

    (0..8).for_each(|_| press(&mut rt, Key::Down));
    assert_eq!(highlighted(&rt).0, "… more");
    press(&mut rt, Key::Enter);
    assert_eq!(selected(&rt.state), Some(8));
    wait_until(&mut rt, "all the files", |s| files(s) == 12);
    assert!(highlighted(&rt).0.ends_with(".ts"));
    let others = rows(&rt);
    assert_ne!(others[12], "… more", "{others:?}");
    // Another query begins with the first rows again.
    typed(&mut rt, "1");
    wait_until(&mut rt, "the first files again", |s| files(s) == 8);
}

/// N56, NV-66: an expression is worked out in the first row, and Enter copies the result.
#[test]
fn n56_nv66_the_calculator_copies_its_result() {
    let project = project();
    let clipboard = rune::clipboard::memory();
    let mut rt = window(&project);
    rt.use_clipboard(&clipboard);
    open(&mut rt, Kind::Everywhere(Tab::All));
    typed(&mut rt, "=2*24");
    let first = &rt.state.palettes.open.as_ref().unwrap().rows[0];
    assert_eq!(first.target, Target::Copy("48".into()));
    assert_eq!(first.group.as_deref(), Some("Calculator"));
    press(&mut rt, Key::Enter);
    assert!(rt.state.palettes.open.is_none());
    let copied = clipboard.content();
    assert_eq!(copied.map(|it| it.text().to_owned()).as_deref(), Some("48"));
}

/// N56, NV-66: `/` lists the groups of commands, a chosen one goes into the field and lists its commands; a setting
/// that is on is turned off by Enter in its row; a path is looked for as before.
#[test]
fn n56_nv66_the_groups_of_commands() {
    let project = project();
    let mut rt = everywhere(&project, Tab::All, "/");
    let labels = rows(&rt);
    assert_eq!(labels[0], "/settings");
    assert!(labels.contains(&"/git".to_owned()), "{labels:?}");
    typed(&mut rt, "gi");
    assert_eq!(rows(&rt), ["/git"]);
    press(&mut rt, Key::Enter);
    assert_eq!(query(&rt.state), Some("/git "));
    let is_of_git =
        |target: &Target| matches!(target, Target::Action(id) if id.starts_with("git."));
    let found = &rt.state.palettes.open.as_ref().unwrap().rows;
    assert!(found.len() > 5 && found.iter().all(|row| is_of_git(&row.target)));
    let before = found.len();
    typed(&mut rt, "branch");
    let after = rows(&rt).len();
    assert!(after > 0 && after < before, "{:?}", rows(&rt));

    press(&mut rt, Key::Escape);
    open(&mut rt, Kind::Everywhere(Tab::All));
    typed(&mut rt, "/settings ");
    let all = rows(&rt);
    assert!(all.len() > 10 && all.is_sorted(), "{all:?}");
    typed(&mut rt, "recent-files-first");
    let state = |s: &State| {
        let palette = s.palettes.open.as_ref()?;
        let row = palette.rows.first()?;
        (row.label == RECENT_FILES_FIRST_SETTING).then_some(row.decor.is_on?)
    };
    assert_eq!(state(&rt.state), Some(true));
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the setting is off", |s| state(s) == Some(false));
    press(&mut rt, Key::Escape);

    open(&mut rt, Kind::Everywhere(Tab::All));
    typed(&mut rt, "/components/MainMenu");
    wait_until(&mut rt, "the file", |s| {
        palettes::labels(s).first().map(String::as_str) == Some("MainMenu.tsx")
    });
}

/// N56, NV-66: a setting with another kind of value is shown in the window of the settings.
#[test]
fn n56_nv66_a_setting_with_a_value_is_opened() {
    let project = project();
    let mut rt = everywhere(&project, Tab::All, "/settings git.path");
    assert_eq!(rows(&rt)[0], "git.path");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(rt.state.palettes.open.is_none());
    assert!(rt.find(SETTINGS_WINDOW_ID).is_some());
    assert!(rt.find(&setting_key("git.path")).is_some());
    assert!(rt.find(&setting_key(GIT_TAB_SETTING)).is_none());
}

/// N56, NV-58: a language that is left out takes its files away, and a group its rows; Show All brings them back.
#[test]
fn n56_nv58_the_filter_leaves_kinds_out() {
    let project = support::project()
        .file("cart.ts", "let cart;\n")
        .file("cart.css", ".cart {}\n");
    let mut rt = everywhere(&project, Tab::Files, "cart");
    let sorted = |s: &State| {
        let mut labels = palettes::labels(s);
        labels.sort_unstable();
        labels
    };
    let both = ["cart.css", "cart.ts"];
    wait_until(&mut rt, "both files", |s| sorted(s) == both);
    assert!(rt.find(filter::FILTERS_ID).is_none());
    click(&mut rt, filter::FILTER_ID);
    settle(&mut rt, 2);
    click(&mut rt, &filter::key_of("css"));
    wait_until(&mut rt, "one file", |s| sorted(s) == ["cart.ts"]);
    // The filter is a part of the window: another palette has it too.
    press(&mut rt, Key::Escape);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    typed(&mut rt, "cart");
    wait_until(&mut rt, "one file again", |s| sorted(s) == ["cart.ts"]);
    click(&mut rt, filter::ALL_ID);
    wait_until(&mut rt, "both files again", |s| sorted(s) == both);

    rt.update(|s, tx| palettes::open_palette(s, Kind::Everywhere(Tab::All), tx));
    let groups = |s: &State| -> Vec<String> {
        let rows = s.palettes.open.iter().flat_map(|palette| &palette.rows);
        rows.filter_map(|row| row.group.clone()).collect()
    };
    wait_until(&mut rt, "the files are a group", |s| {
        groups(s).contains(&"Files".to_owned())
    });
    settle(&mut rt, 2);
    click(&mut rt, &filter::key_of(Tab::Files.id()));
    wait_until(&mut rt, "no group of files", |s| {
        !groups(s).contains(&"Files".to_owned())
    });
}

/// N56, NV-67, GT-24: the tab Git finds branches, tags and commits by their messages and their hashes; Enter shows the
/// commit in the log. Other searches of actions get nothing of them, and without the setting there is no tab.
#[test]
fn n56_nv67_the_tab_git() {
    const LOG: &str = "git.log";
    let project = support::project().file("one.ts", "1\n");
    let git = |arguments: &[&str]| support::git(project.root(), arguments);
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Tester"]);
    git(&["config", "user.email", "tester@example.org"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "Add the cart"]);
    git(&["tag", "cart-1"]);
    git(&["checkout", "-q", "-b", "fix-cart"]);
    git(&["commit", "-q", "--allow-empty", "-m", "Mend the menu"]);
    git(&["commit", "-q", "--allow-empty", "-m", "The CART is empty"]);
    let first = git(&["rev-parse", "main"]).trim().to_owned();

    let mut rt = window(&project);
    add_another(&rt);
    open(&mut rt, Kind::Everywhere(Tab::Git));
    typed(&mut rt, "cart");
    let all = ["cart-1", "fix-cart", "The CART is empty", "Add the cart"];
    wait_until(&mut rt, "the names and the commits", |s| {
        let mut labels = palettes::labels(s);
        if labels.len() == 4 {
            labels[..2].sort_unstable();
        }
        labels == all
    });
    for _ in 0..4 {
        press(&mut rt, Key::Backspace);
    }
    typed(&mut rt, &first[..7]);
    wait_until(&mut rt, "the commit of the hash", |s| {
        palettes::labels(s) == ["Add the cart"]
    });
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the commit in the log", |s| {
        s.tool_windows.selected_element(LOG).as_deref() == Some(first.as_str())
    });
    assert!(rt.state.palettes.open.is_none());

    open(&mut rt, Kind::Everywhere(Tab::Actions));
    typed(&mut rt, "Mend the menu");
    wait_until(&mut rt, "the search has ended", |s| {
        let live = s.palettes.open.as_ref().and_then(|it| it.live.as_ref());
        live.is_some_and(|live| live.has_ended())
    });
    let actions = rows(&rt);
    assert!(!actions.contains(&"Mend the menu".to_owned()));
    let another = "The cart of another".to_owned();
    assert!(actions.contains(&another), "{actions:?}");

    assert_eq!(element(&rt, Tab::Git.id()).role, "tab");
    let project = rt.state.project.as_ref().unwrap();
    let layer = webcyclone_core::SettingsLayer::User;
    let call = project.settings.set(layer, GIT_TAB_SETTING, false);
    call.unwrap().detach();
    let shown = |s: &State| Tab::shown(s.project.as_ref()).contains(&Tab::Git);
    wait_until(&mut rt, "the tab is gone", |s| !shown(s));
}

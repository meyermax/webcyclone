//! N6: the searches of usages in the tool window Find, over a provider that the test holds: Rerun asks again from where
//! the name is now, Recent Find Usages finds a name again, each name has its tab. The searches in files are tested with
//! the plugin `search`, in `crates/app/tests/find`.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::{
    languages::{Location, Target},
    text::{Position, Range},
};

use super::{RECENT, menu, view};
use crate::{
    editor::language::{
        sample::{Answers, SampleLanguage},
        windows::FIND_WINDOW,
    },
    testing::{
        TestProject, click, element_text, headless, open_file, press_keys, select, settle,
        type_text, until_open, wait_until,
    },
    window::State,
};

pub(crate) const USER: &str = "a.ts";
pub(crate) const OTHER: &str = "b.ts";

/// A project with a name in two files, and the provider that says where its usages are.
pub(crate) struct Window {
    _project: TestProject,
    pub rt: Runtime<State>,
    pub language: Arc<SampleLanguage>,
}

pub(crate) fn place(path: &str, line: u32, start: u32, end: u32) -> Location {
    Location {
        path: path.into(),
        range: Range::new(Position::new(line, start), Position::new(line, end)),
    }
}

pub(crate) fn window() -> Window {
    let project = TestProject::new()
        .file(USER, "let user = 1;\nlet name = 2;\nuser;\nname;\n")
        .file(OTHER, "user;\n");
    window_of(project)
}

fn window_of(project: TestProject) -> Window {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let language = SampleLanguage::new(Answers::default());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open_file(&mut rt, USER);
    Window {
        _project: project,
        rt,
        language,
    }
}

impl Window {
    /// The provider finds these usages from now on.
    pub fn finds(&self, places: Vec<Location>) {
        self.language.says(|answers| {
            answers.places.retain(|(of, _)| *of != Target::Usages);
            answers.places.push((Target::Usages, places));
        });
    }

    /// Find Usages of the name at a place of the text in front.
    fn find_usages(&mut self, at: usize) {
        select(&mut self.rt, at..at);
        press_keys(&mut self.rt, "alt-f7");
    }

    pub fn until_rows(&mut self, rows: &[&str]) {
        wait_until(&mut self.rt, &format!("{rows:?}"), |s| {
            let shown = s.tool_windows.rows(FIND_WINDOW);
            shown.iter().map(|row| row.trim()).eq(rows.iter().copied())
        });
    }

    /// The titles of the tabs, the one in front with a star.
    pub fn tabs(&self) -> Vec<String> {
        let shared = super::service(&self.rt.state).unwrap();
        let searches = shared.find.searches();
        let front = searches.front().map(|search| search.id);
        let tabs = searches.tabs().iter().map(|search| {
            let is_front = Some(search.id) == front;
            format!("{}{}", search.what().title(), ["", "*"][is_front as usize])
        });
        tabs.collect()
    }

    pub fn asked(&self) -> Vec<String> {
        let asked = self.language.asked().into_iter();
        let asked = asked.filter(|asked| asked.contains("Usages")).collect();
        self.language.forget_the_questions();
        asked
    }
}

/// N6: Rerun asks for the usages from where the name is now, and the new places take the place of the outdated ones in
/// the same tab.
#[test]
fn n6_rerun_asks_for_the_usages_from_where_the_name_is() {
    let mut window = window();
    window.finds(vec![place(USER, 2, 0, 4)]);
    window.find_usages(5);
    window.until_rows(&["1 usage of user in 1 file", USER, "user;"]);
    assert_eq!(window.asked().len(), 1);

    open_file(&mut window.rt, USER);
    select(&mut window.rt, 0..0);
    type_text(&mut window.rt, "// more\n");
    wait_until(&mut window.rt, "outdated", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.first().is_some_and(|row| row.contains("outdated"))
    });
    window.finds(vec![place(USER, 3, 0, 4), place(OTHER, 0, 0, 4)]);
    click(
        &mut window.rt,
        &crate::tool_windows::action_key(FIND_WINDOW, super::RERUN),
    );
    window.until_rows(&["2 usages of user in 2 files", USER, "user;", OTHER, "user;"]);
    let asked = window.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("1:4"), "where the name is now: {asked:?}");
    assert_eq!(window.tabs(), ["Usages of user*"]);
}

/// N6: each name has its tab; the same name again, from one of its usages too, comes back to it. Recent Find Usages has
/// them after their tabs were closed, the last one first, and opens the file for the question.
#[test]
fn n6_recent_find_usages_looks_for_a_name_again() {
    let mut window = window();
    window.finds(vec![place(USER, 2, 0, 4)]);
    window.find_usages(5);
    window.until_rows(&["1 usage of user in 1 file", USER, "user;"]);
    window.finds(vec![place(USER, 3, 0, 4)]);
    open_file(&mut window.rt, USER);
    window.find_usages(19);
    window.until_rows(&["1 usage of name in 1 file", USER, "name;"]);
    assert_eq!(window.tabs(), ["Usages of user", "Usages of name*"]);
    window.finds(vec![place(USER, 2, 0, 4)]);
    open_file(&mut window.rt, USER);
    window.find_usages(30);
    window.until_rows(&["1 usage of user in 1 file", USER, "user;"]);
    assert_eq!(window.tabs(), ["Usages of user*", "Usages of name"]);

    for tab in [1, 2] {
        click(&mut window.rt, &view::close_key(tab));
    }
    settle(&mut window.rt, 3);
    assert!(window.tabs().is_empty());
    assert!(!window.rt.state.shell.places.is_shown(FIND_WINDOW));

    // The file is closed: a server knows only the texts that are open.
    open_file(&mut window.rt, USER);
    press_keys(&mut window.rt, "cmd-w");
    wait_until(&mut window.rt, "the file is closed", |s| {
        s.editor.named(USER).is_none()
    });
    window.asked();
    let runner = window.rt.state.project.as_ref().unwrap().runner.clone();
    runner.execute_by_person(RECENT.into(), Vec::new()).unwrap();
    wait_until(&mut window.rt, "the list", |s| s.find_window.menu.is_some());
    settle(&mut window.rt, 2);
    let first = element_text(&window.rt, &menu::item_key("recent-0")).unwrap();
    let second = element_text(&window.rt, &menu::item_key("recent-1")).unwrap();
    assert!(
        first.contains("user") && second.contains("name"),
        "{first} {second}"
    );
    press_keys(&mut window.rt, "enter");
    window.until_rows(&["1 usage of user in 1 file", USER, "user;"]);
    assert_eq!(window.asked().len(), 1);
    assert_eq!(window.tabs(), ["Usages of user*"]);
}

/// The setting of a switch from the menu under the funnel, by the number of its line.
fn choose_in_the_menu(window: &mut Window, item: usize) {
    use crate::editor::code_view::menu as options;
    click(&mut window.rt, view::OPTIONS);
    settle(&mut window.rt, 2);
    click(&mut window.rt, &options::item_key(item));
    settle(&mut window.rt, 2);
}

const PAGE: &str =
    "import { user } from './user';\nclass Page {\n  open() {\n    user(user.name);\n  }\n}\n";

/// N32: the menu under the funnel groups the places and leaves some out; the keys do it too, and it stays for the next
/// search.
#[test]
fn n32_the_places_are_grouped_and_filtered() {
    let project = TestProject::new()
        .file(USER, "let user = 1;\nuser = 2;\n")
        .file("packages/web/package.json", "{}\n")
        .file("packages/web/src/page.ts", PAGE);
    let mut window = window_of(project);
    let page = "packages/web/src/page.ts";
    window.finds(vec![
        place(USER, 1, 0, 4),
        place(page, 0, 9, 13),
        place(page, 3, 4, 8),
        place(page, 3, 9, 13),
    ]);
    window.find_usages(5);
    let all = "4 usages of user in 2 files";
    let (import, call) = ("import { user } from './user';", "user(user.name);");
    window.until_rows(&[all, USER, "user = 2;", page, import, call]);

    // By kinds: the call and the read of one line are two rows then.
    choose_in_the_menu(&mut window, 0);
    window.until_rows(&[
        all,
        "Imports",
        page,
        import,
        "Function calls",
        page,
        call,
        "Write access",
        USER,
        "user = 2;",
        "Read access",
        page,
        call,
    ]);
    press_keys(&mut window.rt, "ctrl-t ctrl-m ctrl-p ctrl-s");
    window.until_rows(&[
        all,
        USER,
        "user = 2;",
        "packages/web",
        "src",
        "page.ts",
        "Page",
        "open()",
        call,
        import,
    ]);
    press_keys(&mut window.rt, "ctrl-m ctrl-p ctrl-s ctrl-i");
    let without = "3 usages of user in 2 files, 1 hidden";
    window.until_rows(&[without, USER, "user = 2;", page, call]);
    press_keys(&mut window.rt, "ctrl-r");
    let one = "1 usage of user in 1 file, 3 hidden";
    window.until_rows(&[one, USER, "user = 2;"]);

    // Another search is shown in the same way, and the menu says what is off.
    window.finds(vec![place(USER, 1, 0, 4), place(page, 0, 9, 13)]);
    open_file(&mut window.rt, USER);
    window.find_usages(5);
    window.until_rows(&["1 usage of user in 1 file, 1 hidden", USER, "user = 2;"]);
    click(&mut window.rt, view::OPTIONS);
    settle(&mut window.rt, 2);
    let menu = crate::editor::code_view::menu::opened(&window.rt.state).expect("the menu");
    let off = menu.items().filter(|item| !item.is_checked);
    let off: Vec<&str> = off.map(|item| item.title.as_str()).collect();
    assert_eq!(off[off.len() - 2..], ["Read Access", "Imports"]);
}

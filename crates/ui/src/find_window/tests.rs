//! N6: the searches of usages in the tool window Find, over a provider that the test holds: Rerun asks again from where
//! the name is now, Recent Find Usages finds a name again, each name has its tab. The searches in files are tested with
//! the plugin `search`, in `crates/app/tests/find`.

use std::sync::{Arc, Mutex};

use rune::Runtime;
use webcyclone_core::{
    SearchResults, TrustLevel,
    api::{
        BoxFuture,
        code_insight::{Highlight, HighlightKind},
        errors::ApiError,
        languages::{Location, Target},
        search::{Search as _, SearchKind, SearchQuery, SearchResult, SearchTarget},
        search_handler::SearchHandler,
        text::{Position, Range, Span},
    },
    testing::{plugin, search_source},
};

use super::{
    RECENT, SETTINGS, dialog, menu,
    options::{Files, Options},
    view,
};
use crate::{
    editor::language::{
        sample::{Answers, SampleLanguage},
        windows::{FIND_WINDOW, Usages},
    },
    shell::Focus,
    testing::{
        TestProject, click, element, element_text, headless, open_file, press_keys, select, settle,
        type_text, until_open, wait_until,
    },
    window::State,
};

pub(crate) const USER: &str = "a.ts";
pub(crate) const OTHER: &str = "b.ts";

/// The text of [`USER`] is in front and has the focus: the keys that follow are for it, not for a tool window. A search
/// that has just come may take the focus to its window after its rows are there: the file is opened again then.
fn back_to_the_text(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        open_file(rt, USER);
        let mut frames_in_the_text = 0;
        for _ in 0..40 {
            settle(rt, 1);
            std::thread::sleep(std::time::Duration::from_millis(2));
            let is_in_the_text = *rt.state.shell.places.focus() == Focus::Editors;
            frames_in_the_text = if is_in_the_text {
                frames_in_the_text + 1
            } else {
                0
            };
            if frames_in_the_text == 10 {
                return;
            }
        }
    }
    panic!("the focus is in {:?}", rt.state.shell.places.focus());
}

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

    back_to_the_text(&mut window.rt);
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
    back_to_the_text(&mut window.rt);
    window.find_usages(19);
    window.until_rows(&["1 usage of name in 1 file", USER, "name;"]);
    assert_eq!(window.tabs(), ["Usages of user", "Usages of name*"]);
    window.finds(vec![place(USER, 2, 0, 4)]);
    back_to_the_text(&mut window.rt);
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
    back_to_the_text(&mut window.rt);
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
    back_to_the_text(&mut window.rt);
    window.find_usages(5);
    window.until_rows(&["1 usage of user in 1 file, 1 hidden", USER, "user = 2;"]);
    click(&mut window.rt, view::OPTIONS);
    settle(&mut window.rt, 2);
    let menu = crate::editor::code_view::menu::opened(&window.rt.state).expect("the menu");
    let off = menu.items().filter(|item| !item.is_checked);
    let off: Vec<&str> = off.map(|item| item.title.as_str()).collect();
    assert_eq!(off[off.len() - 2..], ["Read Access", "Imports"]);
}

/// Not a file of code: no server says anything of it.
const NOTES: &str = "notes.md";
const PACKAGE: &str = "node_modules/x/index.d.ts";

/// A source of text that finds the name in the line of a usage and in the notes, and remembers what it was asked.
struct Texts {
    results: SearchResults,
    /// It answers when the test lets it.
    gate: Option<async_channel::Receiver<()>>,
    asked: Arc<Mutex<Vec<SearchQuery>>>,
}

impl SearchHandler for Texts {
    fn search(&self, _: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let line = |at: Location, label: &str| SearchResult {
                label: label.into(),
                matches: vec![Span {
                    start: at.range.start.character,
                    end: at.range.end.character,
                }],
                detail: None,
                icon: None,
                rank: 0,
                target: SearchTarget::Location(at),
            };
            let run = query.run;
            self.asked.lock().unwrap().push(query);
            if let Some(gate) = &self.gate {
                let _ = gate.recv().await;
            }
            let found = vec![
                line(place(USER, 2, 0, 4), "user;"),
                line(place(NOTES, 0, 4, 8), "The user"),
            ];
            self.results.add(run, found)?;
            Ok(())
        })
    }
}

impl Window {
    /// The texts of the project have the name too. The questions that come.
    fn has_texts(&self) -> Arc<Mutex<Vec<SearchQuery>>> {
        self.has_texts_behind(None)
    }

    fn has_texts_behind(
        &self,
        gate: Option<async_channel::Receiver<()>>,
    ) -> Arc<Mutex<Vec<SearchQuery>>> {
        let project = self.rt.state.project.as_ref().unwrap();
        let mut source = plugin(
            "held",
            vec![search_source("held.text", SearchKind::Text).into()],
        );
        let asked = Arc::<Mutex<Vec<SearchQuery>>>::default();
        source.handlers.search_handler = Some(Arc::new(Texts {
            results: project.services.search.clone(),
            gate,
            asked: asked.clone(),
        }));
        let registered = project.registry.register(source, TrustLevel::BuiltIn);
        registered.unwrap();
        asked
    }

    /// Find Usages Settings by its keys, with the caret on the name.
    fn open_the_settings(&mut self) {
        back_to_the_text(&mut self.rt);
        select(&mut self.rt, 5..5);
        press_keys(&mut self.rt, "alt-cmd-shift-f7");
        // The command comes back to the window by a thread of the core.
        wait_until(&mut self.rt, "the dialog", |s| {
            s.find_window.dialog.is_some()
        });
        settle(&mut self.rt, 2);
        assert!(self.rt.find(dialog::DIALOG).is_some());
    }

    fn press(&mut self, key: &str) {
        click(&mut self.rt, key);
        settle(&mut self.rt, 2);
    }

    /// The scope of the dialog, from its list.
    fn choose_the_scope(&mut self, files: Files) {
        let at = Files::ALL.iter().position(|it| *it == files).unwrap();
        let place = element(&self.rt, dialog::DIALOG).rect;
        self.press(dialog::SCOPE);
        // The list opens over the dialog, which stays where it is.
        assert_eq!(element(&self.rt, dialog::DIALOG).rect, place);
        self.press(&crate::editor::find::history::row_key(at));
        let dialog = self.rt.state.find_window.dialog.as_ref();
        let chosen = dialog.expect("the dialog is still there").options().files;
        assert_eq!(chosen, files);
    }

    /// Find of the dialog.
    fn press_find(&mut self) {
        self.press(dialog::FIND);
        assert!(self.rt.state.find_window.dialog.is_none());
    }

    fn is_checked(&self, key: &str) -> bool {
        let says = element_text(&self.rt, key).unwrap_or_default();
        assert!(!says.is_empty(), "{key} is not there");
        element(&self.rt, key).test_id.as_deref() == Some(webcyclone_view_api::CHECKED)
    }

    /// What Find Usages does from now on.
    fn until_kept(&mut self, options: Options) {
        let read = |s: &State| Options::read(&s.project.as_ref().unwrap().settings);
        for _ in 0..400 {
            settle(&mut self.rt, 1);
            if read(&self.rt.state) == options {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(read(&self.rt.state), options);
    }
}

/// N32: Find Usages Settings has the name; the choice of what is looked for and where is kept for Find Usages. The name
/// is looked for in the texts as a word, and a line with a usage is there once.
#[test]
fn n32_the_settings_say_what_find_usages_looks_for() {
    let mut window = window();
    let asked = window.has_texts();
    window.finds(vec![
        place(USER, 2, 0, 4),
        place(OTHER, 0, 0, 4),
        place(PACKAGE, 0, 0, 4),
    ]);
    window.open_the_settings();
    let says = element_text(&window.rt, dialog::DIALOG).unwrap();
    assert!(says.contains("Find Usages of user"), "{says}");
    assert!(window.is_checked(dialog::USAGES) && !window.is_checked(dialog::TEXTS));
    window.press(dialog::TEXTS);
    window.choose_the_scope(Files::Project);
    press_keys(&mut window.rt, "enter");
    let all = [
        "3 usages of user in 3 files",
        USER,
        "user;",
        OTHER,
        "user;",
        NOTES,
        "The user",
    ];
    window.until_rows(&all);
    assert!(window.rt.find(dialog::DIALOG).is_none());
    let query = asked.lock().unwrap()[0].clone();
    assert_eq!(query.text, "user");
    assert!(query.options.whole_word && query.options.match_case);
    let options = Options {
        texts: true,
        files: Files::Project,
        ..Options::default()
    };
    window.until_kept(options);

    // The keys do the same now, in the tab of the same search.
    asked.lock().unwrap().clear();
    back_to_the_text(&mut window.rt);
    window.find_usages(5);
    wait_until(&mut window.rt, "the texts again", |_| {
        !asked.lock().unwrap().is_empty()
    });
    window.until_rows(&all);
    assert_eq!(window.tabs(), ["Usages of user*"]);

    // The settings of the tab are the ones it was looked for with; without anything to look for there is no Find.
    let runner = window.rt.state.project.as_ref().unwrap().runner.clone();
    runner
        .execute_by_person(SETTINGS.into(), Vec::new())
        .unwrap();
    wait_until(&mut window.rt, "the settings", |s| {
        s.find_window.dialog.is_some()
    });
    settle(&mut window.rt, 2);
    assert!(window.is_checked(dialog::TEXTS));
    window.press(dialog::USAGES);
    window.press(dialog::TEXTS);
    assert!(element(&window.rt, dialog::FIND).disabled);
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 2);
    assert!(window.rt.find(dialog::DIALOG).is_some());
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(window.rt.state.find_window.dialog.is_none());
    window.until_kept(options);
}

/// N32: one usage opens at once if the person wants it; the searches share a tab without Open results in new tab; a scope
/// without usages is named at the caret.
#[test]
fn n32_what_becomes_of_the_usages() {
    let mut window = window();
    window.finds(vec![place(OTHER, 0, 0, 4)]);
    window.open_the_settings();
    window.press(dialog::SKIPS_ONE);
    window.press(dialog::NEW_TAB);
    window.press_find();
    let is_in =
        |path: &'static str| move |s: &State| s.editor.front().is_some_and(|tab| tab.name == path);
    wait_until(&mut window.rt, "the usage", is_in(OTHER));
    assert!(window.tabs().is_empty());
    let options = Options {
        skips_one: true,
        new_tab: false,
        ..Options::default()
    };
    window.until_kept(options);

    window.finds(vec![place(USER, 2, 0, 4), place(OTHER, 0, 0, 4)]);
    back_to_the_text(&mut window.rt);
    window.find_usages(5);
    window.until_rows(&["2 usages of user in 2 files", USER, "user;", OTHER, "user;"]);
    window.finds(vec![place(USER, 1, 4, 8), place(USER, 3, 0, 4)]);
    back_to_the_text(&mut window.rt);
    window.find_usages(19);
    window.until_rows(&["2 usages of name in 1 file", USER, "let name = 2;", "name;"]);
    assert_eq!(window.tabs(), ["Usages of name*"]);

    window.open_the_settings();
    let tests = Files::Set(crate::find_in_files::within::FileSet::Tests);
    window.choose_the_scope(tests);
    window.press_find();
    window.until_kept(Options {
        files: tests,
        ..options
    });
    back_to_the_text(&mut window.rt);
    window.find_usages(5);
    wait_until(&mut window.rt, "what is said", |s| {
        s.editor.language.tools.note() == Some("No usages of user in Test Files")
    });

    // What Safe Delete found, or the usages of a file (N50): all of it, whatever Find Usages leaves out.
    let shared = super::service(&window.rt.state).unwrap();
    shared.set_usages(Usages {
        name: "a.ts".into(),
        at: None,
        locations: vec![place(OTHER, 0, 0, 4)],
    });
    window.until_rows(&["1 usage of a.ts in 1 file", OTHER, "user;"]);
}

/// N32: without the usages only the lines of the texts with the name are there.
#[test]
fn n32_the_texts_alone() {
    let mut window = window();
    window.has_texts();
    window.finds(vec![place(OTHER, 0, 0, 4)]);
    window.open_the_settings();
    window.press(dialog::USAGES);
    window.press(dialog::TEXTS);
    // The libraries are asked about with a question of their own, and this source answers each one alike.
    window.choose_the_scope(Files::Project);
    window.press_find();
    window.until_rows(&[
        "2 usages of user in 2 files",
        USER,
        "user;",
        NOTES,
        "The user",
    ]);
}

/// N32: the lines of the texts that a search still waits for do not come into the tab after the next search took it.
#[test]
fn n32_the_texts_of_the_search_before_do_not_come() {
    let mut window = window();
    let (gate, waits) = async_channel::unbounded();
    let asked = window.has_texts_behind(Some(waits));
    window.finds(vec![place(OTHER, 0, 0, 4)]);
    window.open_the_settings();
    window.press(dialog::TEXTS);
    window.press(dialog::NEW_TAB);
    window.press_find();
    wait_until(&mut window.rt, "the question about the texts", |_| {
        !asked.lock().unwrap().is_empty()
    });
    window.until_rows(&["1 usage of user in 1 file so far…", OTHER, "user;"]);
    window.open_the_settings();
    window.press(dialog::TEXTS);
    window.press_find();
    let rows = ["1 usage of user in 1 file", OTHER, "user;"];
    window.until_rows(&rows);
    assert_eq!(window.tabs(), ["Usages of user*"]);
    gate.try_send(()).unwrap();
    for _ in 0..30 {
        settle(&mut window.rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    window.until_rows(&rows);
}

/// N32: an answer about a text that is not in front any more marks nothing.
#[test]
fn n32_a_late_answer_about_the_file_marks_nothing() {
    use crate::editor::code_view::usages::kept;
    let mut window = window();
    window.finds(vec![place(USER, 2, 0, 4)]);
    window.language.hold();
    select(&mut window.rt, 5..5);
    press_keys(&mut window.rt, "cmd-f7");
    wait_until(&mut window.rt, "the question", |s| {
        s.find_window.in_file.is_some()
    });
    type_text(&mut window.rt, "x");
    window.language.release();
    wait_until(&mut window.rt, "the answer", |s| {
        s.find_window.in_file.is_none()
    });
    settle(&mut window.rt, 2);
    assert!(kept(&window.rt.state.editor).is_empty());
    let said = window.rt.state.editor.language.tools.note();
    assert_eq!(said, None);
}

/// N32: Find Usages in File marks the usages in the text in front with the declaration until Escape, and says how many
/// there are. The server is asked about the file alone; one that says nothing is asked about the project, and what it does
/// not know the structure of the code finds.
#[test]
fn n32_the_usages_in_the_file() {
    use crate::editor::code_view::usages::kept;
    let mut window = window();
    window.finds(vec![place(OTHER, 0, 0, 4), place(USER, 2, 0, 4)]);
    window.language.says(|answers| {
        let declared = vec![place(USER, 0, 4, 8)];
        answers.places.push((Target::Declaration, declared));
    });
    select(&mut window.rt, 5..5);
    press_keys(&mut window.rt, "cmd-f7");
    let said = |says: &'static str| move |s: &State| s.editor.language.tools.note() == Some(says);
    wait_until(
        &mut window.rt,
        "how many there are",
        said("2 usages of user in this file"),
    );
    assert_eq!(kept(&window.rt.state.editor), [4..8, 28..32]);
    assert!(window.tabs().is_empty());
    press_keys(&mut window.rt, "escape escape");
    settle(&mut window.rt, 2);
    assert!(kept(&window.rt.state.editor).is_empty());

    // In another order than the text has, and one place twice.
    let highlights = [
        place(USER, 2, 0, 4),
        place(USER, 0, 4, 8),
        place(USER, 2, 0, 4),
    ];
    window.language.says(|answers| {
        answers.highlights = Vec::from(highlights.map(|place| Highlight {
            range: place.range,
            kind: HighlightKind::Read,
        }));
    });
    window.asked();
    press_keys(&mut window.rt, "cmd-f7");
    wait_until(&mut window.rt, "the places of the file", |s| {
        kept(&s.editor) == [4..8, 28..32]
    });
    assert!(window.asked().is_empty(), "not about the project");
    press_keys(&mut window.rt, "escape escape");

    window.finds(Vec::new());
    window.language.says(|answers| {
        answers.places.clear();
        answers.highlights.clear();
    });
    select(&mut window.rt, 19..19);
    press_keys(&mut window.rt, "cmd-f7");
    wait_until(&mut window.rt, "the ones of the code", |s| {
        !kept(&s.editor).is_empty()
    });
    assert_eq!(kept(&window.rt.state.editor), [18..22, 34..38]);
}

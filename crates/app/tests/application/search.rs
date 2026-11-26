//! Search Everywhere (NAV-6) and Find in Files (NAV-7) in the application in a headless window: the
//! commands of the core open the palettes, the plugin `search` answers, Enter opens what was found.
//!
//! The service `documents` comes with step 3 of stage 2; until then the tests give the plugin and the
//! preview the files of the project through [`DiskDocuments`].

use std::{io::ErrorKind, path::PathBuf, sync::Arc};

use gpui_kit::{
    Role, TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_app::{Startup, register_builtin_plugins};
use webcyclone_core::{
    Registry, SearchResults, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        commands::Argument,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        errors::ApiError,
        languages::Location,
        manifest::{Manifest, StringResource},
        project::Project,
        search::{
            CommandTarget, Search as _, SearchKind, SearchQuery, SearchResult, SearchSource,
            SearchTarget,
        },
        search_handler::SearchHandler,
        text::{Position, Range, Span},
    },
};
use webcyclone_ui::{
    FIND_ACTION_ID, SearchServices, connect_search,
    search::{
        FIND_IN_FILES, FIND_IN_FILES_ID, GO_TO_SYMBOL, PREVIEW_ID, SEARCH_EVERYWHERE,
        SEARCH_EVERYWHERE_ID, SEARCH_NOTE_ID, STATUS_ID, Tab, inspect,
    },
};

use crate::support::{Profile, Running, user_binding};

/// The files of the project, as the plugin reads them from the disk.
enum DiskDocuments {
    Project(Arc<dyn Project>),
    Root(PathBuf),
}

impl Documents for DiskDocuments {
    fn open_documents(&self) -> Vec<Document> {
        Vec::new()
    }

    fn active(&self) -> Option<ActiveEditor> {
        None
    }

    fn text(&self, _: String) -> Option<DocumentText> {
        None
    }

    fn read(&self, path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let root = match self {
                Self::Project(project) => PathBuf::from(project.root().await),
                Self::Root(root) => root.clone(),
            };
            std::fs::read_to_string(root.join(&path)).map_err(|error| {
                let code = match error.kind() {
                    ErrorKind::NotFound => "documents.not-found",
                    ErrorKind::InvalidData => "documents.not-text",
                    _ => "documents.unreadable",
                };
                ApiError {
                    code: code.into(),
                    place: path,
                    message: error.to_string(),
                    expected: String::new(),
                    fix: String::new(),
                }
            })
        })
    }

    fn apply(&self, _: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        unreachable!("nothing is edited")
    }
}

/// The plugins of the build, which read the files of the project from the disk.
fn with_disk(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let host = Host {
        documents: Arc::new(DiskDocuments::Project(host.project.clone())),
        ..host.clone()
    };
    register_builtin_plugins(registry, &host)
}

const FILES: &[(&str, &str)] = &[
    (
        "src/main.ts",
        "import { menu } from './components/MainMenu';\nmenu(); // needle\n",
    ),
    (
        "src/components/MainMenu.tsx",
        "export const MainMenu = () => null;\nexport function menu() { return 'needle'; }\n",
    ),
    (
        "docs/guide.md",
        "# Guide\n\nA NEEDLE in the guide.\nneedle again\n",
    ),
    (".gitignore", "build/\n"),
    ("build/main.js", "needle\n"),
];

/// A line far down a file.
const FAR: u32 = 250;

/// The application with the files, and with the documents from the disk for the search and the preview.
fn start(profile: &std::rc::Rc<Profile>, cx: &TestAppContext) -> Running {
    let long: String = (0..300)
        .map(|line| match line == FAR {
            true => format!("const line{line} = 'needle';\n"),
            false => format!("const line{line} = {line};\n"),
        })
        .collect();
    std::fs::write(profile.project().join("src/long.ts"), long).unwrap();
    for (path, text) in FILES {
        let path = profile.project().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let startup = Startup {
        register_plugins: with_disk,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let search = running.app.services.search.clone();
    let root = profile.project().to_owned();
    running.update(|_, cx| {
        let documents = Arc::new(DiskDocuments::Root(root));
        connect_search(SearchServices { search, documents }, cx);
    });
    running
}

/// The rows of a palette that are seen.
fn rows(running: &Running, id: &'static str) -> Vec<String> {
    running.update(|window, _| {
        if window.try_find(id).is_none() {
            return Vec::new();
        }
        let palette = window.within(id);
        let mut rows = palette.find_all_by_role(Role::ListBoxOption);
        rows.retain(ElementSnapshot::visible);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect()
    })
}

fn highlighted(running: &Running, id: &'static str) -> Option<String> {
    running.update(|window, _| {
        let palette = window.within(id);
        let rows = palette.find_all_by_role(Role::ListBoxOption);
        let row = rows.iter().find(|row| row.selected() == Some(true))?;
        Some(row.label()?.to_owned())
    })
}

/// What a palette says besides its rows.
fn label_of(running: &Running, id: &'static str) -> Option<String> {
    running.update(|window, _| Some(window.try_find(id)?.label()?.to_owned()))
}

/// Clicks the first text field in an element: the focus goes there.
fn click_field(running: &Running, id: &'static str) {
    running.update(|window, cx| {
        let field = window.within(id).find_all_by_role(Role::TextInput);
        let at = field[0].bounds().center();
        let origin = window.find(id).bounds().origin;
        window.click_at(id, at - origin, cx);
    });
    running.settle();
}

fn tab(running: &Running) -> Option<Tab> {
    let cx = running.cx.borrow();
    cx.read(|cx| inspect::search_everywhere_tab(&running.app.main_window, cx))
}

fn tab_titles(running: &Running) -> Option<String> {
    tab(running).map(|tab| tab.title().to_string())
}

/// The scenario of the plan: the palette opens by its keys, the name typed right after them is its query,
/// Enter opens the file (NAV-6, docs/decisions/0022).
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_a_file_is_found_by_its_name_and_enter_opens_it(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.keymap(), user_binding("f6", SEARCH_EVERYWHERE)).unwrap();
    let running = start(&profile, cx);
    // The keys and the name at once: nothing runs between them.
    running.update(|window, cx| {
        window.press("f6", cx);
        window.input("mainmenu", cx);
    });
    running.settle();
    assert_eq!(tab(&running), Some(Tab::All));
    let found = rows(&running, SEARCH_EVERYWHERE_ID);
    assert_eq!(
        found.first().map(String::as_str),
        Some("MainMenu.tsx"),
        "{found:?}"
    );
    assert_eq!(
        highlighted(&running, SEARCH_EVERYWHERE_ID).as_deref(),
        Some("MainMenu.tsx")
    );
    running.press("enter");
    assert!(
        running.tab("src/components/MainMenu.tsx").is_some(),
        "the file is open"
    );
    assert_eq!(tab(&running), None, "the palette is closed");
    assert_eq!(running.messages(), [""; 0]);

    // What git leaves out is not found.
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.type_text("main.js");
    running.press("tab");
    assert_eq!(tab(&running), Some(Tab::Files));
    assert!(!rows(&running, SEARCH_EVERYWHERE_ID).contains(&"main.js".to_owned()));
}

/// Tab and Shift+Tab go through the tabs, the query stays. The command of a tab opens the palette there;
/// when it is open, it goes there.
#[gpui_kit::test]
fn nav6_the_tabs_are_switched_with_the_keyboard(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    assert_eq!(tab(&running), Some(Tab::All));
    running.type_text("quit");
    for expected in [
        Tab::Files,
        Tab::Symbols,
        Tab::Actions,
        Tab::Text,
        Tab::All,
        Tab::Files,
    ] {
        running.press("tab");
        assert_eq!(tab(&running), Some(expected));
    }
    running.press("shift-tab");
    running.press("shift-tab");
    assert_eq!(tab(&running), Some(Tab::Text));
    running.execute(GO_TO_SYMBOL, Vec::new());
    assert_eq!(tab_titles(&running).as_deref(), Some("Symbols"));
    let query = running.update(|window, _| {
        let palette = window.within(SEARCH_EVERYWHERE_ID);
        palette
            .find_all_by_role(Role::TextInput)
            .first()
            .and_then(|input| input.value().map(str::to_owned))
    });
    assert_eq!(query.as_deref(), Some("quit"), "the query stays");
    running.press("escape");
    assert_eq!(tab(&running), None);
    // Find Action and Search Everywhere: one palette at a time.
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.open_palette();
    assert_eq!(tab(&running), None);
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    assert!(!running.is_palette_open());
    assert_eq!(tab(&running), Some(Tab::All));
}

/// The tab of actions is the list of Find Action, and Enter runs the action where the user was.
#[gpui_kit::test]
fn nav6_the_actions_are_the_ones_of_find_action(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    for query in ["", "find", "go", "quit"] {
        running.open_palette();
        running.type_text(query);
        let of_find_action = running.found();
        running.press("escape");
        running.execute(SEARCH_EVERYWHERE, Vec::new());
        running.type_text(query);
        running.press("shift-tab");
        running.press("shift-tab");
        assert_eq!(tab(&running), Some(Tab::Actions));
        assert_eq!(
            rows(&running, SEARCH_EVERYWHERE_ID),
            of_find_action,
            "`{query}`"
        );
        running.press("escape");
    }
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.type_text("quit");
    assert_eq!(rows(&running, SEARCH_EVERYWHERE_ID), ["Quit"]);
    running.press("enter");
    assert_eq!(running.quits.get(), 1);
}

/// A source of symbols of a plugin of the test: it finds what starts with the query, slowly when the query
/// has `slow` in it.
struct Symbols(SearchResults);

impl SearchHandler for Symbols {
    fn search(&self, _: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if query.text.contains("slow") {
                return std::future::pending().await;
            }
            if query.text == "dark" {
                let theme = Argument::new("theme", "themes.dark");
                let target = SearchTarget::Command(CommandTarget {
                    command: "ui.select-theme".into(),
                    arguments: vec![theme],
                });
                let result = SearchResult {
                    label: "Dark Theme".into(),
                    matches: Vec::new(),
                    detail: None,
                    icon: None,
                    rank: 0,
                    target,
                };
                self.0.add(query.run, vec![result])?;
                return Ok(());
            }
            let found = ["userName", "userId", "User"]
                .into_iter()
                .filter(|name| name.to_lowercase().starts_with(&query.text.to_lowercase()))
                .enumerate()
                .map(|(line, name)| SearchResult {
                    label: name.into(),
                    matches: vec![Span {
                        start: 0,
                        end: query.text.encode_utf16().count() as u32,
                    }],
                    detail: Some("src/main.ts".into()),
                    icon: None,
                    rank: 0,
                    target: SearchTarget::Location(Location {
                        path: "src/main.ts".into(),
                        range: Range::new(
                            Position::new(line as u32, 0),
                            Position::new(line as u32, 4),
                        ),
                    }),
                });
            self.0.add(query.run, found.collect())?;
            Ok(())
        })
    }
}

fn register_symbols(running: &Running) {
    let plugin = Plugin {
        manifest: Manifest {
            id: "symbols".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.2.0".into(),
            contributions: vec![
                SearchSource {
                    id: "symbols.all".into(),
                    kind: SearchKind::Symbols,
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Symbols\"\n".into(),
            }],
        },
        handlers: Handlers {
            search_handler: Some(Arc::new(Symbols(running.app.services.search.clone()))),
            ..Handlers::default()
        },
    };
    let registry = &running.app.registry;
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
    running.settle();
}

/// Without a source the tab of symbols says where they come from; a source fills it in (step 7 of stage 2
/// brings the one of the language server).
#[gpui_kit::test]
fn nav6_the_symbols_come_from_a_source_of_a_plugin(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.execute(GO_TO_SYMBOL, Vec::new());
    running.type_text("user");
    assert_eq!(rows(&running, SEARCH_EVERYWHERE_ID), [""; 0]);
    let note = label_of(&running, SEARCH_NOTE_ID).unwrap_or_default();
    assert!(note.contains("language server"), "{note}");
    running.press("escape");

    register_symbols(&running);
    running.execute(GO_TO_SYMBOL, Vec::new());
    running.type_text("user");
    assert_eq!(
        rows(&running, SEARCH_EVERYWHERE_ID),
        ["userName", "userId", "User"]
    );
    assert_eq!(label_of(&running, SEARCH_NOTE_ID), None);
    running.press("down");
    running.press("enter");
    assert!(running.tab("src/main.ts").is_some(), "the place is opened");
    // On the tab with everything they are among the rest.
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.type_text("username");
    assert_eq!(
        rows(&running, SEARCH_EVERYWHERE_ID)
            .first()
            .map(String::as_str),
        Some("userName")
    );
}

/// A result may be a command with arguments: Enter runs it and closes the palette.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn nav6_a_result_runs_a_command_with_its_arguments(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    register_symbols(&running);
    running.execute(GO_TO_SYMBOL, Vec::new());
    running.type_text("dark");
    assert_eq!(rows(&running, SEARCH_EVERYWHERE_ID), ["Dark Theme"]);
    running.press("enter");
    assert_eq!(tab(&running), None, "the palette is closed");
    assert_eq!(running.setting("ui.theme"), "themes.dark".into());
    assert_eq!(running.messages(), [""; 0]);
}

/// The results of the previous query stay while the new ones are slow, and do not blink on every key.
#[gpui_kit::test]
fn nav6_the_results_do_not_blink_while_the_user_types(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    register_symbols(&running);
    running.execute(GO_TO_SYMBOL, Vec::new());
    running.type_text("user");
    let found = rows(&running, SEARCH_EVERYWHERE_ID);
    assert_eq!(found, ["userName", "userId", "User"]);
    running.type_text("slow");
    assert_eq!(
        rows(&running, SEARCH_EVERYWHERE_ID),
        found,
        "the previous results stay"
    );
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(std::time::Duration::from_millis(100));
    running.settle();
    assert_eq!(rows(&running, SEARCH_EVERYWHERE_ID), [""; 0]);
    let note = label_of(&running, SEARCH_NOTE_ID).unwrap_or_default();
    assert_eq!(note, "Searching…");
    // The search that does not end does not hold the palette back.
    running.press("escape");
    assert_eq!(tab(&running), None);
}

/// Find in Files: lines by files, the preview of the highlighted one with the match, the options, Enter
/// opens the place (NAV-7).
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav7_find_in_files_shows_the_lines_by_files_with_a_preview(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    assert!(running.update(|window, _| window.try_find(FIND_IN_FILES_ID).is_some()));
    running.type_text("needle");
    let lines = rows(&running, FIND_IN_FILES_ID);
    assert_eq!(
        lines,
        [
            "A NEEDLE in the guide.",
            "needle again",
            "export function menu() { return 'needle'; }",
            "const line250 = 'needle';",
            "menu(); // needle",
        ],
        "the files in the order of their paths, what git leaves out is not there"
    );
    assert_eq!(
        label_of(&running, STATUS_ID).as_deref(),
        Some("5 lines in 4 files")
    );
    let marks = || {
        let cx = running.cx.borrow();
        cx.read(|cx| inspect::preview_marks(&running.app.main_window, cx))
            .expect("the dialog is open")
    };
    let previewed = || {
        let cx = running.cx.borrow();
        cx.read(|cx| {
            let main_window = &running.app.main_window;
            let place = inspect::previewed(main_window, cx);
            place.zip(inspect::previewed_text(main_window, cx))
        })
    };
    let ((path, place), text) = previewed().expect("the first line is in the preview");
    assert_eq!(path, "docs/guide.md");
    assert_eq!(
        place.range,
        Range::new(Position::new(2, 2), Position::new(2, 8))
    );
    assert_eq!(text, "# Guide\n\nA NEEDLE in the guide.\nneedle again\n");
    assert!(running.update(|window, _| window.try_find(PREVIEW_ID).is_some()));
    let at = text.find("NEEDLE").unwrap();
    let marked = at..at + 6;
    assert_eq!(marks().marked, [marked], "the match is marked");

    // Another line of the same file: the file is not read again, the mark moves.
    running.press("down");
    let ((path, place), _) = previewed().expect("the preview follows");
    assert_eq!(path, "docs/guide.md");
    assert_eq!(place.range.start, Position::new(3, 0));
    let at = text.find("needle again").unwrap();
    let marked = at..at + 6;
    assert_eq!(marks().marked, [marked]);

    running.press("down");
    let ((path, place), _) = previewed().expect("the preview follows");
    assert_eq!(path, "src/components/MainMenu.tsx");
    assert_eq!(place.range.start, Position::new(1, 33));

    // A line far down is in the middle of what is shown.
    running.press("down");
    let ((path, place), _) = previewed().expect("the preview follows");
    assert_eq!(
        (path.as_str(), place.range.start.line),
        ("src/long.ts", FAR)
    );
    running.settle();
    let shown = marks().lines.expect("the lines are laid out");
    let middle = (shown.start + shown.end) / 2;
    assert!(shown.contains(&(FAR as usize)), "{shown:?}");
    assert!(middle.abs_diff(FAR as usize) <= 2, "{shown:?}");

    // Match case.
    running.press("alt-c");
    assert_eq!(rows(&running, FIND_IN_FILES_ID).len(), 4);
    running.press("alt-c");
    // A mask.
    click_field(&running, webcyclone_ui::search::MASK_ID);
    running.type_text("*.ts");
    assert_eq!(
        rows(&running, FIND_IN_FILES_ID),
        ["const line250 = 'needle';", "menu(); // needle"]
    );
    let options = {
        let cx = running.cx.borrow();
        cx.read(|cx| inspect::find_in_files_options(&running.app.main_window, cx))
    };
    assert_eq!(options.unwrap().files, ["*.ts"]);
    // Enter in the field of the query opens the highlighted line.
    click_field(&running, FIND_IN_FILES_ID);
    running.press("enter");
    assert!(running.tab("src/long.ts").is_some());
    assert!(running.update(|window, _| window.try_find(FIND_IN_FILES_ID).is_none()));
    assert_eq!(running.messages(), [""; 0]);
}

/// A regular expression that is not one: the status says what is wrong.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav7_a_wrong_regular_expression_is_told(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.press("alt-x");
    running.type_text("needle(");
    let status = label_of(&running, STATUS_ID).unwrap_or_default();
    assert!(status.contains("unclosed group"), "{status}");
    running.press("alt-x");
    assert_eq!(
        label_of(&running, STATUS_ID).as_deref(),
        Some("Nothing found")
    );
    assert!(!running.update(|window, _| window.try_find(FIND_ACTION_ID).is_some()));
}

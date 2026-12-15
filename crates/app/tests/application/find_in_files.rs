//! Find in Files as the reference has it (UI-21, docs/decisions/0145): the parts of the window in their order, a
//! row for each line with its file and number on the right, the check box of the mask and the scopes, the preview
//! under the name of its file, the window moved by its top row inside the main window and opened again where it was
//! left, Open in Find Window. The keys and the searches of before are in `search.rs` (NAV-7).

use std::sync::Arc;

use gpui_kit::{
    Bounds, Pixels, Point, Role, TestAppContext, point, px, size,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::{
    SearchResults, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        documents::Documents as _,
        errors::ApiError,
        languages::Location,
        manifest::{Manifest, StringResource},
        search::{Search as _, SearchKind, SearchQuery, SearchResult, SearchSource, SearchTarget},
        search_handler::SearchHandler,
        text::{Position, Range, Span},
    },
};
use webcyclone_editor::FIND_WINDOW;
use webcyclone_ui::{
    look::{ROW_HEIGHT, RowLook},
    search::{
        DIRECTORY_ID, FIND_IN_FILES, FIND_IN_FILES_ID, IN_DIRECTORY_ID, IN_PROJECT_ID,
        LINE_PLACE_ID, LINES_ID, MASK_ID, MASK_ON_ID, MATCH_CASE_ID, NOTHING_FOR_FIND_WINDOW,
        OPEN_IN_FIND_WINDOW, OPEN_IN_FIND_WINDOW_ID, PREVIEW_ID, PREVIEW_TITLE_ID, QUERY_ID,
        REGULAR_EXPRESSION_ID, STATUS_ID, Scope, TOP_ROW_ID, WHOLE_WORD_ID,
        inspect::{self, FindInFilesState},
    },
};

use crate::{
    search::{click_field, highlighted, label_of, rows, start},
    support::{Profile, Running},
};

/// The lines of `needle` in the files of `search.rs`, in the order of their paths.
const NEEDLES: [&str; 5] = [
    "A NEEDLE in the guide.",
    "needle again",
    "export function menu() { return 'needle'; }",
    "const line250 = 'needle';",
    "menu(); // needle",
];

/// What Find in Files of the window is, open or not.
fn state(running: &Running) -> FindInFilesState {
    let cx = running.cx.borrow();
    cx.read(|cx| inspect::find_in_files_state(&running.app.main_window, cx))
        .expect("Find in Files was opened")
}

fn bounds(running: &Running, id: &'static str) -> Bounds<Pixels> {
    running.update(|window, _| window.find(id).bounds())
}

fn is_open(running: &Running) -> bool {
    running.update(|window, _| window.try_find(FIND_IN_FILES_ID).is_some())
}

fn click(running: &Running, id: &'static str) {
    running.update(|window, cx| window.click(id, cx));
    running.settle();
}

/// Drags with the left button from a place of the window to another one.
fn drag(running: &Running, from: Point<Pixels>, by: Point<Pixels>) {
    running.update(|window, cx| window.drag(from, from + by, cx));
    running.settle();
}

/// A place on the top row that is not the counter: the title.
fn on_the_title(running: &Running) -> Point<Pixels> {
    let top = bounds(running, TOP_ROW_ID);
    point(top.left() + px(20.), top.center().y)
}

fn viewport(running: &Running) -> gpui_kit::Size<Pixels> {
    running.update(|window, _| window.viewport_size())
}

/// The rows of the list: what each one says and what a reader of the screen hears after it.
fn row_elements(running: &Running) -> Vec<ElementSnapshot> {
    running.update(|window, _| {
        let list = window.within(LINES_ID);
        let mut rows = list.find_all_by_role(Role::ListBoxOption);
        rows.retain(ElementSnapshot::visible);
        rows
    })
}

/// The ids, labels and descriptions of what a reader of the screen hears in the window.
fn label(running: &Running, id: &'static str) -> Option<String> {
    label_of(running, id)
}

/// The first text field in an element.
fn field(running: &Running, id: &'static str) -> ElementSnapshot {
    running.update(|window, _| {
        let fields = window.within(id).find_all_by_role(Role::TextInput);
        fields.into_iter().next().expect("a field")
    })
}

/// What the window Find shows: its summary, the files and their lines.
fn find_window_rows(running: &Running) -> Vec<String> {
    running.rows(FIND_WINDOW).unwrap_or_default()
}

/// The order of the parts is the one of the reference, from the top: the title with the counter and the mask on
/// the right; the query with its options inside it on the right; the scopes; the lines; the preview, bigger than
/// the list; Open in Find Window at the bottom on the right.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_parts_of_the_window_are_in_the_order_of_the_reference(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let [
        window,
        top,
        status,
        mask_on,
        mask,
        query,
        case,
        words,
        regex,
    ] = [
        FIND_IN_FILES_ID,
        TOP_ROW_ID,
        STATUS_ID,
        MASK_ON_ID,
        MASK_ID,
        QUERY_ID,
        MATCH_CASE_ID,
        WHOLE_WORD_ID,
        REGULAR_EXPRESSION_ID,
    ]
    .map(|id| bounds(&running, id));
    let [in_project, in_directory, lines, preview, open] = [
        IN_PROJECT_ID,
        IN_DIRECTORY_ID,
        LINES_ID,
        PREVIEW_ID,
        OPEN_IN_FIND_WINDOW_ID,
    ]
    .map(|id| bounds(&running, id));
    // The top row: the title, the counter right after it, the mask on the right.
    assert_eq!(
        label(&running, STATUS_ID).as_deref(),
        Some("5 matches in 4 files")
    );
    assert!(top.contains(&status.origin) && status.left() > top.left() + px(40.));
    assert!(
        mask_on.left() >= top.right() && mask.left() >= mask_on.right(),
        "{top:?} {mask_on:?} {mask:?}"
    );
    for part in [mask_on, mask] {
        assert!(
            part.top() >= top.top() - px(1.) && part.bottom() <= top.bottom() + px(1.),
            "{part:?} {top:?}"
        );
    }
    assert!(
        mask.right() > window.center().x + px(200.),
        "on the right: {mask:?}"
    );
    // The query under it, across the window, its options inside it on the right, in their order.
    assert!(query.top() >= top.bottom(), "{query:?} {top:?}");
    assert!(query.size.width > window.size.width * 0.9, "{query:?}");
    for option in [case, words, regex] {
        assert!(query.contains(&option.center()), "{option:?} in {query:?}");
        assert!(option.left() > query.center().x, "{option:?}");
    }
    assert!(case.right() <= words.left() && words.right() <= regex.left());
    // The scopes, then the lines, the preview and the bottom row.
    assert!(in_project.top() >= query.bottom() && in_project.right() <= in_directory.left());
    assert!(
        lines.top() >= in_project.bottom(),
        "{lines:?} {in_project:?}"
    );
    assert!(preview.top() >= lines.bottom(), "{preview:?} {lines:?}");
    assert!(open.top() >= preview.bottom(), "{open:?} {preview:?}");
    assert!(
        open.right() > window.center().x + px(200.),
        "on the right: {open:?}"
    );
    assert!(
        preview.size.height > lines.size.height,
        "the preview is the bigger part: {preview:?} {lines:?}"
    );
    assert!(window.bottom() <= viewport(&running).height);
}

/// One row for each line, no rows of files: the line with its match on the left, the name of its file and the
/// number of the line muted on the right; the rows of one height; the selected one has the plate of a selected
/// row of a window with the focus (UI-14).
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_a_row_is_its_line_with_the_file_and_the_number_on_the_right(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let elements = row_elements(&running);
    let labels: Vec<_> = elements.iter().map(|row| row.label().unwrap()).collect();
    assert_eq!(labels, NEEDLES, "no rows of the files between them");
    let places: Vec<_> = elements
        .iter()
        .map(|row| row.description().unwrap())
        .collect();
    assert_eq!(
        places,
        [
            "guide.md 3",
            "guide.md 4",
            "MainMenu.tsx 2",
            "long.ts 251",
            "main.ts 2"
        ]
    );
    for row in &elements {
        assert_eq!(row.bounds().size.height, ROW_HEIGHT, "{row:?}");
    }
    let shown = running.update(|window, _| window.within(LINES_ID).find_all(LINE_PLACE_ID));
    assert_eq!(shown.len(), NEEDLES.len());
    for (place, row) in shown.iter().zip(&elements) {
        assert_eq!(place.label(), row.description());
        assert!(
            place.bounds().left() > row.bounds().center().x,
            "on the right: {place:?}"
        );
        assert!(place.bounds().right() <= row.bounds().right());
    }
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[0]));
    assert_eq!(state(&running).selected_look, Some(RowLook::Selected));
    let lines = state(&running).lines;
    assert_eq!(
        lines[2],
        ("src/components/MainMenu.tsx".into(), 1, NEEDLES[2].into())
    );
}

/// The mask works while its box is checked; unchecked, it does nothing and its text stays for the next time.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_mask_of_files_works_while_its_box_is_checked(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    assert!(!state(&running).mask_on);
    click(&running, MASK_ON_ID);
    assert!(state(&running).mask_on);
    // The focus is in the field of the mask.
    running.type_text("*.ts");
    assert_eq!(rows(&running, LINES_ID), [NEEDLES[3], NEEDLES[4]]);
    assert_eq!(state(&running).options.files, ["*.ts"]);

    click(&running, MASK_ON_ID);
    assert_eq!(rows(&running, LINES_ID), NEEDLES);
    assert_eq!(state(&running).options.files, [""; 0]);
    assert_eq!(
        field(&running, MASK_ID).value(),
        Some("*.ts"),
        "the text stays"
    );
    click(&running, MASK_ON_ID);
    assert_eq!(rows(&running, LINES_ID), [NEEDLES[3], NEEDLES[4]]);
}

/// The scopes: the project by default; a directory with its field, which goes with the scope and keeps its text.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_scope_is_the_project_or_a_directory(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let present = |id| running.update(|window, _| window.try_find(id).is_some());
    assert_eq!(state(&running).scope, Scope::Project);
    assert!(!present(DIRECTORY_ID));
    click(&running, IN_DIRECTORY_ID);
    assert_eq!(state(&running).scope, Scope::Directory);
    assert!(present(DIRECTORY_ID));
    // The focus is in the field of the directory.
    running.type_text("docs");
    assert_eq!(rows(&running, LINES_ID), [NEEDLES[0], NEEDLES[1]]);
    assert_eq!(state(&running).options.directory.as_deref(), Some("docs"));
    // The chosen scope stays chosen when it is pressed again.
    click(&running, IN_DIRECTORY_ID);
    assert_eq!(state(&running).scope, Scope::Directory);

    click(&running, IN_PROJECT_ID);
    assert_eq!(state(&running).scope, Scope::Project);
    assert!(!present(DIRECTORY_ID));
    assert_eq!(rows(&running, LINES_ID), NEEDLES);
    assert_eq!(state(&running).options.directory, None);
    click(&running, IN_DIRECTORY_ID);
    assert_eq!(
        rows(&running, LINES_ID),
        [NEEDLES[0], NEEDLES[1]],
        "the directory stays"
    );
}

/// The preview: the name of the file and its directory over the code; the line of the match is the line of the
/// caret, which stands out, and the match is marked.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_preview_has_the_file_in_its_title_and_the_line_stands_out(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let marks = || {
        let cx = running.cx.borrow();
        cx.read(|cx| inspect::preview_marks(&running.app.main_window, cx))
            .expect("the dialog is open")
    };
    assert_eq!(
        label(&running, PREVIEW_TITLE_ID).as_deref(),
        Some("guide.md docs")
    );
    assert_eq!(marks().caret_line, Some(2));
    running.press("down down");
    assert_eq!(
        label(&running, PREVIEW_TITLE_ID).as_deref(),
        Some("MainMenu.tsx src/components")
    );
    let text = "export const MainMenu = () => null;\nexport function menu() { return 'needle'; }\n";
    let at = text.find("needle").unwrap();
    let marks = marks();
    assert_eq!(marks.caret_line, Some(1), "the line of the match");
    let marked = at..at + 6;
    assert_eq!(marks.marked, [marked]);
    let title = bounds(&running, PREVIEW_TITLE_ID);
    let preview = bounds(&running, PREVIEW_ID);
    assert!(title.top() >= preview.top() && title.bottom() < preview.center().y);
}

/// The mouse moves the window by its top row, not by the fields; the focus stays in the query; the window stays
/// inside the main window, also when that gets smaller.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_window_moves_by_its_top_row_inside_the_main_window(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let before = bounds(&running, FIND_IN_FILES_ID);
    let middle = viewport(&running).width / 2.;
    assert!(
        (before.center().x - middle).abs() < px(2.),
        "first in the middle: {before:?}"
    );

    drag(&running, on_the_title(&running), point(px(-100.), px(40.)));
    let moved = bounds(&running, FIND_IN_FILES_ID);
    assert_eq!(moved.origin, before.origin + point(px(-100.), px(40.)));
    assert_eq!(moved.size, before.size);
    // By the counter too: it is the top row.
    let counter = bounds(&running, STATUS_ID).center();
    drag(&running, counter, point(px(10.), px(-10.)));
    let moved = bounds(&running, FIND_IN_FILES_ID);
    assert_eq!(moved.origin, before.origin + point(px(-90.), px(30.)));
    // The focus stayed in the query.
    running.type_text(" again");
    assert_eq!(rows(&running, LINES_ID), ["needle again"]);

    // Not by the fields of the top row and of the query.
    for id in [MASK_ID, QUERY_ID] {
        let at = bounds(&running, id).center();
        drag(&running, at, point(px(60.), px(60.)));
        assert_eq!(
            bounds(&running, FIND_IN_FILES_ID).origin,
            moved.origin,
            "{id}"
        );
    }

    // Not out of the main window.
    let view = viewport(&running);
    drag(
        &running,
        on_the_title(&running),
        point(px(-5000.), px(-5000.)),
    );
    let corner = bounds(&running, FIND_IN_FILES_ID);
    assert!(
        corner.left() >= px(0.) && corner.top() >= px(0.),
        "{corner:?}"
    );
    assert!(
        corner.left() < px(40.) && corner.top() < px(40.),
        "at the corner: {corner:?}"
    );
    drag(
        &running,
        on_the_title(&running),
        point(px(5000.), px(5000.)),
    );
    let corner = bounds(&running, FIND_IN_FILES_ID);
    assert!(
        corner.right() <= view.width && corner.bottom() <= view.height,
        "{corner:?} {view:?}"
    );
    assert!(
        corner.right() > view.width - px(40.),
        "at the corner: {corner:?}"
    );

    // A smaller main window: the window comes back inside.
    let smaller = size(view.width - px(150.), view.height - px(100.));
    running
        .cx
        .borrow()
        .simulate_window_resize(running.app.window, smaller);
    running.settle();
    let inside = bounds(&running, FIND_IN_FILES_ID);
    assert!(
        inside.right() <= smaller.width && inside.bottom() <= smaller.height,
        "{inside:?} {smaller:?}"
    );
}

/// Closed and opened again, the window is where it was left, with its query selected and its options; another
/// window of a project has a place of its own.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_window_opens_where_it_was_left_with_its_query_and_options(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    let first = bounds(&running, FIND_IN_FILES_ID);
    running.type_text("needle");
    running.press("alt-c");
    drag(&running, on_the_title(&running), point(px(-120.), px(30.)));
    let left = bounds(&running, FIND_IN_FILES_ID);
    assert_ne!(left.origin, first.origin);
    running.press("escape");
    assert!(!is_open(&running));
    assert!(
        state(&running).lines.is_empty(),
        "the search stopped with the window"
    );

    running.execute(FIND_IN_FILES, Vec::new());
    assert_eq!(bounds(&running, FIND_IN_FILES_ID), left);
    assert!(state(&running).options.match_case);
    assert_eq!(
        rows(&running, LINES_ID).len(),
        4,
        "searched again, with the case"
    );
    // The query is selected: what is typed replaces it.
    running.type_text("again");
    assert_eq!(rows(&running, LINES_ID), ["needle again"]);

    // Another project in another window: Find in Files in the middle there.
    let other = profile.of_the_same_user();
    let in_other = other.open_in(&running);
    in_other.execute(FIND_IN_FILES, Vec::new());
    let there = in_other.update(|window, _| window.find(FIND_IN_FILES_ID).bounds());
    let middle = in_other.update(|window, _| window.viewport_size().width / 2.);
    assert!((there.center().x - middle).abs() < px(2.), "{there:?}");
    assert_eq!(bounds(&running, FIND_IN_FILES_ID), left, "this one stays");
}

/// Open in Find Window: the lines go to the window Find by their files, which takes the focus with the first line
/// selected; Find in Files closes; Enter there opens a line.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_open_in_find_window_shows_the_lines_by_files_in_the_window_find(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    click(&running, OPEN_IN_FIND_WINDOW_ID);
    assert!(!is_open(&running));
    let expected = [
        "5 matches of “needle” in 4 files",
        "docs/guide.md",
        NEEDLES[0],
        NEEDLES[1],
        "src/components/MainMenu.tsx",
        NEEDLES[2],
        "src/long.ts",
        NEEDLES[3],
        "src/main.ts",
        NEEDLES[4],
    ];
    // The rows in sight, and the ones under them by the arrows.
    let shown = find_window_rows(&running);
    assert!(shown.len() >= 5, "{shown:?}");
    assert_eq!(shown, expected[..shown.len()]);
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some(NEEDLES[0])
    );
    let context = running.context();
    assert!(context.has_value("tool-window", FIND_WINDOW), "{context:?}");
    for row in &expected[3..] {
        running.press("down");
        assert_eq!(running.selected_row(FIND_WINDOW).as_deref(), Some(*row));
    }
    running.press("up up up up");
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some(NEEDLES[2])
    );
    running.press("enter");
    let active = running
        .app
        .documents
        .active()
        .expect("an editor has the focus");
    assert_eq!(active.path, "src/components/MainMenu.tsx");
    assert_eq!(active.caret, Position::new(1, 33));
    assert_eq!(running.messages(), [""; 0]);
}

/// Open in Find Window is a command of the registry with the keys of the reference while Find in Files has the
/// focus; with Find in Files closed it runs the last search of the window again. The scenario leaves the keys to
/// this test: they hold in none of its places (`PRESSED_ELSEWHERE`).
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_open_in_find_window_is_a_command_with_its_keys(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    assert_eq!(running.shortcut(OPEN_IN_FIND_WINDOW).to_string(), "alt-f7");
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle again");
    running.press("alt-f7");
    assert!(!is_open(&running));
    let summary = "1 match of “needle again” in 1 file";
    assert_eq!(
        find_window_rows(&running),
        [summary, "docs/guide.md", NEEDLES[1]]
    );

    // From Find Action, with Find in Files closed: its search again, with what changed since.
    std::fs::write(profile.project().join("src/again.ts"), "// needle again\n").unwrap();
    running
        .app
        .watcher
        .saw(&profile.project().join("src/again.ts"), true);
    running.settle();
    running.run_from_palette("Open in Find Window");
    assert!(!is_open(&running));
    assert_eq!(
        find_window_rows(&running),
        [
            "2 matches of “needle again” in 2 files",
            "docs/guide.md",
            NEEDLES[1],
            "src/again.ts",
            "// needle again",
        ]
    );
    assert_eq!(running.messages(), [""; 0]);
}

/// Before Find in Files looked for anything, Open in Find Window says so, and the window Find stays as it was.
#[gpui_kit::test]
fn ui21_open_in_find_window_without_a_search_says_so(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.execute(OPEN_IN_FIND_WINDOW, Vec::new());
    let said = running.app.services.notifications.history("en").into_iter();
    let said: Vec<_> = said
        .filter(|shown| shown.id == NOTHING_FOR_FIND_WINDOW)
        .map(|shown| shown.text)
        .collect();
    assert_eq!(
        said,
        [
            "Find in Files has not looked for anything in this window yet. Search there first: then Open in Find \
             Window shows what it found."
        ]
    );
    assert_eq!(running.rows(FIND_WINDOW), None, "not shown");
}

/// A source of text of a plugin of the test: for `gated` it finds a line at once and another one when the test
/// lets it.
struct Gated {
    results: SearchResults,
    gate: async_channel::Receiver<()>,
}

fn gated_line(path: &str) -> SearchResult {
    SearchResult {
        label: "const gated = 1;".into(),
        matches: vec![Span { start: 6, end: 11 }],
        detail: None,
        icon: None,
        rank: 0,
        target: SearchTarget::Location(Location {
            path: path.into(),
            range: Range::new(Position::new(0, 6), Position::new(0, 11)),
        }),
    }
}

impl SearchHandler for Gated {
    fn search(&self, _: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if query.text != "gated" {
                return Ok(());
            }
            self.results
                .add(query.run, vec![gated_line("src/first.ts")])?;
            let _ = self.gate.recv().await;
            self.results
                .add(query.run, vec![gated_line("src/second.ts")])?;
            Ok(())
        })
    }
}

fn register_gated(running: &Running) -> async_channel::Sender<()> {
    let (open, gate) = async_channel::unbounded();
    let plugin = Plugin {
        manifest: Manifest {
            id: "gated".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                SearchSource {
                    id: "gated.text".into(),
                    kind: SearchKind::Text,
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Gated\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            search_handler: Some(Arc::new(Gated {
                results: running.app.services.search.clone(),
                gate,
            })),
            ..Handlers::default()
        },
    };
    running
        .app
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
    running.settle();
    open
}

/// A search that has not ended when its lines go to the window Find goes on there to its end; a new search in
/// Find in Files leaves the window Find with what it had, said to be stopped.
#[gpui_kit::test]
fn ui21_a_search_that_goes_on_goes_on_for_the_window_find(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let gate = register_gated(&running);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("gated");
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(std::time::Duration::from_millis(100));
    running.settle();
    assert_eq!(rows(&running, LINES_ID), ["const gated = 1;"]);
    assert_eq!(
        label(&running, STATUS_ID).as_deref(),
        Some("1 match in 1 file so far…")
    );
    click(&running, OPEN_IN_FIND_WINDOW_ID);
    assert!(!is_open(&running));
    assert_eq!(
        find_window_rows(&running),
        [
            "1 match of “gated” in 1 file so far…",
            "src/first.ts",
            "const gated = 1;"
        ]
    );
    assert!(state(&running).feeds_find_window);

    gate.try_send(()).unwrap();
    running.settle();
    assert_eq!(
        find_window_rows(&running),
        [
            "2 matches of “gated” in 2 files",
            "src/first.ts",
            "const gated = 1;",
            "src/second.ts",
            "const gated = 1;",
        ]
    );
    assert!(!state(&running).feeds_find_window, "ended");
    assert_eq!(
        running.selected_row(FIND_WINDOW).as_deref(),
        Some("const gated = 1;")
    );

    // Again, and another search before it ends.
    running.execute(FIND_IN_FILES, Vec::new());
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(std::time::Duration::from_millis(100));
    running.settle();
    running.press("alt-f7");
    assert!(state(&running).feeds_find_window);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("other");
    assert!(!state(&running).feeds_find_window);
    assert_eq!(
        find_window_rows(&running)[0],
        "1 match of “gated” in 1 file: another search began before this one ended"
    );
    gate.try_send(()).unwrap();
    running.settle();
    assert_eq!(rows(&running, LINES_ID), [""; 0]);
}

/// The keys of before in the new window: the words and the expressions, the arrows both ways, Escape closes and
/// gives the focus back.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_keys_of_before_work_in_the_new_window(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.open_file("src/main.ts");
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("need");
    assert_eq!(rows(&running, LINES_ID).len(), 5);
    running.press("alt-w");
    assert!(state(&running).options.whole_word);
    assert_eq!(label(&running, STATUS_ID).as_deref(), Some("Nothing found"));
    running.press("alt-w");
    running.press("alt-x");
    assert!(state(&running).options.regular_expression);
    // After a click in the query too.
    click_field(&running, QUERY_ID);
    running.press("down down down");
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[3]));
    running.press("up");
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[2]));
    running.press("escape");
    assert!(!is_open(&running));
    assert!(
        running.context().contains("editor"),
        "the focus is back in the editor"
    );
}

/// What a reader of the screen hears of the new parts.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_the_new_parts_are_read_by_a_screen_reader(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let element = |id: &'static str| running.update(|window, _| window.find(id));
    assert_eq!(
        label(&running, FIND_IN_FILES_ID).as_deref(),
        Some("Find in Files")
    );
    assert_eq!(field(&running, QUERY_ID).label(), Some("Text to find"));
    assert_eq!(field(&running, MASK_ID).label(), Some("File mask"));
    let mask_on = element(MASK_ON_ID);
    assert_eq!(
        (mask_on.role(), mask_on.label()),
        (Some(Role::CheckBox), Some("File mask"))
    );
    assert_eq!(mask_on.checked(), Some(false));
    for (id, said) in [
        (MATCH_CASE_ID, "Match case (Alt+C)"),
        (WHOLE_WORD_ID, "Words (Alt+W)"),
        (REGULAR_EXPRESSION_ID, "Regular expression (Alt+X)"),
        (IN_PROJECT_ID, "In Project"),
        (IN_DIRECTORY_ID, "Directory"),
    ] {
        assert_eq!(element(id).label(), Some(said), "{id}");
    }
    let lines = element(LINES_ID);
    assert_eq!(
        (lines.role(), lines.label()),
        (Some(Role::ListBox), Some("Lines found"))
    );
    let first = &row_elements(&running)[0];
    assert_eq!(
        (first.label(), first.description(), first.selected()),
        (Some(NEEDLES[0]), Some("guide.md 3"), Some(true))
    );
    let open = element(OPEN_IN_FIND_WINDOW_ID);
    assert_eq!(
        (open.role(), open.label()),
        (Some(Role::Button), Some("Open in Find Window"))
    );
    click(&running, IN_DIRECTORY_ID);
    assert_eq!(
        field(&running, DIRECTORY_ID).label(),
        Some("Directory from the root of the project")
    );
}

/// A click on a row selects its line and leaves the focus in the query; a double click opens the line; Page Down
/// and Page Up go by the rows in sight; a press on the edge of a field puts the focus in its text.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn ui21_a_click_selects_a_line_and_a_double_click_opens_it(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(FIND_IN_FILES, Vec::new());
    running.type_text("needle");
    let click_row = |index: usize, count: usize| {
        let at = row_elements(&running)[index].bounds().center();
        running.update(|window, cx| {
            let origin = window.find(LINES_ID).bounds().origin;
            let options = gpui_kit::test::ClickOptions::new()
                .with_offset(at - origin)
                .with_count(count);
            window.click_with_options(LINES_ID, options, cx);
        });
        running.settle();
    };
    click_row(2, 1);
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[2]));
    assert!(is_open(&running));
    // The arrows still work: the focus is in the query.
    running.press("down");
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[3]));
    running.press("pageup");
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[0]));
    running.press("pagedown");
    assert_eq!(highlighted(&running, LINES_ID).as_deref(), Some(NEEDLES[4]));
    // A press on the edge of the query field, the focus in another field: the text of the query gets it.
    click(&running, IN_DIRECTORY_ID);
    let height = bounds(&running, QUERY_ID).size.height;
    running.update(|window, cx| window.click_at(QUERY_ID, point(px(2.), height / 2.), cx));
    running.settle();
    running.type_text("zz");
    assert_eq!(
        state(&running).options.directory,
        None,
        "nothing typed in the directory"
    );
    assert_eq!(label(&running, STATUS_ID).as_deref(), Some("Nothing found"));
    running.press("backspace backspace");
    click(&running, IN_PROJECT_ID);
    assert_eq!(rows(&running, LINES_ID), NEEDLES);
    click_row(1, 2);
    assert!(!is_open(&running));
    let active = running
        .app
        .documents
        .active()
        .expect("an editor has the focus");
    assert_eq!(active.path, "docs/guide.md");
    assert_eq!(active.caret, Position::new(3, 0));
}

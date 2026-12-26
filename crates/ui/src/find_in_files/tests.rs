//! N9: Find in Files over a source of text that the test holds: what comes in parts, what a new query cancels, what goes
//! on for the tool window Find. The rest of the window is tested with the plugin `search`, in `crates/app/tests/find`.

use std::sync::{Arc, Mutex};

use rune::Runtime;
use webcyclone_core::{
    SearchResults, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        languages::Location,
        search::{Search as _, SearchKind, SearchQuery, SearchResult, SearchTarget},
        search_handler::SearchHandler,
        text::{Position, Range, Span},
    },
    testing::{plugin, search_source},
};

use super::{
    CARD, FindInFiles, QUERY, REPLACE_ALL,
    kept::Kept,
    replace::{self, DETAIL, QUESTION},
    row_key, view,
    within::Context,
};
use crate::{
    editor::language::windows::FIND_WINDOW,
    find_window,
    testing::{
        TestProject, element_text, focused, headless, press_keys, settle, type_text, until_open,
        wait_until,
    },
    window::State,
};

/// A source of text: for each query it finds a line in `first.ts` at once, and in `second.ts` when the test lets it; for
/// `library` also one in a package, for `many` as many as it may, and it fails after `broken`.
struct Source {
    results: SearchResults,
    gate: async_channel::Receiver<()>,
    /// The queries that came, and `cancelled` for each one that was dropped before its end.
    log: Arc<Mutex<Vec<String>>>,
}

/// Says in the log that a search was dropped: the core drops the call of a source whose search nobody needs.
struct Asked {
    log: Arc<Mutex<Vec<String>>>,
    has_ended: bool,
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.has_ended {
            self.log.lock().unwrap().push("cancelled".into());
        }
    }
}

fn line(path: &str, number: u32) -> SearchResult {
    SearchResult {
        label: "  const found = 1;".into(),
        matches: vec![Span { start: 8, end: 13 }],
        detail: None,
        icon: None,
        rank: 0,
        target: SearchTarget::Location(Location {
            path: path.into(),
            range: Range::new(Position::new(number, 8), Position::new(number, 13)),
        }),
    }
}

impl SearchHandler for Source {
    fn search(&self, _: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.log.lock().unwrap().push(query.text.clone());
            let mut asked = Asked {
                log: self.log.clone(),
                has_ended: false,
            };
            self.results.add(query.run, vec![line("first.ts", 3)])?;
            let _ = self.gate.recv().await;
            self.results.add(query.run, vec![line("second.ts", 0)])?;
            if query.text == "library" {
                let package = line("node_modules/x/index.ts", 0);
                self.results.add(query.run, vec![package])?;
            }
            if query.text == "many" {
                for part in 0..query.limit.div_ceil(1000) {
                    let lines = (0..1000).map(|at| line("many.ts", part * 1000 + at));
                    self.results.add(query.run, lines.collect())?;
                }
            }
            asked.has_ended = true;
            match query.text.as_str() {
                "broken" => Err(replace::nothing_to_undo(replace::UNDO)),
                _ => Ok(()),
            }
        })
    }
}

struct Window {
    project: TestProject,
    rt: Runtime<State>,
    gate: async_channel::Sender<()>,
    log: Arc<Mutex<Vec<String>>>,
}

fn window() -> Window {
    let project = TestProject::new()
        .file("first.ts", "a\nb\nc\n  const found = 1;\n")
        .file("second.ts", "  const found = 1;\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let (gate, waits) = async_channel::unbounded();
    let log = Arc::<Mutex<Vec<String>>>::default();
    let services = rt.state.project.as_ref().unwrap();
    let mut source = plugin(
        "held",
        vec![search_source("held.text", SearchKind::Text).into()],
    );
    source.handlers.search_handler = Some(Arc::new(Source {
        results: services.services.search.clone(),
        gate: waits,
        log: log.clone(),
    }));
    let registered = services.registry.register(source, TrustLevel::BuiltIn);
    registered.unwrap();
    // What the window had in the run before would take the place of what a test sets.
    wait_until(&mut rt, "what is kept", |s| {
        matches!(s.find_in_files.stored, Kept::Read(_))
    });
    Window {
        project,
        rt,
        gate,
        log,
    }
}

impl Window {
    fn open(&mut self) {
        press_keys(&mut self.rt, "cmd-shift-f");
        settle(&mut self.rt, 2);
        assert_eq!(focused(&mut self.rt).as_deref(), Some(QUERY));
    }

    fn dialog(&self) -> &FindInFiles {
        &self.rt.state.find_in_files
    }

    /// Pastes a query: it comes in one frame.
    fn paste(&mut self, query: &str) {
        self.rt.paste(query.to_owned());
        settle(&mut self.rt, 1);
    }

    fn until_lines(&mut self, count: usize) {
        wait_until(&mut self.rt, &format!("{count} lines"), |s| {
            s.find_in_files.live().shown().lines.len() == count
        });
    }

    fn says(&self) -> String {
        view::status(self.dialog()).0
    }
}

/// N9: lines come in parts, with the counter that says that the search goes on; the chosen line stays chosen; the lines
/// of the query before stay until the new ones come, and its search is cancelled.
#[test]
fn n9_the_lines_come_in_parts_and_a_new_query_cancels_the_search() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.until_lines(1);
    assert_eq!(window.says(), "1 match in 1 file so far…");
    assert_eq!(window.dialog().selected(), Some(0), "the first line");
    window.gate.try_send(()).unwrap();
    window.until_lines(2);
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    assert_eq!(window.says(), "2 matches in 2 files");
    press_keys(&mut window.rt, "down");
    assert_eq!(window.dialog().selected(), Some(1));

    // Another query: its first line is chosen, not the place of before.
    press_keys(&mut window.rt, "cmd-a");
    window.paste("other");
    assert!(!window.dialog().live().shown().lines.is_empty(), "kept");
    window.until_lines(1);
    assert_eq!(window.dialog().selected(), Some(0));

    // And one more before that one ended.
    press_keys(&mut window.rt, "cmd-a");
    window.paste("third");
    // Nobody lets the one before go on: it would come to its end now and then.
    let log = window.log.clone();
    wait_until(&mut window.rt, "the search before is not needed", |_| {
        let log = log.lock().unwrap();
        let has = |what: &str| log.iter().any(|said| said == what);
        has("cancelled") && has("third")
    });
    let asked = log.lock().unwrap().clone();
    let asked: Vec<_> = asked.iter().filter(|said| *said != "cancelled").collect();
    assert_eq!(asked, ["found", "other", "third"]);

    // Without a text there is nothing to look for.
    press_keys(&mut window.rt, "cmd-a backspace");
    settle(&mut window.rt, 1);
    assert!(window.dialog().live().shown().lines.is_empty());
    assert_eq!(window.says(), "");
}

/// N35: a file that cannot be read may have its lines in the comments or not: the answer says that it is not whole. A
/// file that went away has no lines any more, and nothing is said.
#[test]
fn n35_a_file_that_cannot_be_read_is_told() {
    for is_there in [true, false] {
        let mut window = window();
        let first = window.project.root().join("first.ts");
        std::fs::remove_file(&first).unwrap();
        if is_there {
            std::fs::create_dir(&first).unwrap();
        }
        window
            .rt
            .update(|s, _| s.find_in_files.context = Context::InComments);
        window.open();
        window.paste("found");
        window.gate.try_send(()).unwrap();
        wait_until(&mut window.rt, "the end", |s| {
            s.find_in_files.live().has_ended()
        });
        let shown = window.dialog().live().shown();
        assert!(shown.lines.is_empty());
        let code = shown.error.as_ref().map(|error| error.code.as_str());
        assert_eq!(code, is_there.then_some("documents.not-text"));
    }
}

/// N9: more lines above the chosen one do not take the choice from it.
#[test]
fn n9_the_chosen_line_stays_when_better_ones_come_above() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.until_lines(1);
    window.rt.update(|s, _| {
        let mut found = s.find_in_files.live.shown().clone();
        found.lines.insert(0, line("above.ts", 0));
        s.find_in_files.live.show_for_test(found);
        super::take_lines(s);
    });
    assert_eq!(window.dialog().selected(), Some(1));
    // The first lines of another query: the first one is chosen, though the chosen place is among them.
    window.rt.update(|s, _| {
        s.find_in_files.is_new = true;
        super::take_lines(s);
    });
    assert_eq!(window.dialog().selected(), Some(0));
}

/// N9, N36: the keys of a window that stayed open look again: the files may have changed meanwhile.
#[test]
fn n9_the_keys_of_an_open_window_look_again() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.until_lines(1);
    crate::testing::click(&mut window.rt, view::PIN);
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "the file", |s| s.editor.front().is_some());
    settle(&mut window.rt, 4);
    assert!(window.dialog().is_open && !window.dialog().has_the_focus());
    window.log.lock().unwrap().clear();
    window.open();
    assert_eq!(window.dialog().query.text, "found");
    let log = window.log.clone();
    wait_until(&mut window.rt, "the same question", |_| {
        log.lock().unwrap().iter().any(|said| said == "found")
    });
}

/// N9, UI-21: a search that stopped at the limit of the window goes on for the tool window, which shows more.
#[test]
fn n9_a_search_that_was_cut_goes_on_in_the_tool_window() {
    let mut window = window();
    window.gate.try_send(()).unwrap();
    window.gate.try_send(()).unwrap();
    window.open();
    window.paste("many");
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    let shown = window.dialog().live().shown();
    assert!(shown.is_cut);
    let shown = shown.lines.len();
    press_keys(&mut window.rt, "alt-f7");
    wait_until(&mut window.rt, "more lines", |s| {
        let shared = s.project.as_ref().unwrap().language.shared().unwrap();
        let searches = shared.find.searches();
        let front = searches.front();
        front.is_some_and(|search| search.found().places.len() > shown)
    });
}

/// N35: a source stops at its own limit before the lines that count are all there: the window does not say that it has
/// all of them.
#[test]
fn n35_a_source_that_stopped_is_not_the_end() {
    let mut window = window();
    window.gate.try_send(()).unwrap();
    window.open();
    window.rt.update(|s, _| {
        s.find_in_files.context = super::within::Context::InComments;
    });
    window.paste("many");
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    let shown = window.dialog().live().shown();
    assert!(shown.lines.is_empty() && shown.is_cut);
}

/// N9, N36: Escape gives the focus back to the tool window that had it, also from a pinned window.
#[test]
fn n9_the_tool_window_gets_its_focus_back() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.gate.try_send(()).unwrap();
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    press_keys(&mut window.rt, "cmd-enter");
    wait_until(&mut window.rt, "the focus in the tool window", |s| {
        s.shell.places.has_focus(FIND_WINDOW)
    });
    settle(&mut window.rt, 2);
    let list = Some(crate::tool_windows::content_key(FIND_WINDOW));
    assert_eq!(focused(&mut window.rt), list);
    // The last time it is pinned before it opens.
    for is_pinned in [false, true, true] {
        window.open();
        if window.dialog().is_pinned() != is_pinned {
            crate::testing::click(&mut window.rt, view::PIN);
            settle(&mut window.rt, 2);
        }
        assert_eq!(window.dialog().is_pinned(), is_pinned);
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 2);
        assert!(!window.dialog().is_open);
        assert_eq!(focused(&mut window.rt), list, "pinned: {is_pinned}");
    }
}

/// N9: a window that closes cancels its search, gives the focus back and keeps its texts; opened again it looks for the
/// same.
#[test]
fn n9_a_closed_window_cancels_its_search_and_keeps_its_query() {
    let mut window = window();
    crate::testing::open_file(&mut window.rt, "first.ts");
    let editor = focused(&mut window.rt);
    window.open();
    window.paste("found");
    window.until_lines(1);
    press_keys(&mut window.rt, "alt-c escape");
    settle(&mut window.rt, 2);
    assert!(!window.dialog().is_open);
    assert!(window.dialog().live().shown().lines.is_empty());
    assert_eq!(focused(&mut window.rt), editor);

    window.open();
    assert!(window.dialog().match_case);
    window.until_lines(1);
    assert_eq!(window.dialog().query.text, "found");
    type_text(&mut window.rt, "x");
    assert_eq!(window.dialog().query.text, "x", "the query was selected");
    // Pinned, it is no modal one: nobody but the window itself gives the focus back.
    crate::testing::click(&mut window.rt, view::PIN);
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(!window.dialog().is_open);
    window.open();
    assert!(window.dialog().is_pinned());
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(!window.dialog().is_open);
    assert_eq!(focused(&mut window.rt), editor, "pinned");
}

/// N9, UI-21: Open in Find Window while the search goes on: the tool window has the lines there are and gets the rest.
#[test]
fn n9_a_search_that_goes_on_feeds_the_tool_window() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.until_lines(1);
    press_keys(&mut window.rt, "alt-f7");
    assert!(!window.dialog().is_open);
    let rows = |s: &State| s.tool_windows.rows(FIND_WINDOW);
    let has = |s: &State, summary: &str| rows(s).first().is_some_and(|row| row.trim() == summary);
    wait_until(&mut window.rt, "the first line in the tool window", |s| {
        has(s, "1 match of “found” in 1 file so far…")
    });
    // The search of the window, which was cancelled, and the one of the tool window.
    window.gate.try_send(()).unwrap();
    window.gate.try_send(()).unwrap();
    wait_until(&mut window.rt, "the rest", |s| {
        let is_read = !rows(s).iter().any(|row| row.trim() == "…");
        has(s, "2 matches of “found” in 2 files") && rows(s).len() == 5 && is_read
    });
    let shown: Vec<_> = rows(&window.rt.state);
    let shown: Vec<_> = shown.iter().map(|row| row.trim()).collect();
    assert_eq!(
        shown[1..],
        [
            "first.ts",
            "const found = 1;",
            "second.ts",
            "const found = 1;"
        ]
    );
    let selected = window.rt.state.tool_windows.selected_element(FIND_WINDOW);
    assert_eq!(selected, Some(format!("1/{}", find_window::tree::id_of(0))));
}

/// N9: the window stays inside of the one of the project, whatever the mouse does, and by its left top corner when that
/// one is too small.
#[test]
fn n9_the_place_of_the_window_is_inside() {
    let inside = |place| view::inside(place, [100., 50.], [400., 300.]);
    assert_eq!(inside([20., 30.]), [20., 30.]);
    assert_eq!(inside([-20., -30.]), [0., 0.]);
    assert_eq!(inside([1000., 1000.]), [300., 250.]);
    assert_eq!(view::inside([5., 5.], [100., 50.], [80., 20.]), [0., 0.]);
}

/// N9, NAV-7: ten thousand lines cost a frame no more than ten: only the ones in sight are built.
#[test]
fn n9_only_the_lines_in_sight_are_built() {
    let mut window = window();
    window.open();
    window.paste("found");
    window.until_lines(1);
    window.rt.update(|s, _| {
        let mut found = s.find_in_files.live.shown().clone();
        found.lines = (0..10_000).map(|at| line("many.ts", at)).collect();
        s.find_in_files.live.show_for_test(found);
        super::take_lines(s);
    });
    settle(&mut window.rt, 3);
    let elements = window.rt.elements();
    let is_row = |key: &str| key.starts_with("find-in-files-line-") && !key.contains("-code");
    let rows = elements
        .iter()
        .filter(|element| element.key.as_deref().is_some_and(is_row));
    let rows = rows.count();
    assert!(rows > 3 && rows < 200, "{rows}");
    assert!(window.rt.find(&row_key(0)).is_some());
    assert!(window.rt.find(CARD).is_some());
}

impl Window {
    /// Replace in Files with a query and what takes its place.
    fn replacing(&mut self, query: &str) {
        press_keys(&mut self.rt, "cmd-shift-r");
        settle(&mut self.rt, 2);
        self.paste(query);
        // The lines of the query before stay for a moment.
        wait_until(&mut self.rt, "the lines of the query", |s| {
            let live = &s.find_in_files.live;
            live.shows_last() && !live.shown().lines.is_empty()
        });
        press_keys(&mut self.rt, "tab");
        self.paste("made");
    }

    /// The source says the rest to every search that waits, and the one of Replace All ends.
    fn counted(&mut self) {
        self.gate.try_send(()).unwrap();
        self.gate.try_send(()).unwrap();
        wait_until(&mut self.rt, "all the matches", |s| {
            let dialog = &s.find_in_files;
            dialog.replacing().is_asking() || !dialog.replacing().is_busy()
        });
        settle(&mut self.rt, 2);
    }

    /// What a screen reader has of an element has `what` in it.
    #[track_caller]
    fn reads(&self, key: &str, what: &str) {
        let node = element_text(&self.rt, key).unwrap_or_default();
        assert!(node.contains(what), "{key}: {node:?}");
    }

    fn on_disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.project.root().join(path)).unwrap()
    }
}

/// N11: Replace All before the search came to its end looks for all the matches first and asks then; another query
/// meanwhile takes the question back.
#[test]
fn n11_replace_all_waits_for_every_match() {
    let mut window = window();
    window.replacing("found");
    press_keys(&mut window.rt, "alt-shift-enter");
    settle(&mut window.rt, 2);
    assert_eq!(window.says(), "Counting the matches…");
    assert!(window.rt.find(QUESTION).is_none());
    window.counted();
    window.reads(QUESTION, "Replace 2 matches in 2 files?");
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "the end", |s| !s.find_in_files.is_open);
    assert_eq!(window.on_disk("first.ts"), "a\nb\nc\n  const made = 1;\n");
    assert_eq!(window.on_disk("second.ts"), "  const made = 1;\n");

    window.replacing("made");
    press_keys(&mut window.rt, "alt-shift-enter");
    settle(&mut window.rt, 2);
    assert!(window.dialog().replacing().is_busy());
    press_keys(&mut window.rt, "shift-tab cmd-a");
    window.paste("const");
    settle(&mut window.rt, 2);
    assert!(!window.dialog().replacing().is_busy());
    assert!(window.rt.find(QUESTION).is_none());
}

/// N11: the files of a library stay as they are: Replace All says how many, Replace says that the file is not the
/// person's own.
#[test]
fn n11_a_library_is_left_alone() {
    let mut window = window();
    window.replacing("library");
    window.gate.try_send(()).unwrap();
    window.until_lines(3);
    press_keys(&mut window.rt, "alt-shift-enter");
    settle(&mut window.rt, 2);
    if window.rt.find(QUESTION).is_none() {
        // The end of the search came after its last line.
        window.counted();
    }
    window.reads(QUESTION, "Replace 2 matches in 2 files?");
    window.reads(DETAIL, "Not your own and left as they are: 1 file.");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(window.dialog().is_open);
    press_keys(&mut window.rt, "down down alt-enter");
    settle(&mut window.rt, 2);
    assert_eq!(
        window.says(),
        "node_modules/x/index.ts is not your own file: open it to change it"
    );
}

/// N33: Replace All of the tool window leaves the files of a library too: their places stay in the list.
#[test]
fn n33_a_library_stays_in_the_list() {
    const PACKAGE: &str = "node_modules/x/index.ts";
    let mut window = window();
    let root = window.project.root().to_owned();
    std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
    std::fs::write(root.join("first.ts"), "a\nb\nc\n  const library = 1;\n").unwrap();
    for path in ["second.ts", PACKAGE] {
        std::fs::write(root.join(path), "  const library = 1;\n").unwrap();
    }
    window.replacing("library");
    window.gate.try_send(()).unwrap();
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    press_keys(&mut window.rt, "cmd-enter");
    let has = |s: &State, path: &str| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.iter().any(|row| row.trim() == path)
    };
    wait_until(&mut window.rt, "the places", |s| {
        has(s, "first.ts") && has(s, PACKAGE)
    });
    window.rt.update(|s, tx| {
        find_window::run(s, find_window::REPLACE_ALL, tx);
    });
    wait_until(&mut window.rt, "the library alone", |s| {
        !has(s, "first.ts") && !has(s, "second.ts") && has(s, PACKAGE)
    });
    assert_eq!(window.on_disk("second.ts"), "  const made = 1;\n");
    assert_eq!(window.on_disk(PACKAGE), "  const library = 1;\n");
}

/// N11: a search that did not come to its end has not all the matches: nothing is replaced.
#[test]
fn n11_a_search_that_failed_replaces_nothing() {
    let mut window = window();
    window.replacing("broken");
    window.gate.try_send(()).unwrap();
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "alt-shift-enter");
    settle(&mut window.rt, 2);
    assert!(window.rt.find(QUESTION).is_none());
    assert!(window.says().starts_with("The search did not work"));
    assert!(window.dialog().refusal.is_some());
}

/// N11: Undo Replace in Files that did not work can be tried again.
#[test]
fn n11_an_undo_that_failed_can_be_tried_again() {
    let mut window = window();
    let made = |s: &State| s.find_in_files.replacing.made.len();
    let error = Err(replace::nothing_to_undo(replace::UNDO));
    window
        .rt
        .update(|s, _| replace::went_back(s, error, Arc::default()));
    assert_eq!(made(&window.rt.state), 1);
    window
        .rt
        .update(|s, _| replace::went_back(s, Ok(Vec::new()), Arc::default()));
    assert_eq!(made(&window.rt.state), 1);
}

/// N11: more matches than Replace All takes at once: it says so instead of changing a part of them.
#[test]
fn n11_too_many_matches_are_not_replaced_in_part() {
    let mut window = window();
    window.replacing("many");
    window.gate.try_send(()).unwrap();
    wait_until(&mut window.rt, "the end", |s| {
        s.find_in_files.live().has_ended()
    });
    settle(&mut window.rt, 2);
    crate::testing::click(&mut window.rt, REPLACE_ALL);
    window.counted();
    assert!(window.rt.find(QUESTION).is_none());
    let count = replace::MOST;
    assert!(
        window
            .says()
            .starts_with(&format!("There are more than {count} lines"))
    );
}

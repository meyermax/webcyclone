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
    replace::{self, DETAIL, QUESTION},
    row_key, view,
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
/// `library` also one in a package, for `many` as many as it may.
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
            Ok(())
        })
    }
}

struct Window {
    _project: TestProject,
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
    Window {
        _project: project,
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
    window.gate.try_send(()).unwrap();
    window.gate.try_send(()).unwrap();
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
    assert_eq!(
        selected,
        Some(format!("1/{}", find_window::found::id_of(0)))
    );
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
        self.until_lines(1);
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
        let dialog = &self.rt.state.find_in_files;
        let (is_open, is_asking) = (dialog.is_open, dialog.replacing().is_asking());
        assert!(
            node.contains(what),
            "{key}: {node:?}, open {is_open}, asking {is_asking}, status {:?}, found {:?}",
            self.says(),
            of_the_question(&self.rt)
        );
    }

    fn on_disk(&self, path: &str) -> String {
        std::fs::read_to_string(self._project.root().join(path)).unwrap()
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

/// The elements of the question, for what a failed test says.
fn of_the_question(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements().into_iter();
    let keys = elements.filter_map(|element| element.key);
    keys.filter(|key| key.contains("replace-in-files"))
        .collect()
}

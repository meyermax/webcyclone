//! N36: Find in Files stays beside the work when it is pinned, its size changes by its edges, what the person set is
//! there in the next run, the code of the chosen line is edited in place, and its lines may take the place of another
//! search in the tool window Find.

use webcyclone_core::testing::wait;
use webcyclone_ui::{
    editor::{find::history, language::windows::FIND_WINDOW},
    find_in_files::{
        CARD, LINES, MASK_FIELD, MASK_ON, NEW_TAB, PIN, PREVIEW, SPLIT, Scope, TO_FIND_WINDOW, TOP,
        WHOLE_WORDS, edge_key,
    },
    testing::{element, press_keys, select, settle, type_text, wait_until},
};

use super::{NEEDLES, Window, searching, window, window::drag, window_of};

const PREVIEW_TEXT: &str = "find-in-files-preview-text";
const GUIDE: &str = "docs/guide.md";

impl Window {
    fn drag_by(&mut self, key: &str, by: (f32, f32)) {
        let [x, y, width, height] = self.rect(key);
        drag(&mut self.rt, (x + width / 2., y + height / 2.), by);
    }

    /// The next run of the program over the same project.
    fn again(mut self) -> Self {
        settle(&mut self.rt, 2);
        let project = self.rt.state.project.clone().expect("a project");
        wait(project.own.storage.stores().write_all());
        drop((project, self.rt));
        window_of(self.project)
    }

    /// Whether a check box, a switch or a button is on.
    pub(super) fn is_on(&self, key: &str) -> bool {
        element(&self.rt, key).test_id.as_deref() == Some(webcyclone_view_api::CHECKED)
    }
}

/// N36: the right edge, the bottom one and the corner change the size, the other edges stay; the line between the lines
/// and the code moves; a drag that Escape ends changes nothing.
#[test]
fn n36_the_edges_change_the_size() {
    let mut window = searching("needle");
    // It comes with a spring.
    settle(&mut window.rt, 60);
    let [x, y, width, height] = window.rect(CARD);
    window.drag_by(edge_key([true, false]), (-120., 30.));
    assert_eq!(window.rect(CARD), [x, y, width - 120., height]);
    window.drag_by(edge_key([false, true]), (40., -60.));
    assert_eq!(window.rect(CARD), [x, y, width - 120., height - 60.]);
    window.drag_by(edge_key([true, true]), (20., 10.));
    let size = window.rect(CARD);
    assert_eq!(size, [x, y, width - 100., height - 50.]);
    // It does not get smaller than what is in it needs.
    window.drag_by(edge_key([true, true]), (-2000., -2000.));
    let [_, _, least, _] = window.rect(CARD);
    assert!((400. ..700.).contains(&least), "{least}");

    // There is room for the lines and for the code again.
    window.drag_by(edge_key([false, true]), (0., 200.));
    let lines = window.rect(LINES);
    window.drag_by(SPLIT, (0., -40.));
    let shorter = window.rect(LINES);
    assert_eq!(shorter[3], lines[3] - 40.);
    assert!(window.rect(PREVIEW)[1] < lines[1] + lines[3]);

    let [x, y, w, h] = window.rect(edge_key([true, false]));
    window.rt.pointer_down(x + w / 2., y + h / 2.);
    window.rt.pointer_move(x + 60., y + h / 2.);
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 40);
    assert!(window.dialog().is_open);
    assert_eq!(window.rect(CARD)[2], least);
}

/// N36: the place, the size, the pin, the mask, the scope and the switches are there in the next run; the query is not.
#[test]
fn n36_what_the_person_set_is_there_in_the_next_run() {
    let mut window = searching("needle");
    settle(&mut window.rt, 60);
    window.drag_by(edge_key([true, true]), (-100., -80.));
    window.drag_by(TOP, (-30., 20.));
    let rect = window.rect(CARD);
    window.click(WHOLE_WORDS);
    window.click(MASK_ON);
    window.click(MASK_FIELD);
    type_text(&mut window.rt, "*.md");
    window.ended();
    window.click(PIN);
    window.click(NEW_TAB);
    window.press("escape");
    assert!(!window.dialog().is_open);

    let mut window = window.again();
    window.open();
    settle(&mut window.rt, 60);
    assert_eq!(window.rect(CARD), rect);
    let dialog = window.dialog();
    assert_eq!(dialog.query.text, "", "it may be a secret");
    assert_eq!(dialog.mask.text, "*.md");
    assert!(dialog.mask_on && dialog.whole_words && dialog.is_pinned());
    assert_eq!(dialog.scope, Scope::Project);
    assert!(!window.is_on(NEW_TAB) && window.is_on(PIN));
    window.write("needle");
    assert_eq!(window.lines(), NEEDLES[..2]);
    // The masks that were used are in the list of the field.
    window.click(MASK_FIELD);
    press_keys(&mut window.rt, "alt-down");
    settle(&mut window.rt, 2);
    assert!(window.rt.find(&history::row_key(0)).is_some());
}

/// N36: a pinned window stays when a line opens, the editor takes the keys, and the keys of the window come back to it with
/// what is selected there; Escape in it closes it.
#[test]
fn n36_a_pinned_window_stays_beside_the_work() {
    let mut window = searching("needle");
    window.click(PIN);
    assert!(window.dialog().is_pinned());
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "the line", |s| {
        s.editor.front().is_some_and(|tab| tab.name == GUIDE)
    });
    settle(&mut window.rt, 4);
    assert!(window.dialog().is_open);
    type_text(&mut window.rt, "typed");
    let text = |window: &Window| window.rt.state.editor.front().unwrap().edit.text.clone();
    assert!(text(&window).contains("typed"), "the editor has the focus");
    assert_eq!(window.dialog().query.text, "needle");
    // Escape is for the editor now.
    press_keys(&mut window.rt, "escape");
    assert!(window.dialog().is_open);

    // A press on the window is not one on the text under it.
    let caret = window.rt.state.editor.front().unwrap().edit.focus;
    let [x, y, width, _] = window.rect(CARD);
    window.rt.pointer_down(x + width / 2., y + 2.);
    window.rt.pointer_up(x + width / 2., y + 2.);
    settle(&mut window.rt, 2);
    let tab = window.rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.focus, caret);

    let at = text(&window).find("again").unwrap();
    select(&mut window.rt, at..at + 5);
    press_keys(&mut window.rt, "cmd-shift-f");
    settle(&mut window.rt, 2);
    window.ended();
    assert_eq!(window.dialog().query.text, "again");
    assert_eq!(window.lines(), ["docs/guide.md:4 needle again"]);
    window.press("escape");
    assert!(!window.dialog().is_open);
}

/// N36: what is typed in the code of the chosen line goes into its file, without a tab, and the lines after it have their
/// new numbers.
#[test]
fn n36_the_code_of_the_chosen_line_is_edited_in_place() {
    let mut window = searching("needle");
    let guide = std::fs::read_to_string(window.project.root().join(GUIDE)).unwrap();
    webcyclone_ui::testing::click(&mut window.rt, PREVIEW_TEXT);
    press_keys(&mut window.rt, "cmd-up");
    type_text(&mut window.rt, "typed\n");
    settle(&mut window.rt, 2);
    let text = format!("typed\n{guide}");
    assert_eq!(window.dialog().preview().text(), Some(&*text));
    let lines = window.lines();
    assert_eq!(lines[0], "docs/guide.md:4 A NEEDLE in the guide.");
    assert_eq!(lines[1], "docs/guide.md:5 needle again");
    assert_eq!(lines[2..], NEEDLES[2..]);
    assert_eq!(window.dialog().selected(), Some(0));
    let file = window.project.root().join(GUIDE);
    wait_until(&mut window.rt, "the file", |_| {
        std::fs::read_to_string(&file).unwrap() == text
    });
    assert!(window.rt.state.editor.tabs.is_empty());

    // The window closes before the pause is over: nothing is lost.
    type_text(&mut window.rt, "more");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(!window.dialog().is_open);
    let text = format!("typed\nmore{guide}");
    wait_until(&mut window.rt, "the file after the window", |_| {
        std::fs::read_to_string(&file).unwrap() == text
    });
}

/// N36: without «Open results in new tab» the lines take the place of the search before.
#[test]
fn n36_the_lines_take_the_place_of_another_search() {
    let mut window = window();
    for (query, turns) in [("needle", false), ("again", true), ("menu", false)] {
        window.open();
        window.write(query);
        if turns {
            window.click(NEW_TAB);
        }
        window.click(TO_FIND_WINDOW);
        wait_until(&mut window.rt, query, |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            let says = format!("“{query}”");
            rows.first().is_some_and(|row| row.contains(&says))
        });
        settle(&mut window.rt, 2);
        let shared = window.rt.state.project.as_ref().unwrap().language.shared();
        let count = shared.unwrap().find.searches().tabs().len();
        assert_eq!(count, 1, "{query}");
    }
}

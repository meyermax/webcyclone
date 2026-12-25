//! N33: the places of the tool window Find are looked over: the superfluous ones are excluded or removed, the others
//! replaced at once; a place opens from the keyboard and with one click.

use webcyclone_ui::{
    code_preview::beside::{AUTOSCROLL, autoscroll_key},
    editor::language::windows::FIND_WINDOW,
    find_window::{
        EXPAND_ALL, PIN_TAB, REMOVE, REPLACE_SELECTED as REPLACE_SELECTED_COMMAND, SETTINGS, run,
        view::{REPLACE_ALL, REPLACE_SELECTED, REPLACES},
    },
    testing::{element, element_text, focused, press_keys, settle, wait_until},
    tool_windows::{action_key, content_key, menu_item_key, row_key},
};

use super::{Window, window};

const GUIDE: &str = "docs/guide.md";
const MENU: &str = "src/components/MainMenu.tsx";
const LONG: &str = "src/long.ts";
const MAIN: &str = "src/main.ts";

impl Window {
    /// Replace in Files hands what it found over to the tool window.
    fn looked_over(&mut self, old: &str, new: &str) {
        self.replacing(old, new);
        self.press("cmd-enter");
        self.until_summary(&format!("“{old}”"));
        self.has_places();
    }

    fn has_places(&mut self) {
        wait_until(&mut self.rt, "a selected place", |s| {
            let selected = s.tool_windows.selected_element(FIND_WINDOW);
            selected.is_some_and(|id| id.contains("usage:"))
        });
    }

    fn selected(&self) -> String {
        let windows = &self.rt.state.tool_windows;
        windows.selected_element(FIND_WINDOW).unwrap_or_default()
    }

    /// Whether a screen reader hears that nothing is done with the row.
    fn is_excluded(&self, id: &str) -> bool {
        let node = element_text(&self.rt, &row_key(FIND_WINDOW, id)).unwrap_or_default();
        node.contains("excluded")
    }

    /// Presses a button of the bar under the places, and waits for the files.
    fn replace_by(&mut self, button: &str) {
        // Another one of the same kind takes the place of the last one.
        let before = self.notifications();
        self.click(button);
        for _ in 0..600 {
            settle(&mut self.rt, 1);
            if self.notifications() != before {
                settle(&mut self.rt, 3);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("nothing was replaced: {:?}", self.notifications());
    }

    /// The editor in front has the place, its line counted from 0.
    fn until_place(&mut self, path: &str, line: usize) {
        wait_until(&mut self.rt, &format!("{path}:{line}"), |s| {
            let tab = s.editor.front();
            tab.is_some_and(|tab| tab.name == path && tab.caret_line == line)
        });
    }

    fn is_ready(&self, button: &str) -> bool {
        !element(&self.rt, button).disabled
    }
}

/// N33: ⌫ excludes a place and goes on to the next row, ⇧⌫ returns it on the way back, ⌥⌫ takes the row away; a file
/// stands for its places. The summary counts them.
#[test]
fn n33_places_are_excluded_and_come_back() {
    let mut window = window();
    window.hand_over("needle");
    window.has_places();
    assert_eq!(window.selected(), "1/usage:0");
    press_keys(&mut window.rt, "backspace");
    window.until_summary("5 matches of “needle” in 4 files, 1 excluded");
    assert!(window.is_excluded("1/usage:0") && !window.is_excluded("1/usage:1"));
    assert_eq!(window.selected(), "1/usage:1");
    press_keys(&mut window.rt, "backspace");
    window.until_summary("2 excluded");
    assert!(window.is_excluded(&format!("1/file:{GUIDE}")));
    // The row after it is the next file.
    assert_eq!(window.selected(), format!("1/file:{MENU}"));
    press_keys(&mut window.rt, "backspace");
    window.until_summary("3 excluded");
    assert!(window.is_excluded("1/usage:2"));

    press_keys(&mut window.rt, "up up shift-backspace");
    window.until_summary("2 excluded");
    assert!(!window.is_excluded("1/usage:1") && window.is_excluded("1/usage:0"));
    assert_eq!(window.selected(), "1/usage:0");

    // A row goes, and the one after it is selected; the last place of a file takes the file with it.
    press_keys(&mut window.rt, "down down down down down");
    assert_eq!(window.selected(), "1/usage:3");
    press_keys(&mut window.rt, "alt-backspace");
    window.until_summary("4 matches of “needle” in 3 files");
    window.until_rows("the file is gone", |shown| !shown.contains(&LONG));
    wait_until(&mut window.rt, "the next place", |s| {
        s.tool_windows.selected_element(FIND_WINDOW).as_deref() == Some("1/usage:4")
    });
    // The search made again has all of them.
    press_keys(&mut window.rt, "cmd-r");
    window.until_summary("5 matches of “needle” in 4 files");
    assert!(!window.rows(FIND_WINDOW)[0].contains("excluded"));

    // The menu of a row has the commands too.
    window.secondary_click(&row_key(FIND_WINDOW, "1/usage:2"));
    window.click(&menu_item_key(FIND_WINDOW, REMOVE));
    window.until_summary("4 matches of “needle” in 3 files");
    window.until_rows("the file is gone", |shown| !shown.contains(&MENU));
}

/// N33: Replace All of the window changes everything but the excluded places, without another question; what was replaced
/// goes from the list, and Undo in a tab or of the notification takes it back.
#[test]
fn n33_replace_all_leaves_what_is_excluded() {
    let mut window = window();
    let (guide, main) = (window.on_disk(GUIDE), window.on_disk(MAIN));
    window.looked_over("needle", "pin");
    window.reads(REPLACES, "“needle” becomes “pin”.");
    press_keys(&mut window.rt, "backspace");
    window.until_summary("1 excluded");
    window.replace_by(REPLACE_ALL);
    assert_eq!(window.notifications(), ["Replaced 4 matches in 4 files."]);
    let left = "# Guide\n\nA NEEDLE in the guide.\npin again\n";
    assert_eq!(window.on_disk(GUIDE), left);
    assert_eq!(window.on_disk(MAIN), main.replace("needle", "pin"));
    window.until_summary("1 match of “needle” in 1 file, 1 excluded");
    window.until_rows("the row that is left", |shown| {
        shown.get(1..) == Some(&[GUIDE, "A NEEDLE in the guide."][..])
    });
    assert!(!window.is_ready(REPLACE_ALL), "the last one is excluded");

    window.execute(webcyclone_ui::find_in_files::replace::UNDO, Vec::new());
    let root = window.project.root().to_owned();
    wait_until(&mut window.rt, "the files of before", move |_| {
        let is = |path, text: &str| std::fs::read_to_string(root.join(path)).unwrap() == text;
        is(GUIDE, &guide) && is(MAIN, &main)
    });
    // That is a change of the file since the search.
    window.until_summary("outdated");
}

/// N33: Replace Selected changes the places of the selected row; the places after them in the file are where the text is
/// now, and the list is not outdated by it. The tab closes with its last place.
#[test]
fn n33_replace_selected_goes_place_by_place() {
    let mut window = window();
    window.looked_over("needle", "a pin");
    window.click(&row_key(FIND_WINDOW, "1/usage:0"));
    window.replace_by(REPLACE_SELECTED);
    assert_eq!(window.notifications(), ["Replaced 1 match in 1 file."]);
    let left = "# Guide\n\nA a pin in the guide.\nneedle again\n";
    assert_eq!(window.on_disk(GUIDE), left);
    window.until_summary("4 matches of “needle” in 4 files");
    settle(&mut window.rt, 40);
    assert!(!window.rows(FIND_WINDOW)[0].contains("outdated"));
    wait_until(&mut window.rt, "the next place", |s| {
        s.tool_windows.selected_element(FIND_WINDOW).as_deref() == Some("1/usage:1")
    });

    // Something else changes the line: it stays, and the person hears of it.
    window.change_on_disk(GUIDE, "nothing\n");
    window.until_summary("outdated");
    window.replace_by(REPLACE_ALL);
    let says = window.notifications().join("|");
    let gone = "Replaced 3 matches in 3 files. 1 line changed meanwhile and stays as it is.";
    assert!(says.contains(gone), "{says}");
    assert_eq!(window.on_disk(GUIDE), "nothing\n");
    window.until_summary("1 match of “needle” in 1 file");
    assert_eq!(window.tabs(), [-1]);
}

/// N33: a line that something else changed stays in the list, though the others of its file were replaced.
#[test]
fn n33_a_line_that_changed_meanwhile_stays_in_the_list() {
    let mut window = window();
    window.looked_over("needle", "pin");
    window.change_on_disk(GUIDE, "# Guide\n\nA NEEDLE in the guide.\nanother\n");
    window.until_summary("outdated");
    window.replace_by(REPLACE_ALL);
    let left = "# Guide\n\nA pin in the guide.\nanother\n";
    assert_eq!(window.on_disk(GUIDE), left);
    window.until_summary("1 match of “needle” in 1 file");
    assert_eq!(window.tabs(), [-1]);
}

/// N33: a tab goes with its last place; a search that was not made to replace has no bar and opens in Replace in Files,
/// and the settings of one that was have what takes the place of the matches.
#[test]
fn n33_the_tab_of_a_replacement() {
    let mut window = window();
    window.hand_over("needle");
    assert!(window.rt.find(REPLACES).is_none());
    window.execute(REPLACE_SELECTED_COMMAND, Vec::new());
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    window.ended();
    assert!(window.dialog().replaces);
    assert_eq!(window.dialog().query.text, "needle");
    window.press("escape");

    window.looked_over("again", "once more");
    assert_eq!(window.tabs(), [1, -2]);
    window.execute(SETTINGS, Vec::new());
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    window.ended();
    assert_eq!(window.dialog().replacement.text, "once more");
    window.press("escape");
    window.replace_by(REPLACE_ALL);
    assert!(window.on_disk(GUIDE).ends_with("needle once more\n"));
    assert_eq!(window.tabs(), [-1]);

    // A pinned one stays with nothing in it.
    window.looked_over("needle", "pin");
    window
        .rt
        .update(|s, tx| run(s, PIN_TAB, tx).unwrap().unwrap());
    window.replace_by(REPLACE_ALL);
    assert!(window.on_disk(GUIDE).ends_with("pin once more\n"));
    assert_eq!(window.tabs(), [-1]);
}

/// N33: with Autoscroll to Source one click shows the place in the editor, and the list keeps the focus; the arrows do it
/// too. Without it a click only selects.
#[test]
fn n33_one_click_shows_the_place() {
    let mut window = window();
    window.hand_over("needle");
    window.has_places();
    window.click(&row_key(FIND_WINDOW, "1/usage:1"));
    settle(&mut window.rt, 20);
    assert!(window.place().is_none());

    window.click(&autoscroll_key(FIND_WINDOW));
    assert!(window.is_on(&autoscroll_key(FIND_WINDOW)));
    window.click(&row_key(FIND_WINDOW, "1/usage:1"));
    window.until_place(GUIDE, 3);
    let list = content_key(FIND_WINDOW);
    assert_eq!(focused(&mut window.rt).as_deref(), Some(&*list));
    window.click(&row_key(FIND_WINDOW, "1/usage:0"));
    window.until_place(GUIDE, 2);
    press_keys(&mut window.rt, "down down down");
    window.until_place(MENU, 1);
    settle(&mut window.rt, 5);
    assert_eq!(focused(&mut window.rt).as_deref(), Some(&*list));
    // The editor that opened did not keep the focus: the keys are still of the list.
    press_keys(&mut window.rt, "up up up");
    window.until_place(GUIDE, 2);

    window.execute(AUTOSCROLL, Vec::new());
    wait_until(&mut window.rt, "the switch", |s| {
        !s.beside.follows(FIND_WINDOW)
    });
    // Another row than the last click was on: two on one row are a double click, which opens the place.
    window.click(&row_key(FIND_WINDOW, "1/usage:1"));
    settle(&mut window.rt, 20);
    assert_eq!(window.selected(), "1/usage:1");
    assert_eq!(window.place(), Some((GUIDE.to_owned(), 2)));
}

/// N33: F4 and ⌘↓ go to the selected place, ⇧↩ opens it in the split at the right.
#[test]
fn n33_the_keys_to_the_source() {
    let mut window = window();
    window.hand_over("needle");
    window.has_places();
    press_keys(&mut window.rt, "f4");
    window.until_place(GUIDE, 2);
    settle(&mut window.rt, 3);
    assert_ne!(
        focused(&mut window.rt),
        Some(content_key(FIND_WINDOW)),
        "the editor has the focus"
    );
    window.click(&row_key(FIND_WINDOW, "1/usage:2"));
    press_keys(&mut window.rt, "cmd-down");
    window.until_place(MENU, 1);
    // Not the row of the last click again: that would be a double click. The last rows are out of sight.
    window.click(&row_key(FIND_WINDOW, "1/usage:1"));
    press_keys(&mut window.rt, "down down down down down down");
    assert_eq!(window.selected(), "1/usage:4");
    press_keys(&mut window.rt, "shift-enter");
    window.until_place(MAIN, 1);
    settle(&mut window.rt, 3);
    let groups = window.rt.state.editor.groups_shown();
    let (left, right) = groups.split_once(" | ").expect("a split");
    assert!(!left.contains(MAIN) && right.contains(MAIN), "{groups}");
}

/// N33: Collapse All leaves the files, Expand All brings their places back.
#[test]
fn n33_everything_collapses_and_expands() {
    let mut window = window();
    window.hand_over("needle");
    window.has_places();
    window.until_summary("4 files");
    window.click(&action_key(
        FIND_WINDOW,
        webcyclone_ui::plugin::COLLAPSE_ALL,
    ));
    wait_until(&mut window.rt, "the files alone", |s| {
        s.tool_windows.rows(FIND_WINDOW).len() == 5
    });
    window.click(&action_key(FIND_WINDOW, EXPAND_ALL));
    wait_until(&mut window.rt, "the places", |s| {
        s.tool_windows.rows(FIND_WINDOW).len() == 10
    });
}

//! N6: the searches in files in the tool window Find: a tab for each, what closes them, Rerun, the settings, and the
//! next place without the window.

use webcyclone_ui::{
    editor::language::windows::FIND_WINDOW,
    find_window::{
        NEXT_OCCURRENCE, PIN_TAB, SETTINGS, menu, run,
        view::{ALL_TABS, TABS, close_key, tab_key},
    },
    testing::{element, open_file, press_keys, settle, wait_until},
};

use super::{NEEDLES, Window, window};

impl Window {
    /// Looks for a text and hands what was found over to the tool window.
    pub(super) fn hand_over(&mut self, query: &str) {
        self.open();
        self.write(query);
        self.press("cmd-enter");
        self.until_summary(&format!("“{query}”"));
    }

    pub(super) fn until_summary(&mut self, part: &str) {
        wait_until(&mut self.rt, part, |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            let is_read = !rows.iter().any(|row| row.trim() == "…");
            is_read && rows.first().is_some_and(|row| row.contains(part))
        });
        settle(&mut self.rt, 2);
    }

    /// The rows of the window are so: the ones below the summary are read after it.
    pub(super) fn until_rows(&mut self, what: &str, are: impl Fn(&[&str]) -> bool) {
        wait_until(&mut self.rt, what, |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            are(&rows.iter().map(|row| row.trim()).collect::<Vec<_>>())
        });
        settle(&mut self.rt, 2);
    }

    /// The tabs that are there, by their numbers, the one in front as a negative number.
    pub(super) fn tabs(&self) -> Vec<i64> {
        let tabs = (1..10).filter(|tab| self.rt.find(&tab_key(*tab)).is_some());
        let numbered = tabs.map(|tab| {
            let is_front = element(&self.rt, &tab_key(tab)).test_id.as_deref()
                == Some(webcyclone_view_api::SELECTED);
            if is_front { -(tab as i64) } else { tab as i64 }
        });
        numbered.collect()
    }

    /// The commands of a person come to the window from a thread of the core.
    fn until_says(&mut self, key: &str, part: &str) {
        for _ in 0..600 {
            settle(&mut self.rt, 1);
            if self.says(key).is_some_and(|says| says.contains(part)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{key} does not say {part}: {:?}", self.says(key));
    }

    pub(super) fn secondary_click(&mut self, key: &str) {
        let (x, y) = self.rt.find(key).expect("the tab");
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        settle(&mut self.rt, 2);
    }

    fn choose(&mut self, item: &str) {
        self.click(&menu::item_key(item));
        settle(&mut self.rt, 2);
    }

    pub(super) fn place(&self) -> Option<(String, usize)> {
        let tab = self.rt.state.editor.front()?;
        Some((tab.name.clone(), tab.caret_line))
    }
}

/// N6: each search has a tab in the title, a press shows it with what was selected in it, the same search comes back to
/// its tab; the keys of the tabs of tool windows go through them.
#[test]
fn n6_each_search_in_files_has_a_tab() {
    let mut window = window();
    window.hand_over("needle");
    window.hand_over("again");
    assert_eq!(window.tabs(), [1, -2]);
    assert_eq!(window.says(&tab_key(1)).as_deref(), Some("“needle”"));
    let rows = window.rows(FIND_WINDOW);
    window.click(&tab_key(1));
    window.until_summary("“needle”");
    assert_eq!(window.tabs(), [-1, 2]);
    press_keys(&mut window.rt, "down down");
    settle(&mut window.rt, 2);
    let chosen = window.rt.state.tool_windows.selected_element(FIND_WINDOW);
    press_keys(&mut window.rt, "ctrl-right");
    window.until_summary("“again”");
    window.until_rows("the rows of the tab", |shown| shown == rows);
    press_keys(&mut window.rt, "ctrl-right");
    window.until_summary("“needle”");
    wait_until(&mut window.rt, "what was selected", |s| {
        s.tool_windows.selected_element(FIND_WINDOW) == chosen
    });
    window.hand_over("again");
    assert_eq!(window.tabs(), [1, -2], "the same search");

    let [tabs, all] = [TABS, ALL_TABS].map(|key| window.rect(key));
    assert!(all[0] >= tabs[0] + tabs[2], "{tabs:?} {all:?}");
    window.click(ALL_TABS);
    window.choose("tab-1");
    window.until_summary("“needle”");
}

/// N6: the cross, the keys and the menu close tabs; a pinned one stays when the others go and does not take a new
/// search; the tool window goes with the last tab.
#[test]
fn n6_the_tabs_close_and_a_pinned_one_stays() {
    let mut window = window();
    for query in ["needle", "again", "menu", "line1"] {
        window.hand_over(query);
    }
    window.click(&close_key(4));
    assert_eq!(window.tabs(), [1, 2, -3]);
    window.click(&tab_key(1));
    window.execute(PIN_TAB, Vec::new());
    window.until_says(&tab_key(1), "pinned");
    window.hand_over("needle");
    assert_eq!(
        window.tabs(),
        [1, 2, 3, -5],
        "a pinned tab keeps its places"
    );
    window.secondary_click(&tab_key(2));
    window.choose("close-others");
    assert_eq!(window.tabs(), [1, -2]);
    window.secondary_click(&tab_key(1));
    window.choose("pin");
    window.click(&tab_key(1));
    window.until_summary("“needle”");
    press_keys(&mut window.rt, "ctrl-shift-f4");
    window.until_summary("“again”");
    assert_eq!(window.tabs(), [-2]);
    assert!(window.rt.find(ALL_TABS).is_none(), "one tab");
    press_keys(&mut window.rt, "ctrl-shift-f4");
    settle(&mut window.rt, 3);
    assert!(!window.rt.state.shell.places.is_shown(FIND_WINDOW));
}

/// N6: Rerun looks for the same with what changed since, in the same tab; the settings are Find in Files with the text
/// of the search.
#[test]
fn n6_rerun_and_the_settings_of_a_search_in_files() {
    let mut window = window();
    window.hand_over("again");
    let before = window.rows(FIND_WINDOW);
    assert_eq!(before.len(), 3, "{before:?}");
    open_file(&mut window.rt, "docs/guide.md");
    webcyclone_ui::testing::select(&mut window.rt, 0..0);
    webcyclone_ui::testing::type_text(&mut window.rt, "again\n");
    window.until_summary("outdated");
    window.click(&tab_key(1));
    press_keys(&mut window.rt, "cmd-r");
    window.until_summary("2 matches of “again” in 1 file");
    window.until_rows("four rows", |shown| shown.len() == 4);
    assert_eq!(window.tabs(), [-1]);

    window.open();
    window.write("another");
    window.press("escape");
    window.click(&tab_key(1));
    window.execute(SETTINGS, Vec::new());
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    window.ended();
    assert_eq!(window.dialog().query.text, "again");
    assert_eq!(window.lines().len(), 2);
}

/// N6: the next place of the last search opens from the editor, also with the tool window hidden; at the ends of the
/// list nothing happens.
#[test]
fn n6_the_next_place_opens_from_the_editor() {
    let mut window = window();
    window.hand_over("needle");
    press_keys(&mut window.rt, "enter");
    let mut places: Vec<_> = NEEDLES
        .iter()
        .map(|line| {
            let place = line.split_once(' ').unwrap().0;
            let (path, number) = place.split_once(':').unwrap();
            (path.to_owned(), number.parse::<usize>().unwrap() - 1)
        })
        .collect();
    places.sort_by(|a, b| a.0.cmp(&b.0));
    let until = |window: &mut Window, at: &(String, usize)| {
        wait_until(&mut window.rt, &format!("{at:?}"), |s| {
            let tab = s.editor.front();
            tab.is_some_and(|tab| (&tab.name, tab.caret_line) == (&at.0, at.1))
        });
        settle(&mut window.rt, 2);
    };
    until(&mut window, &places[0]);
    press_keys(&mut window.rt, "alt-cmd-down");
    until(&mut window, &places[1]);
    window.execute(webcyclone_ui::plugin::HIDE_ALL_TOOL_WINDOWS, Vec::new());
    // Two at once: the second one goes on from the first.
    window.rt.update(|s, tx| {
        for _ in 0..2 {
            run(s, NEXT_OCCURRENCE, tx).unwrap().unwrap();
        }
    });
    until(&mut window, &places[3]);
    for at in &places[4..] {
        press_keys(&mut window.rt, "alt-cmd-down");
        until(&mut window, at);
    }
    // At once: a command that comes by a thread of the core might be late and go on from a place on the way back.
    window
        .rt
        .update(|s, tx| run(s, NEXT_OCCURRENCE, tx).unwrap().unwrap());
    settle(&mut window.rt, 10);
    assert_eq!(window.place().as_ref(), places.last(), "the end");
    for at in places.iter().rev().skip(1) {
        press_keys(&mut window.rt, "alt-cmd-up");
        until(&mut window, at);
    }
}

//! N10: what is selected is the query at once; the queries, the masks and the directories of before are in a list under
//! their fields.

use webcyclone_ui::{
    editor::find::history::{LIST, row_key},
    find_in_files::{DIRECTORIES, IN_DIRECTORY, MASK_ON, MASKS, QUERIES, QUERY},
    testing::{open_file, press_keys, select, settle},
};

use super::{NEEDLES, Window, searching, window};

impl Window {
    /// The texts of the open list; none when it is closed.
    fn list(&self) -> Vec<String> {
        let rows = (0..30).map_while(|at| self.says(&row_key(at)));
        match self.rt.find(LIST) {
            Some(_) => rows.collect(),
            None => Vec::new(),
        }
    }

    /// Looks for a text and closes the window.
    fn use_query(&mut self, query: &str) {
        self.open();
        self.write(query);
        self.press("escape");
    }

    fn query(&self) -> &str {
        &self.dialog().query.text
    }
}

/// N10: the selected text of the editor is looked for at once, as it is also with the expressions on; a selection of
/// several lines and no selection leave the last query, which is selected.
#[test]
fn n10_the_selected_text_is_the_query_at_once() {
    let mut window = window();
    open_file(&mut window.rt, "docs/guide.md");
    let text = window.rt.state.editor.front().unwrap().edit.text.clone();
    let at = text.find("NEEDLE").unwrap();
    select(&mut window.rt, at..at + 6);
    window.open();
    assert_eq!(window.query(), "NEEDLE");
    assert_eq!(window.lines(), NEEDLES);
    window.press("escape");

    select(&mut window.rt, 0..text.len());
    window.open();
    assert_eq!(window.query(), "NEEDLE", "several lines");
    window.write("again");
    assert_eq!(window.query(), "again", "the last query was selected");
    // Open already: the selection of the editor is not looked at.
    press_keys(&mut window.rt, "cmd-shift-f");
    assert_eq!(window.query(), "again");
    window.press("alt-x escape");

    let at = text.find("guide.").unwrap();
    select(&mut window.rt, at..at + 6);
    window.open();
    assert_eq!(window.query(), "guide\\.");
    assert_eq!(window.lines(), NEEDLES[..1]);
}

/// N10: Alt+Down opens the queries of before, the last one first, with the ones of the search in the file; Enter takes
/// one and it is looked for; Escape closes the list only; the button does the same.
#[test]
fn n10_the_queries_of_before_are_in_a_list() {
    let mut window = window();
    window.open();
    window.press("alt-down");
    assert!(window.list().is_empty(), "nothing was looked for yet");
    window.press("escape");
    open_file(&mut window.rt, "docs/guide.md");
    press_keys(&mut window.rt, "cmd-f");
    window.rt.paste("in the file".to_owned());
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "escape");
    for query in ["needle", "again", "needle"] {
        window.use_query(query);
    }

    window.open();
    window.press("alt-down");
    assert_eq!(window.list(), ["needle", "again", "in the file"]);
    window.press("down enter");
    assert!(window.list().is_empty());
    assert_eq!(window.query(), "again");
    assert_eq!(window.lines(), NEEDLES[1..2]);
    assert_eq!(window.focused().as_deref(), Some(QUERY));

    window.press("alt-down escape");
    assert!(window.list().is_empty());
    assert!(window.dialog().is_open, "the window stays");
    window.click(QUERIES);
    settle(&mut window.rt, 2);
    window.click(&row_key(2));
    assert_eq!(window.query(), "in the file");
    window.click(QUERIES);
    window.click(QUERIES);
    assert!(window.list().is_empty(), "the second press closes it");
}

/// N10: the masks and the directories have their lists; a mask of the list is used, though its box was not checked.
#[test]
fn n10_the_masks_and_the_directories_of_before_are_in_lists() {
    let mut window = searching("needle");
    window.click(MASK_ON);
    window.write("*.ts, !long.ts");
    assert_eq!(window.lines(), NEEDLES[4..]);
    window.click(IN_DIRECTORY);
    window.write("src");
    window.press("escape");

    window.open();
    window.click(MASK_ON);
    assert!(!window.dialog().mask_on);
    window.click(MASKS);
    assert_eq!(window.list(), ["*.ts, !long.ts"]);
    window.press("enter");
    assert!(window.dialog().mask_on);
    assert_eq!(window.lines(), NEEDLES[4..]);
    window.click(DIRECTORIES);
    assert_eq!(window.list(), ["src"]);
}

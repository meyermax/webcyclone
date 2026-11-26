//! The functions of the editor (step 4) in the splits of the shell (step 10): the menu of the right button
//! and the find panel work in every split, the actions of the editor work on the editor of the split with
//! the focus, the status bar counts the carets of the column mode (ED-2, ED-3, PL-5, UI-3, UI-4, UI-7).

use gpui_kit::{
    MouseButton, Pixels, Point, SharedString, TestAppContext,
    test::{TestEventExt as _, TestWindowExt as _},
};
use webcyclone_ui::{NEXT_SPLIT, SPLIT_AND_MOVE_RIGHT, status_bar::CARET_ID};

use crate::support::{Profile, Running};

const LEFT: &str = "src/left.ts";
const RIGHT: &str = "src/right.ts";

/// `[left.ts*] | [right.ts*!]`: a document in each split, the right one current.
fn two_splits(cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    for (file, text) in [
        (LEFT, "let цена = 1;\nf(цена);\n"),
        (RIGHT, "let b = 🚀;\nb;\n"),
    ] {
        std::fs::write(profile.project().join(file), text).unwrap();
    }
    let running = profile.start(cx);
    running.open_file(LEFT);
    running.open_file(RIGHT);
    running.execute(SPLIT_AND_MOVE_RIGHT, Vec::new());
    assert_eq!(running.layout(), "[src/left.ts*] | [src/right.ts*!]");
    running
}

impl Running {
    fn text_of(&self, path: &str) -> String {
        let tab = self.tab(path).unwrap();
        self.update(|_, cx| tab.read(cx).editor().read(cx).text().to_string())
    }

    /// Where a part of the text of a document is drawn.
    fn place_in(&self, path: &str, range: std::ops::Range<usize>) -> Point<Pixels> {
        let tab = self.tab(path).unwrap();
        self.update(|window, cx| {
            window.render_frame(cx);
            let editor = tab.read(cx).editor().read(cx);
            editor.range_to_bounds(&range).expect("laid out").center()
        })
    }

    fn right_click(&self, at: Point<Pixels>) {
        self.update(|window, cx| {
            window.pointer_down(at, MouseButton::Right, cx);
            window.pointer_up(at, MouseButton::Right, cx);
        });
        self.settle();
    }

    fn menu_of(&self, path: &str) -> Option<Vec<String>> {
        let tab = self.tab(path).unwrap();
        let menu = self.update(|_, cx| tab.read(cx).state(cx).menu);
        menu.map(|items| items.into_iter().map(|(title, _)| title).collect())
    }

    fn find_of(&self, path: &str) -> Option<webcyclone_editor::FindState> {
        let tab = self.tab(path).unwrap();
        self.update(|_, cx| tab.read(cx).state(cx).find)
    }

    fn label_of(&self, id: &'static str) -> Option<String> {
        self.update(|window, _| {
            let element = window.try_find(SharedString::from(id))?;
            element.label().map(str::to_owned)
        })
    }
}

#[gpui_kit::test]
fn pl5_the_menu_and_the_find_panel_work_in_every_split(cx: &mut TestAppContext) {
    let running = two_splits(cx);
    for (path, other, word) in [(LEFT, RIGHT, "цена"), (RIGHT, LEFT, "b")] {
        // The menu of the split where the button is pressed.
        let text = running.text_of(path);
        let at = text.find(word).unwrap();
        running.right_click(running.place_in(path, at..at + word.len()));
        let menu = running
            .menu_of(path)
            .unwrap_or_else(|| panic!("no menu in {path}"));
        assert!(
            menu.contains(&"Comment with Line Comment".to_owned()),
            "{menu:?}"
        );
        assert_eq!(running.menu_of(other), None, "{path}");
        running.press("escape");
        assert_eq!(running.menu_of(path), None);
        // The find panel of the same split: the menu left the focus in its text.
        running.press("cmd-f");
        running.type_text(word);
        let find = running.find_of(path).expect("the panel of this split");
        assert!(find.is_open, "{path}");
        assert_eq!(find.query.text, word);
        assert!(find.counter.contains('2'), "{path}: {}", find.counter);
        assert!(
            running.find_of(other).is_none_or(|find| !find.is_open),
            "{path}"
        );
        running.press("escape");
    }
}

#[gpui_kit::test]
fn ui3_the_actions_of_the_editor_work_on_the_split_with_the_focus(cx: &mut TestAppContext) {
    let running = two_splits(cx);
    let (left, right) = (running.text_of(LEFT), running.text_of(RIGHT));
    running.press("cmd-d");
    assert_eq!(running.text_of(RIGHT), format!("let b = 🚀;\n{right}"));
    assert_eq!(running.text_of(LEFT), left);
    running.execute(NEXT_SPLIT, Vec::new());
    assert_eq!(running.layout(), "[src/left.ts*!] | [src/right.ts*]");
    running.press("cmd-/");
    assert_eq!(running.text_of(LEFT), format!("// {left}"));
    assert_eq!(running.text_of(RIGHT), format!("let b = 🚀;\n{right}"));
    // From Find Action too: where the user was, the caret went down a line with the comment.
    running.open_palette();
    running.type_text("Toggle Case");
    running.press("enter");
    assert_eq!(
        running.text_of(LEFT),
        format!("// {}", left.replace("f(", "F("))
    );
    assert_eq!(running.text_of(RIGHT), format!("let b = 🚀;\n{right}"));
}

#[gpui_kit::test]
fn ui7_the_status_bar_counts_the_carets_of_the_column_mode(cx: &mut TestAppContext) {
    let running = two_splits(cx);
    assert_eq!(running.label_of(CARET_ID).as_deref(), Some("1:1"));
    running.press("cmd-*");
    running.press("shift-down shift-right shift-right");
    assert_eq!(
        running.label_of(CARET_ID).as_deref(),
        Some("2 carets (4 chars)")
    );
    running.type_text("ж");
    assert_eq!(running.text_of(RIGHT), "жt b = 🚀;\nж\n");
    assert_eq!(running.label_of(CARET_ID).as_deref(), Some("2 carets"));
}

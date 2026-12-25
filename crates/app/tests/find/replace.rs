//! N11: Replace in Files changes the files on the disk and the open tabs at once, and one Undo takes all of it back.

use std::fs;

use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    find_in_files::{
        PRESERVE_CASE, REPLACE, REPLACE_ALL, REPLACEMENT, Scope,
        replace::{CONFIRM, DETAIL, QUESTION, UNDO},
    },
    testing::{element_text, open_file, press_keys, settle, wait_until},
};

use super::{NEEDLES, Window, window};

const GUIDE: &str = "docs/guide.md";
const MENU: &str = "src/components/MainMenu.tsx";

impl Window {
    /// ⇧⌘R with what to look for and what takes its place.
    pub(super) fn replacing(&mut self, old: &str, new: &str) {
        press_keys(&mut self.rt, "cmd-shift-r");
        settle(&mut self.rt, 2);
        assert!(self.dialog().is_open && self.dialog().replaces);
        self.write(old);
        self.press("tab cmd-a");
        assert_eq!(self.focused().as_deref(), Some(REPLACEMENT));
        self.write(new);
    }

    pub(super) fn on_disk(&self, path: &str) -> String {
        fs::read_to_string(self.project.root().join(path)).unwrap()
    }

    pub(super) fn change_on_disk(&self, path: &str, text: &str) {
        fs::write(self.project.root().join(path), text).unwrap();
    }

    /// What was asked for is done.
    pub(super) fn done(&mut self) {
        wait_until(&mut self.rt, "the end of the replacement", |s| {
            !s.find_in_files.replacing().is_busy()
        });
        self.ended();
    }

    /// What a screen reader has of an element has `what` in it.
    #[track_caller]
    pub(super) fn reads(&self, key: &str, what: &str) {
        let node = element_text(&self.rt, key).unwrap_or_default();
        assert!(node.contains(what), "{key}: {node:?}");
    }

    pub(super) fn notifications(&self) -> Vec<String> {
        let project = self.rt.state.project.as_ref().unwrap();
        let shown = project.services.notifications.shown("en");
        shown.into_iter().map(|shown| shown.text).collect()
    }

    fn front(&self) -> &str {
        &self.rt.state.editor.front().unwrap().edit.text
    }
}

/// N11: Replace All asks how much it changes; the files on the disk and the open ones change together, and one Undo in a
/// tab takes back all of them. Escape at the question changes nothing.
#[test]
fn n11_replace_all_changes_every_file_and_one_undo_takes_it_back() {
    let mut window = window();
    open_file(&mut window.rt, GUIDE);
    let (guide, menu) = (window.on_disk(GUIDE), window.on_disk(MENU));
    window.replacing("needle", "pin");
    assert_eq!(window.lines(), NEEDLES);
    window.press("alt-shift-enter");
    window.reads(QUESTION, "Replace 5 matches in 4 files?");
    window.reads(DETAIL, "“needle” becomes “pin”.");
    window.press("escape");
    assert!(window.rt.find(QUESTION).is_none());
    assert!(window.dialog().is_open, "only the question is closed");
    assert_eq!(window.on_disk(MENU), menu);

    window.click(REPLACE_ALL);
    window.click(CONFIRM);
    window.done();
    assert!(!window.dialog().is_open);
    assert_eq!(window.on_disk(MENU), menu.replace("needle", "pin"));
    assert_eq!(
        window.front(),
        "# Guide\n\nA pin in the guide.\npin again\n"
    );
    assert_eq!(
        window.on_disk("build/main.js"),
        "needle\n",
        "ignored by git"
    );
    assert_eq!(window.notifications(), ["Replaced 5 matches in 4 files."]);

    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 2);
    assert_eq!(window.front(), guide);
    let root = window.project.root().to_owned();
    wait_until(&mut window.rt, "the files that are not open", move |_| {
        fs::read_to_string(root.join(MENU)).unwrap() == menu
    });
}

/// N11: with every file closed Undo of the notification takes the change back; a file that was changed since keeps it,
/// and the person hears of it.
#[test]
fn n11_undo_without_a_tab() {
    let mut window = window();
    let (guide, menu) = (window.on_disk(GUIDE), window.on_disk(MENU));
    window.replacing("needle", "pin");
    window.press("alt-shift-enter enter");
    window.done();
    assert!(window.on_disk(GUIDE).contains("pin"));
    window.execute(UNDO, Vec::new());
    let root = window.project.root().to_owned();
    let before = (guide.clone(), menu.clone());
    wait_until(&mut window.rt, "the files of before", move |_| {
        let on_disk = |path| fs::read_to_string(root.join(path)).unwrap();
        (on_disk(GUIDE), on_disk(MENU)) == before
    });
    window.done();

    window.replacing("needle", "pin");
    window.press("alt-shift-enter enter");
    window.done();
    window.change_on_disk(GUIDE, "mine\n");
    window.execute(UNDO, Vec::new());
    // The command comes to the window by a thread of the core: what it says is its end.
    wait_until(&mut window.rt, "what is said", |s| {
        webcyclone_ui::shell::cards::lines(&s.shell.messages).contains(GUIDE)
    });
    window.done();
    assert_eq!(window.on_disk(GUIDE), "mine\n");
    assert_eq!(window.on_disk(MENU), menu);
}

/// N11: Replace changes the matches of the chosen line and goes on to the next one; the lines after it in the file are
/// where the text is now.
#[test]
fn n11_replace_goes_on_to_the_next_line() {
    let mut window = window();
    window.replacing("needle", "a pin");
    window.press("alt-enter");
    window.done();
    assert_eq!(
        window.on_disk(GUIDE),
        "# Guide\n\nA a pin in the guide.\nneedle again\n"
    );
    assert_eq!(window.lines(), NEEDLES[1..]);
    assert_eq!(window.dialog().selected(), Some(0));
    assert_eq!(window.status(), "4 matches in 4 files");
    let text = window.dialog().preview().text().unwrap();
    assert!(
        text.contains("A a pin"),
        "the code is the one of now: {text}"
    );
    window.click(REPLACE);
    window.done();
    assert!(window.on_disk(GUIDE).ends_with("a pin again\n"));
    assert_eq!(window.lines(), NEEDLES[2..]);

    // The line changed behind the list: nothing is replaced, and the list is made again.
    window.change_on_disk(MENU, "// one\n// two needle\n");
    window.press("alt-enter");
    window.done();
    assert_eq!(window.on_disk(MENU), "// one\n// two needle\n");
    assert_eq!(window.status(), "The line is another one now");
    assert_eq!(
        window.lines()[0],
        "src/components/MainMenu.tsx:2 // two needle"
    );
    window.press("alt-enter");
    window.done();
    assert_eq!(window.on_disk(MENU), "// one\n// two a pin\n");
}

/// N11: a line that became two moves the ones after it, in the list too.
#[test]
fn n11_a_replacement_of_two_lines_moves_the_others() {
    let mut window = window();
    window.replacing("needle", r"a\npin");
    window.click(webcyclone_ui::find_in_files::REGEX);
    window.click(REPLACE);
    window.done();
    assert_eq!(
        window.on_disk(GUIDE),
        "# Guide\n\nA a\npin in the guide.\nneedle again\n"
    );
    assert_eq!(window.lines()[0], "docs/guide.md:5 needle again");
    window.click(REPLACE);
    window.done();
    assert!(window.on_disk(GUIDE).ends_with("\na\npin again\n"));
}

/// N11: a file that is as it was before the replacement needs no Undo: the others go back without a word about it.
#[test]
fn n11_undo_passes_over_what_is_back_already() {
    let mut window = window();
    let (guide, menu) = (window.on_disk(GUIDE), window.on_disk(MENU));
    window.replacing("needle", "pin");
    window.press("alt-shift-enter enter");
    window.done();
    window.change_on_disk(GUIDE, &guide);
    window.execute(UNDO, Vec::new());
    let root = window.project.root().to_owned();
    wait_until(&mut window.rt, "the other file", move |_| {
        fs::read_to_string(root.join(MENU)).unwrap() == menu
    });
    window.done();
    settle(&mut window.rt, 2);
    assert_eq!(window.on_disk(GUIDE), guide);
    let said = webcyclone_ui::shell::cards::lines(&window.rt.state.shell.messages);
    assert!(!said.contains(GUIDE), "{said}");
}

/// N11: the groups of an expression and the case of what is replaced; a group that is not there says so, and nothing can
/// be replaced by it.
#[test]
fn n11_groups_and_the_case_of_the_match() {
    let mut window = window();
    window.replacing(r"(needle) (\w+)", r"$2 \u$3");
    window.press("alt-x");
    assert_eq!(window.status(), "Malformed replacement string");
    window.press("alt-shift-enter");
    assert!(window.rt.find(QUESTION).is_none());
    window.press("cmd-a");
    window.write(r"$2 \u$1");
    assert_eq!(window.status(), "2 matches in 1 file");
    window.press("alt-shift-enter enter");
    window.done();
    assert_eq!(
        window.on_disk(GUIDE),
        "# Guide\n\nA in NEEDLE the guide.\nagain Needle\n"
    );

    window.replacing("needle", "pin");
    window.press("alt-x");
    window.click(PRESERVE_CASE);
    window.press("alt-shift-enter enter");
    window.done();
    assert_eq!(
        window.on_disk(GUIDE),
        "# Guide\n\nA in PIN the guide.\nagain Pin\n"
    );
}

/// N11: a file with the read-only attribute stays as it is, and the person hears which one.
#[cfg(unix)]
#[test]
fn n11_a_read_only_file_stays() {
    let mut window = window();
    let file = window.project.root().join(GUIDE);
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    let guide = window.on_disk(GUIDE);
    window.replacing("needle", "pin");
    window.press("alt-enter");
    window.done();
    assert_eq!(window.status(), "docs/guide.md is read-only");
    window.press("alt-shift-enter enter");
    window.done();
    assert_eq!(window.on_disk(GUIDE), guide);
    assert!(window.on_disk(MENU).contains("pin"));
    let said = "Replaced 3 matches in 3 files. Read-only, left as they are: docs/guide.md.";
    assert_eq!(window.notifications(), [said]);
}

/// N11, UI-68: Replace in Files… of a directory of the window Project looks in it; ⇧⌘F in the open window takes the field
/// of the replacement away, ⇧⌘R brings it back with its text.
#[test]
fn n11_a_directory_and_the_two_modes_of_the_window() {
    let mut window = window();
    // The window Project knows by its rows what is a directory.
    wait_until(&mut window.rt, "the window Project", |s| {
        s.tool_windows.rows("project-tree.project").len() > 3
    });
    let arguments = vec![Argument::new("element", "docs")];
    window.execute("project-tree.replace-in-directory", arguments);
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    let dialog = window.dialog();
    assert!(dialog.replaces);
    assert_eq!(dialog.scope, Scope::Directory);
    assert_eq!(dialog.directory.text, "docs");
    window.write("needle");
    assert_eq!(window.lines(), NEEDLES[..2]);
    window.press("tab");
    window.write("pin");
    window.press("cmd-shift-f");
    assert!(window.rt.find(REPLACEMENT).is_none());
    assert!(window.rt.find(REPLACE_ALL).is_none());
    window.press("cmd-shift-r");
    assert!(window.rt.find(REPLACEMENT).is_some());
    assert_eq!(window.dialog().replacement.text, "pin");
    // The text that was put is in the list of the search in the file too.
    window.press("alt-shift-enter enter");
    window.done();
    window.replacing("x", "");
    window.press("alt-down down enter");
    assert_eq!(window.dialog().replacement.text, "pin");
}

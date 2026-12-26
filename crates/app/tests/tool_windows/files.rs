//! RS-13, UI-23, UI-13 (docs/decisions/0147, 0174): what the menu of the window Project and its keys do with the files
//! of the project — New…, Cut, Copy, Paste, Rename…, Delete…, Reveal in Finder —, with the tabs and with the tree.
//! Carried over from `crates/app/tests/application/project_menu.rs` of `gpui-final`.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rune::{ClipboardContent, Mods, PhysicalInput, Runtime, clipboard::MemoryClipboard};
use webcyclone_core::{SettingsLayer, api::values::Value, writes};
use webcyclone_ui::{
    State,
    editor::{
        files::question::{DELETE_ID, DETAIL_ID, KEEP_ID, QUESTION_ID},
        refactor::{
            dragged::TARGET_KEY,
            view::{ERROR_ID, REFACTOR_ID, UPDATE_ID, is_asked},
        },
    },
    palettes::Kind,
    testing::{
        TestProject, WAIT, click, element, element_text, focused, open_file, open_the_submenu_of,
        press_keys, settle, shown_in_menu, type_text, wait_until,
    },
    tool_windows::{
        KIND_ID, NEW_IN_PROJECT, action_key, menu_item_key, options_key, row_key, rows_key,
        submenu_key,
    },
};

use webcyclone_view_api::SELECTED;

use super::{TREE, double_click, open, support};

/// A project without saves by themselves, with the tree of `src/a/deep.ts` and `lib/util.ts` expanded, and a clipboard of
/// its own.
struct Window {
    project: TestProject,
    rt: Runtime<State>,
    clipboard: MemoryClipboard,
}

fn window() -> Window {
    window_of(support::project())
}

fn window_of(project: TestProject) -> Window {
    window_with(project, "")
}

/// With more settings of the editor.
fn window_with(project: TestProject, settings: &str) -> Window {
    let project = project
        .settings(&format!("[editor]\nautosave = false\n{settings}"))
        .file("src/a/deep.ts", "let d;\n")
        .file("lib/util.ts", "let u;\n")
        .file("notes.txt", "n\n");
    let mut rt = open(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let mut window = Window {
        project,
        rt,
        clipboard,
    };
    for (directory, child) in [("src", "a"), ("src/a", "deep.ts"), ("lib", "util.ts")] {
        double_click(&mut window.rt, &row_key(TREE, directory));
        window.until_row(child);
    }
    window
}

/// Without the links on the way: the directory of a test has one on macOS.
fn real(paths: &[PathBuf]) -> Vec<PathBuf> {
    let paths = paths.iter();
    let paths = paths.map(|path| path.canonicalize().expect("the file is there"));
    paths.collect()
}

impl Window {
    fn exists(&self, path: &str) -> bool {
        self.project.root().join(path).symlink_metadata().is_ok()
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.project.root().join(path)).unwrap()
    }

    fn until_row(&mut self, name: &str) {
        wait_until(&mut self.rt, &format!("the row {name}"), |s| {
            let rows = s.tool_windows.rows(TREE);
            rows.iter().any(|row| row.trim() == name)
        });
        settle(&mut self.rt, 1);
    }

    /// The row of a path, when another one with the same name may be there.
    fn until_row_of(&mut self, path: &str) {
        let key = row_key(TREE, path);
        self.until(&format!("the row of {path}"), |window| {
            window.rt.find(&key).is_some()
        });
    }

    /// The core did it: the tree has the row and selected it.
    fn until_selected(&mut self, path: &str) {
        wait_until(&mut self.rt, &format!("{path} is selected"), |s| {
            s.tool_windows.selected_element(TREE).as_deref() == Some(path)
        });
        settle(&mut self.rt, 1);
    }

    fn select(&mut self, path: &str) {
        click(&mut self.rt, &row_key(TREE, path));
        self.until_selected(path);
    }

    /// A press on a row with a modifier held (U10).
    fn press_with(&mut self, mods: Mods, path: &str) {
        self.rt.physical_input(PhysicalInput::Modifiers(mods));
        click(&mut self.rt, &row_key(TREE, path));
        self.rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        settle(&mut self.rt, 1);
    }

    /// The pointer takes a row and goes to a place of the window in steps, without letting it go.
    fn take_to(&mut self, path: &str, (to_x, to_y): (f32, f32)) {
        let (x, y) = self.rt.find(&row_key(TREE, path)).expect("the row");
        self.rt.pointer_down(x, y);
        for step in 1..=4 {
            let part = step as f32 / 4.;
            let (x, y) = (x + (to_x - x) * part, y + (to_y - y) * part);
            self.rt.pointer_move(x, y);
            settle(&mut self.rt, 1);
        }
    }

    /// Drags a row onto another one; whether a directory was marked as the one that takes it.
    fn drag(&mut self, from: &str, to: &str) -> bool {
        let to = self.rt.find(&row_key(TREE, to)).expect("the row");
        self.take_to(from, to);
        let is_marked = self.rt.find(TARGET_KEY).is_some();
        self.rt.pointer_up(to.0, to.1);
        settle(&mut self.rt, 30);
        is_marked
    }

    fn chosen(&self) -> Vec<String> {
        self.rt.state.tool_windows.several_selected(TREE)
    }

    /// The right button on a row, and the lines of the menu.
    fn menu_of(&mut self, path: &str) -> Vec<String> {
        let (x, y) = self.rt.find(&row_key(TREE, path)).expect("the row");
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        settle(&mut self.rt, 2);
        let lines = self.rt.state.tool_windows.menu(TREE);
        shown_in_menu(&lines.expect("the menu is open"))
    }

    /// An item of the menu of a row.
    fn choose(&mut self, path: &str, item: &str) {
        self.menu_of(path);
        let lines = self.rt.state.tool_windows.menu(TREE).unwrap_or_default();
        open_the_submenu_of(&mut self.rt, &lines, item, |name| submenu_key(TREE, name));
        click(&mut self.rt, &menu_item_key(TREE, item));
        settle(&mut self.rt, 1);
    }

    /// An item of the menu "⋮" of the title (U7).
    fn turn(&mut self, item: &str) {
        click(&mut self.rt, &options_key(TREE));
        settle(&mut self.rt, 2);
        let lines = self.rt.state.tool_windows.menu(TREE).unwrap_or_default();
        open_the_submenu_of(&mut self.rt, &lines, item, |name| submenu_key(TREE, name));
        click(&mut self.rt, &menu_item_key(TREE, item));
        settle(&mut self.rt, 1);
    }

    /// The names of the rows from the top down, below the one of the project.
    fn until_rows(&mut self, expected: &[&str]) {
        wait_until(&mut self.rt, "the rows are in the order", |s| {
            let rows = s.tool_windows.rows(TREE);
            let names = rows.iter().skip(1).map(|row| row.trim());
            names.eq(expected.iter().copied())
        });
    }

    /// The field that asks for a name: its text and why it asks again.
    fn asked(&mut self) -> (String, Option<String>) {
        wait_until(&mut self.rt, "the field of a name", |s| {
            let open = s.palettes.open.as_ref();
            open.is_some_and(|palette| palette.kind == Kind::Prompt)
        });
        settle(&mut self.rt, 1);
        let palette = self.rt.state.palettes.open.as_ref().unwrap();
        (palette.query.text.clone(), palette.note.clone())
    }

    /// Types a name in the field in place of what it has, and presses Enter.
    fn answer(&mut self, name: &str) {
        self.asked();
        press_keys(&mut self.rt, "cmd-a");
        type_text(&mut self.rt, name);
        press_keys(&mut self.rt, "enter");
    }

    /// The dialogs Rename and Move (N17): types in the field in place of what it has, and presses Enter.
    fn answer_the_dialog(&mut self, typed: &str) {
        wait_until(&mut self.rt, "the dialog", is_asked);
        // The card springs in.
        settle(&mut self.rt, 30);
        press_keys(&mut self.rt, "cmd-a");
        type_text(&mut self.rt, typed);
        press_keys(&mut self.rt, "enter");
    }

    fn until_read(&mut self, path: &str, expected: &str) {
        let file = self.project.root().join(path);
        wait_until(&mut self.rt, &format!("{path} on the disk"), |_| {
            std::fs::read_to_string(&file).is_ok_and(|text| text == expected)
        });
    }

    /// The file comes to the front and gets the focus, which the window Project may have.
    fn focus_editor(&mut self, path: &str) {
        open_file(&mut self.rt, path);
        let deadline = Instant::now() + WAIT;
        loop {
            let front = self.rt.state.editor.front().map(|tab| tab.name.clone());
            let focus = focused(&mut self.rt);
            if front.as_deref() == Some(path) && focus.as_deref() == Some("input") {
                break;
            }
            let now = Instant::now();
            assert!(now < deadline, "{front:?} with the focus in {focus:?}");
            settle(&mut self.rt, 1);
        }
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !is_so(self) {
            assert!(Instant::now() < deadline, "waited in vain: {what}");
            settle(&mut self.rt, 1);
        }
    }

    /// A setting of the person.
    fn set(&mut self, key: &str, value: Value) {
        let project = self.rt.state.project.as_ref().expect("the project");
        let set = project.settings.set(SettingsLayer::User, key, value);
        set.expect("the setting is known").detach();
    }

    fn text_of(&self, path: &str) -> String {
        let tab = self.rt.state.editor.named(path);
        let tab = tab.unwrap_or_else(|| panic!("no tab of {path}"));
        tab.edit.text.clone()
    }

    fn until_gone(&mut self, path: &str) {
        let file = self.project.root().join(path);
        wait_until(&mut self.rt, &format!("{path} is gone"), |_| !file.exists());
    }

    /// The keys of Undo until they did it: the window hears of what was done with the files after the disk has it.
    fn undo_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(self) {
            assert!(Instant::now() < deadline, "waited in vain: {what}");
            press_keys(&mut self.rt, "cmd-z");
            // One more press would take back the step before it.
            let pressed = Instant::now();
            while !done(self) && pressed.elapsed() < Duration::from_secs(1) {
                settle(&mut self.rt, 1);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// What the applications of the system were asked to open so far.
    fn until_opened_outside(&mut self, expected: &[std::path::PathBuf]) {
        let deadline = Instant::now() + WAIT;
        while self.project.opened_outside() != expected {
            let opened = self.project.opened_outside();
            assert!(Instant::now() < deadline, "{opened:?}, not {expected:?}");
            settle(&mut self.rt, 1);
        }
    }

    fn cards(&self) -> Vec<String> {
        let cards = self.rt.state.shell.cards.commands.iter();
        cards.map(|card| card.text.clone()).collect()
    }

    fn until_card(&mut self, said: &str) {
        wait_until(&mut self.rt, &format!("a card says {said:?}"), |s| {
            let cards = &s.shell.cards.commands;
            cards.iter().any(|card| card.text.contains(said))
        });
        assert_eq!(self.cards().len(), 1, "one card: {:?}", self.cards());
    }

    /// A notification, which is not the card of a command that failed.
    fn until_told(&mut self, said: &str) {
        wait_until(&mut self.rt, &format!("{said:?} is told"), |s| {
            let told = &s.shell.cards.notifications;
            told.iter().any(|told| told.text.contains(said))
        });
        assert_eq!(self.cards(), [""; 0]);
    }

    /// The question of Delete, when it is open: its title and its text.
    fn question(&self) -> Option<(String, String)> {
        let text = |key| {
            let node = webcyclone_ui::testing::element_text(&self.rt, key)?;
            let node: serde_json::Value = serde_json::from_str(&node).unwrap();
            let name = node["name"].as_str().or(node["value"].as_str());
            Some(name.unwrap_or_default().to_owned())
        };
        Some((text(QUESTION_ID)?, text(DETAIL_ID)?))
    }

    fn until_question(&mut self) -> (String, String) {
        wait_until(&mut self.rt, "the question of Delete", |s| {
            webcyclone_ui::editor::files::question::is_asked(s)
        });
        // The card springs in.
        settle(&mut self.rt, 30);
        self.question().expect("the question is drawn")
    }
}

/// UI-23: the menu of a file, of a directory and of the root: every item there does something.
#[test]
fn rs13_ui23_the_menu_shows_only_what_works() {
    let mut window = window();
    let of_a_file = [
        "New ▸ File or Directory…, Directory…, —, TypeScript File…, TSX File…, JavaScript File…, HTML File…, CSS File…, \
         JSON File…, —, package.json File, EditorConfig File, —, File from Template…",
        "—",
        "Cut File",
        "Copy File",
        "Copy Path/Reference ▸ Copy Path, Copy Path From Project Root, Copy GitLab or GitHub Link",
        "Paste File",
        "—",
        "Find Usages",
        "Find in Files…",
        "Replace in Files…",
        "Import Hierarchy",
        "—",
        "Refactor ▸ Rename File…, Move…, Copy File To…, —, Safe Delete…",
        "—",
        "Reformat Code",
        "Optimize Imports",
        "Reformat with Prettier",
        "—",
        "Delete…",
        "—",
        "Open in Right Split",
        #[cfg(feature = "builtin-terminal")]
        "Open In ▸ Reveal in Finder, Associated Application, Terminal, File Path…, GitHub or GitLab",
        #[cfg(not(feature = "builtin-terminal"))]
        "Open In ▸ Reveal in Finder, Associated Application, File Path…, GitHub or GitLab",
        "—",
        "Local History ▸ Show History, Put Label…",
    ];
    // There is no Git ▸: the project has no repository (G4). Files are compared without one.
    let of_others = [
        "—",
        "Compare Files",
        "Compare File with Editor",
        "—",
        "Toggle Bookmark",
    ];
    let shown = window.menu_of("notes.txt");
    assert_eq!(shown[..of_a_file.len()], of_a_file);
    assert_eq!(shown[of_a_file.len()..], of_others);
}

/// U38: the right button on a step of the navigation bar has the menu of its row in the tree, and an item of it is about
/// the step.
#[test]
fn u38_a_step_of_the_navigation_bar_has_the_menu_of_its_row() {
    use webcyclone_ui::navigation_bar::{MENU, SUBMENU, item_key, step_key};
    let mut window = window();
    let of_a_directory = window.menu_of("src/a");
    press_keys(&mut window.rt, "escape");
    open_file(&mut window.rt, "src/a/deep.ts");
    let (x, y) = window.rt.find(&step_key(2)).expect("the step of src/a");
    window.rt.secondary_down(x, y);
    window.rt.secondary_up(x, y);
    settle(&mut window.rt, 2);
    let lines = window.rt.state.navigation_bar.menu();
    let lines = lines.expect("the menu is open").to_vec();
    assert_eq!(shown_in_menu(&lines), of_a_directory);
    assert!(window.rt.find(MENU).is_some());

    let item = "project-tree.reveal-in-finder";
    open_the_submenu_of(&mut window.rt, &lines, item, |name| {
        format!("{MENU}-theme-{name}")
    });
    // One item is no submenu: without the terminal there is only this one.
    assert_eq!(
        window.rt.find(SUBMENU).is_some(),
        cfg!(feature = "builtin-terminal")
    );
    click(&mut window.rt, &item_key(item));
    let shown = window.project.root().join("src/a");
    let project = &window.project;
    wait_until(&mut window.rt, "it is shown", |_| {
        project.revealed().last() == Some(&shown)
    });
    assert!(window.rt.state.navigation_bar.menu().is_none());
}

/// N52: the menu of a directory opens the window that asks which of its files are formatted; its key does the same, on the
/// row of the project for all of it.
#[test]
fn n52_the_menu_formats_the_files_of_a_directory() {
    let mut window = window();
    let shown = |window: &mut Window, title: &str| {
        let deadline = Instant::now() + WAIT;
        while window.rt.find("reformat-files").is_none() {
            assert!(Instant::now() < deadline, "{title}");
            settle(&mut window.rt, 1);
        }
        let card = webcyclone_ui::testing::element(&window.rt, "reformat-files");
        assert_eq!(
            card.label.map(|label| label.to_string()).as_deref(),
            Some(title)
        );
        settle(&mut window.rt, 30);
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 30);
        assert!(window.rt.find("reformat-files").is_none());
    };
    window.choose("lib", "project-tree.reformat-code");
    shown(&mut window, "Reformat Code: lib");
    window.choose("lib", "project-tree.optimize-imports");
    shown(&mut window, "Optimize Imports: lib");
    window.select("src/a");
    press_keys(&mut window.rt, "alt-cmd-l");
    shown(&mut window, "Reformat Code: src/a");
    window.select("src/a");
    press_keys(&mut window.rt, "alt-shift-cmd-p");
    shown(&mut window, "Reformat with Prettier: src/a");
}

/// N50: the keys of Find Usages, Copy File To… and Safe Delete are about the selected row; the search of the build finds
/// who names it.
#[test]
fn n50_the_keys_of_the_tree_ask_about_the_row() {
    let main = "import '../lib/util';\n";
    let mut window = window_of(support::project().file("src/main.ts", main));
    window.select("lib/util.ts");
    press_keys(&mut window.rt, "alt-f7");
    wait_until(&mut window.rt, "who imports the file", |s| {
        let rows = s.tool_windows.rows("editor.find-results");
        rows.iter().any(|row| row.contains("import '../lib/util';"))
    });
    for (keys, title) in [("f5", "Copy"), ("cmd-delete", "Safe Delete")] {
        window.select("lib/util.ts");
        press_keys(&mut window.rt, keys);
        let deadline = Instant::now() + WAIT;
        while window.rt.find("refactor-form").is_none() {
            assert!(Instant::now() < deadline, "{title}");
            settle(&mut window.rt, 1);
        }
        let card = webcyclone_ui::testing::element(&window.rt, "refactor-form");
        let label = card.label.map(|label| label.to_string());
        assert_eq!(label.as_deref(), Some(title));
        settle(&mut window.rt, 30);
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 30);
        assert!(window.rt.find("refactor-form").is_none(), "{title}");
    }
    assert!(window.exists("lib/util.ts"));
}

/// E26, UI-23: Open in Right Split, and Shift+Enter on the row, open the file in the split at the right of the one the
/// person works in, which is made when there is none; a directory has the item, but it does nothing there.
#[test]
fn e26_ui23_open_in_right_split_opens_the_file_at_the_right() {
    let mut window = window();
    open_file(&mut window.rt, "notes.txt");
    window.choose("src/a/deep.ts", "project-tree.open-in-right-split");
    let shown = |s: &State| s.editor.groups_shown();
    wait_until(&mut window.rt, "a split at the right", |s| {
        shown(s) == "[notes.txt*] | [src/a/deep.ts*!]"
    });
    window.select("lib/util.ts");
    press_keys(&mut window.rt, "shift-enter");
    // The one at the right has nothing at its right.
    wait_until(&mut window.rt, "another split", |s| {
        shown(s) == "[notes.txt*] | ([src/a/deep.ts*] | [lib/util.ts*!])"
    });
    let of_a_directory = window.menu_of("lib");
    assert!(of_a_directory.contains(&"Open in Right Split (off)".to_owned()));
}

/// UI-13: New… makes a file with the directories above it, opens it and selects its row; a name with `/` at the end is a
/// directory. A name that is taken asks again.
#[test]
fn rs13_ui13_new_makes_a_file_or_a_directory() {
    let mut window = window();
    window.choose("lib", "project-tree.new");
    window.answer("new/one.ts");
    window.until_selected("lib/new/one.ts");
    assert_eq!(window.read("lib/new/one.ts"), "");
    window.until("its tab", |window| {
        let front = window.rt.state.editor.front();
        front.is_some_and(|tab| tab.name == "lib/new/one.ts")
    });

    window.choose("lib", "project-tree.new");
    window.answer("empty/");
    window.until_selected("lib/empty");
    assert!(window.project.root().join("lib/empty").is_dir());

    window.choose("lib", "project-tree.new");
    window.answer("util.ts");
    wait_until(&mut window.rt, "why the name is not taken", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|palette| palette.note.is_some())
    });
    assert_eq!(window.read("lib/util.ts"), "let u;\n");
    assert_eq!(window.cards(), [""; 0]);
}

/// U9: the keys open the kinds of files over the selected row; typing goes to one of them, Enter asks for its name, and the
/// file gets the extension of its kind. The button "+" opens the same list.
#[test]
fn u9_new_makes_a_file_of_a_kind() {
    let mut window = window();
    window.select("lib");
    press_keys(&mut window.rt, "cmd-n");
    let is_open = |s: &State| s.tool_windows.menu(TREE).is_some();
    wait_until(&mut window.rt, "the list of the kinds", is_open);
    settle(&mut window.rt, 2);
    let lines = window.rt.state.tool_windows.menu(TREE);
    let shown = shown_in_menu(&lines.unwrap_or_default());
    assert_eq!(shown[..2], ["File or Directory…", "Directory…"]);
    assert_eq!(
        shown[shown.len() - 3..],
        ["EditorConfig File", "—", "File from Template…"]
    );
    let highlighted = |window: &Window, kind: &str| {
        let item = menu_item_key(TREE, &format!("project-tree.{kind}"));
        element(&window.rt, &item).test_id.as_deref() == Some(SELECTED)
    };
    assert!(highlighted(&window, "new"));
    type_text(&mut window.rt, "cs");
    settle(&mut window.rt, 1);
    assert!(highlighted(&window, "new-stylesheet"), "what was typed");
    assert!(!highlighted(&window, "new"));
    press_keys(&mut window.rt, "enter");
    window.answer("themes/dark");
    window.until_selected("lib/themes/dark.css");
    assert_eq!(window.read("lib/themes/dark.css"), "");

    click(&mut window.rt, &action_key(TREE, NEW_IN_PROJECT));
    wait_until(&mut window.rt, "the list of the button", is_open);
    settle(&mut window.rt, 2);
    click(
        &mut window.rt,
        &menu_item_key(TREE, "project-tree.new-stylesheet"),
    );
    // The directory of the selected file, which has a file of this name with the extension of the kind.
    window.answer("dark");
    wait_until(&mut window.rt, "the field says why", |s| {
        let open = s.palettes.open.as_ref();
        let note = open.and_then(|palette| palette.note.as_deref());
        note == Some("The project has a file or a directory with this name")
    });
    window.answer("dark.scss");
    window.until_selected("lib/themes/dark.scss");
    assert_eq!(window.cards(), [""; 0]);
}

/// U9: a file with a name of its own is made at once with its text; one that is there is opened and stays as it is.
#[test]
fn u9_package_json_is_made_at_once_and_not_written_over() {
    let mut window = window();
    window.choose("lib", "project-tree.new-package-json");
    window.until_selected("lib/package.json");
    let made = window.read("lib/package.json");
    assert!(made.contains("\"name\": \"lib\""), "{made}");
    std::fs::write(window.project.root().join("lib/package.json"), "{}\n").expect("written");
    window.select("lib/util.ts");
    window.choose("lib/util.ts", "project-tree.new-package-json");
    window.until_selected("lib/package.json");
    assert_eq!(window.read("lib/package.json"), "{}\n");
    assert_eq!(window.cards(), [""; 0]);

    window.choose("lib", "project-tree.new-html");
    window.answer("page");
    window.until_selected("lib/page.html");
    let page = window.read("lib/page.html");
    assert!(page.contains("<title>page</title>"), "{page}");
}

/// UI-23: Copy and Paste on a directory copies the file into it and selects the copy. A copy in its own directory asks for
/// another name and makes nothing until it has one.
#[test]
fn rs13_ui23_copy_and_paste_copies_and_asks_for_a_name_that_is_taken() {
    let mut window = window();
    window.choose("src/a/deep.ts", "project-tree.copy");
    let clipboard = window.clipboard.clone();
    wait_until(&mut window.rt, "the path on the clipboard", |_| {
        clipboard
            .text()
            .is_some_and(|text| text.ends_with("/src/a/deep.ts"))
    });
    window.choose("lib", "project-tree.paste");
    window.until_selected("lib/deep.ts");
    assert_eq!(window.read("lib/deep.ts"), "let d;\n");
    assert!(window.exists("src/a/deep.ts"), "and still there");

    window.select("lib/util.ts");
    press_keys(&mut window.rt, "cmd-c");
    wait_until(&mut window.rt, "the path on the clipboard", |_| {
        clipboard
            .text()
            .is_some_and(|text| text.ends_with("/lib/util.ts"))
    });
    press_keys(&mut window.rt, "cmd-v");
    let (typed, error) = window.asked();
    assert_eq!(typed, "util.ts");
    assert!(error.is_some_and(|error| error.contains("choose another one")));
    window.answer("util2.ts");
    window.until_selected("lib/util2.ts");
    assert_eq!(window.read("lib/util2.ts"), "let u;\n");
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: Cut and Paste moves the file; its tab follows it with the changes that are not saved, which stay unsaved.
#[test]
fn rs13_ui23_cut_and_paste_moves_the_file_with_its_tab() {
    let mut window = window();
    open_file(&mut window.rt, "src/a/deep.ts");
    type_text(&mut window.rt, "/");
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "cmd-x");
    wait_until(&mut window.rt, "the row is muted", |s| {
        s.tool_windows.cut() == Some("src/a/deep.ts")
    });
    window.select("lib");
    press_keys(&mut window.rt, "cmd-v");
    window.until_selected("lib/deep.ts");
    assert!(!window.exists("src/a/deep.ts"), "moved");
    assert_eq!(window.read("lib/deep.ts"), "let d;\n", "nothing is saved");
    assert_eq!(window.text_of("lib/deep.ts"), "/let d;\n");
    let editor = &window.rt.state.editor;
    assert!(editor.named("src/a/deep.ts").is_none());
    assert!(editor.named("lib/deep.ts").unwrap().is_modified());
    assert_eq!(window.rt.state.tool_windows.cut(), None);
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: Rename… asks with the name of the row; the tab of the file stays with its changes and its history of undo, a
/// save writes the new file. A name that is taken keeps the field, and nothing is written over.
#[test]
fn rs13_ui23_rename_keeps_the_tab_its_changes_and_its_undo() {
    let mut window = window();
    open_file(&mut window.rt, "src/a/deep.ts");
    type_text(&mut window.rt, "/");
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "shift-f6");
    window.answer_the_dialog("deeper.ts");
    window.until_selected("src/a/deeper.ts");
    assert!(!window.exists("src/a/deep.ts"));
    assert_eq!(window.text_of("src/a/deeper.ts"), "/let d;\n");
    // The tab is still in front: the next key is typed in it.
    window.focus_editor("src/a/deeper.ts");
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 1);
    assert_eq!(window.text_of("src/a/deeper.ts"), "let d;\n");
    type_text(&mut window.rt, "!");
    press_keys(&mut window.rt, "cmd-s");
    let file = window.project.root().join("src/a/deeper.ts");
    wait_until(&mut window.rt, "the new file has the text", |_| {
        std::fs::read_to_string(&file).unwrap().contains('!')
    });
    assert!(!window.exists("src/a/deep.ts"), "not written again");

    std::fs::write(window.project.root().join("src/a/taken.ts"), "t\n").unwrap();
    window.select("src/a/deeper.ts");
    press_keys(&mut window.rt, "shift-f6");
    window.answer_the_dialog("taken.ts");
    let deadline = Instant::now() + WAIT;
    while element_text(&window.rt, ERROR_ID).is_none() {
        assert!(Instant::now() < deadline, "why the name is not taken");
        settle(&mut window.rt, 1);
    }
    assert_eq!(window.read("src/a/taken.ts"), "t\n");
    assert!(window.exists("src/a/deeper.ts"));
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: a directory that is renamed keeps the tabs of its files open under their new names.
#[test]
fn rs13_ui23_rename_of_a_directory_keeps_the_tabs_of_its_files() {
    let mut window = window();
    open_file(&mut window.rt, "src/a/deep.ts");
    window.choose("src/a", "project-tree.rename");
    window.answer_the_dialog("b");
    window.until_selected("src/b");
    assert_eq!(window.read("src/b/deep.ts"), "let d;\n");
    assert_eq!(window.text_of("src/b/deep.ts"), "let d;\n");
    let tabs = &window.rt.state.editor.tabs;
    assert_eq!(tabs.len(), 1);
    assert!(!tabs[0].is_modified());
}

/// NV-138, UI-61: F6 on a row asks for the directory; the imports are found by the search of the project, which leaves
/// out what Git ignores. The row is selected where it went.
#[test]
fn n17_ui61_move_in_the_tree_changes_the_imports_of_the_project() {
    let import = "import { d } from '../src/a/deep';\n";
    let project = support::project()
        .file(".gitignore", "built/\n")
        .file("lib/uses.ts", import)
        .file("built/uses.ts", import);
    let mut window = window_of(project);
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "f6");
    window.answer_the_dialog("lib");
    window.until_selected("lib/deep.ts");
    window.until_read("lib/uses.ts", "import { d } from './deep';\n");
    assert_eq!(window.read("built/uses.ts"), import, "ignored");
    assert!(!window.exists("src/a/deep.ts"));
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-61: a file dragged onto a directory asks with the dialog Move, which has the directory; a file is no place to drop
/// it, and nothing goes where it is.
#[test]
fn n17_ui61_a_file_is_dragged_into_a_directory() {
    let project = support::project().file("lib/uses.ts", "import '../src/a/deep';\n");
    let mut window = window_of(project);
    assert!(!window.drag("lib/util.ts", "lib/uses.ts"));
    assert!(!window.drag("src/a/deep.ts", "src/a"));
    assert!(!is_asked(&window.rt.state));
    assert!(window.drag("src/a/deep.ts", "lib"));
    wait_until(&mut window.rt, "the dialog Move", is_asked);
    settle(&mut window.rt, 30);
    assert!(window.exists("src/a/deep.ts"), "not yet");
    click(&mut window.rt, REFACTOR_ID);
    window.until_read("lib/uses.ts", "import './deep';\n");
    assert!(window.exists("lib/deep.ts") && !window.exists("src/a/deep.ts"));
    assert!(window.rt.find(TARGET_KEY).is_none());
    assert_eq!(window.cards(), [""; 0]);
}

/// N17: Undo in the tree takes back the move with the imports, and leaves alone what was typed in a tab behind it.
#[test]
fn n17_undo_in_the_tree_moves_the_file_back() {
    let import = "import '../src/a/deep';\n";
    let project = support::project().file("lib/uses.ts", import);
    let mut window = window_of(project);
    open_file(&mut window.rt, "notes.txt");
    type_text(&mut window.rt, "!");
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "f6");
    window.answer_the_dialog("lib");
    window.until_selected("lib/deep.ts");
    window.until_read("lib/uses.ts", "import './deep';\n");
    window.select("lib/deep.ts");
    press_keys(&mut window.rt, "cmd-z");
    window.until_read("src/a/deep.ts", "let d;\n");
    window.until_read("lib/uses.ts", import);
    assert!(!window.exists("lib/deep.ts"));
    // Nothing is left to take back.
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 5);
    assert_eq!(window.text_of("notes.txt"), "!n\n");
    assert_eq!(window.cards(), [""; 0]);
}

/// U34: Undo in the tree makes again what was deleted with one question, a directory with all that it has; what is there
/// meanwhile is not written over.
#[test]
fn u34_undo_in_the_tree_brings_back_what_was_deleted() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let mut window = window();
    std::fs::create_dir(window.project.root().join("src/a/empty")).unwrap();
    let delete = |window: &mut Window| {
        window.select("src");
        window.press_with(also(), "notes.txt");
        press_keys(&mut window.rt, "backspace");
        window.until_question();
        click(&mut window.rt, DELETE_ID);
        window.until_gone("notes.txt");
        window.until_gone("src");
    };
    delete(&mut window);
    assert_eq!(trashed.trashed().len(), 2);
    window.select("lib");
    window.undo_until("the files are there", |window| {
        window.exists("notes.txt") && window.exists("src/a/empty")
    });
    window.until_read("src/a/deep.ts", "let d;\n");
    window.until_read("notes.txt", "n\n");
    window.until_row("notes.txt");
    window.until_row("src");
    assert_eq!(window.cards(), [""; 0]);

    delete(&mut window);
    std::fs::write(window.project.root().join("notes.txt"), "mine\n").unwrap();
    window.select("lib");
    window.undo_until("the directory is there", |window| {
        window.exists("src/a/empty")
    });
    window.until_card("nothing is written over");
    assert_eq!(window.read("notes.txt"), "mine\n");
}

/// U34: files that moved at once go back at once, with the names of them in the others.
#[test]
fn u34_undo_moves_several_files_back_at_once() {
    let import = "import '../src/a/deep';\nimport '../src/a/two';\n";
    let project = support::project()
        .file("src/a/two.ts", "let t;\n")
        .file("lib/uses.ts", import);
    let mut window = window_of(project);
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "shift-down");
    settle(&mut window.rt, 1);
    assert_eq!(window.chosen(), ["src/a/deep.ts", "src/a/two.ts"]);
    press_keys(&mut window.rt, "f6");
    window.answer_the_dialog("lib");
    window.until_read("lib/uses.ts", "import './deep';\nimport './two';\n");
    // The tree goes with the files, and only then stays where the person goes.
    window.until("the tree is where the files went", |window| {
        let selected = window.rt.state.tool_windows.selected_element(TREE);
        selected.is_some_and(|row| row.starts_with("lib/"))
    });
    window.select("lib");
    window.undo_until("both files are back", |window| {
        window.exists("src/a/deep.ts") && window.exists("src/a/two.ts")
    });
    window.until_read("lib/uses.ts", import);
    assert!(!window.exists("lib/deep.ts") && !window.exists("lib/two.ts"));
    assert_eq!(window.cards(), [""; 0]);
}

/// U34: Undo after New asks whether to delete the file, for a person may have worked in it. Its deletion is not undone in
/// its turn: the next Undo is about what was done before.
#[test]
fn u34_undo_of_new_asks_whether_to_delete() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let mut window = window();
    window.choose("lib", "project-tree.new-typescript");
    window.answer("fresh");
    window.until_selected("lib/fresh.ts");
    let is_asked = |window: &Window| window.question().is_some();
    window.select("lib/fresh.ts");
    window.undo_until("the question", is_asked);
    assert_eq!(window.until_question().0, "Delete the file “fresh.ts”?");
    assert!(window.exists("lib/fresh.ts"), "not yet");
    click(&mut window.rt, DELETE_ID);
    window.until_gone("lib/fresh.ts");
    assert_eq!(trashed.trashed().len(), 1);
    window.select("lib");
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 20);
    assert!(!window.exists("lib/fresh.ts"), "it stays deleted");
    assert_eq!(window.cards(), [""; 0]);
}

/// U33, UI-60: Copy and Cut put the files themselves on the clipboard for the other programs, with their paths as text.
#[test]
fn u33_copied_rows_are_files_for_the_other_programs() {
    let mut window = window();
    window.select("src/a/deep.ts");
    window.press_with(also(), "notes.txt");
    for keys in ["cmd-c", "cmd-x"] {
        window.clipboard.set_text("before");
        press_keys(&mut window.rt, keys);
        let clipboard = window.clipboard.clone();
        wait_until(&mut window.rt, "the files are on the clipboard", |_| {
            let content = clipboard.content();
            content.is_some_and(|content| content.files().len() == 2)
        });
        let content = window.clipboard.content().unwrap();
        let root = window.project.root();
        let expected = ["src/a/deep.ts", "notes.txt"].map(|path| root.join(path));
        assert_eq!(real(content.files()), real(&expected), "{keys}");
        let lines: Vec<PathBuf> = content.text().lines().map(PathBuf::from).collect();
        assert_eq!(real(&lines), real(&expected), "{keys}");
    }
    assert_eq!(window.cards(), [""; 0]);
}

/// Files of another place: `letter.txt`, `pictures/one.svg` and `util.ts`.
fn elsewhere() -> (tempfile::TempDir, [PathBuf; 3]) {
    let place = tempfile::tempdir().unwrap();
    let at = |name: &str| place.path().join(name);
    std::fs::create_dir(at("pictures")).unwrap();
    std::fs::write(at("letter.txt"), "dear\n").unwrap();
    std::fs::write(at("pictures/one.svg"), "<svg/>\n").unwrap();
    std::fs::write(at("util.ts"), "let other;\n").unwrap();
    let files = [at("letter.txt"), at("pictures"), at("util.ts")];
    (place, files)
}

/// U33, UI-60: Paste copies what was copied in another program into the directory of the row; a name that is taken is asked
/// for, and Undo asks whether to delete what came.
#[test]
fn u33_files_of_another_program_are_pasted() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let (_place, files) = elsewhere();
    let mut window = window();
    let copied = ClipboardContent::new("letter.txt pictures util.ts").with_files(files.clone());
    window.clipboard.set_content(copied);
    window.select("lib/util.ts");
    press_keys(&mut window.rt, "cmd-v");
    let (typed, why) = window.asked();
    assert_eq!(typed, "util.ts");
    let taken = "The directory has a file or a directory with this name: choose another one";
    assert_eq!(why.as_deref(), Some(taken));
    assert_eq!(window.read("lib/letter.txt"), "dear\n");
    assert_eq!(window.read("lib/pictures/one.svg"), "<svg/>\n");
    window.answer("a/b.ts");
    wait_until(&mut window.rt, "the field says why", |s| {
        let open = s.palettes.open.as_ref();
        let note = open.and_then(|palette| palette.note.as_deref());
        note.is_some_and(|note| note.starts_with("A name without /"))
    });
    window.answer("other.ts");
    window.until_selected("lib/other.ts");
    assert_eq!(window.read("lib/other.ts"), "let other;\n");
    assert_eq!(window.read("lib/util.ts"), "let u;\n", "not written over");
    assert!(files.iter().all(|file| file.exists()), "only copied");

    let is_asked = |window: &Window| window.question().is_some();
    window.undo_until("the question", is_asked);
    assert_eq!(window.until_question().0, "Delete the file “other.ts”?");
    click(&mut window.rt, DELETE_ID);
    window.until_gone("lib/other.ts");
    window.select("lib");
    window.undo_until("the question about the two", is_asked);
    window.until_question();
    click(&mut window.rt, DELETE_ID);
    window.until_gone("lib/letter.txt");
    window.until_gone("lib/pictures");
    window.until("the three are in the trash", |_| {
        trashed.trashed().len() == 3
    });
    assert_eq!(window.cards(), [""; 0]);
}

/// U33: without files on the clipboard Paste says so.
#[test]
fn u33_paste_without_files_says_so() {
    let mut window = window();
    window.clipboard.set_text("some words");
    window.select("lib");
    press_keys(&mut window.rt, "cmd-v");
    window.until_told("Nothing to paste");
}

/// U33, UI-60: files that come with the pointer from the file manager are copied into the directory under it, which is
/// marked; below the rows into the root. A directory with the project in it is not.
#[test]
fn u33_files_of_the_file_manager_are_dropped_on_the_tree() {
    let (_place, [letter, pictures, util]) = elsewhere();
    let mut window = window();
    let over = window.rt.find(&row_key(TREE, "lib/util.ts"));
    window
        .rt
        .drag_files(vec![letter.clone(), pictures.clone()], over);
    settle(&mut window.rt, 2);
    assert!(
        window.rt.find(TARGET_KEY).is_some(),
        "the directory is marked"
    );
    window.rt.drop_files(vec![letter, pictures], over);
    window.until_row("letter.txt");
    window.until_row("pictures");
    assert_eq!(window.read("lib/letter.txt"), "dear\n");
    assert!(window.exists("lib/pictures/one.svg"));
    assert!(window.rt.find(TARGET_KEY).is_none());

    let list = webcyclone_ui::testing::rect(&window.rt, &rows_key(TREE));
    let below = Some((list[0] + list[2] / 2., list[1] + list[3] - 4.));
    window.rt.drop_files(vec![util.clone()], below);
    window.until_selected("util.ts");
    assert_eq!(window.read("util.ts"), "let other;\n");
    assert_eq!(window.cards(), [""; 0]);

    let around = window.project.root().parent().unwrap().to_owned();
    window.rt.drop_files(vec![around], below);
    window.until_card("the directory has the project in it");
}

/// U33: a file of the file manager opens in the editor it is dropped on, also one of another place.
#[test]
fn u33_files_of_the_file_manager_open_in_the_editor() {
    let (_place, [letter, pictures, _]) = elsewhere();
    let mut window = window();
    let [x, y, width, height] = webcyclone_ui::testing::rect(&window.rt, "editors");
    let at = Some((x + width / 2., y + height / 2.));
    let ours = window.project.root().join("notes.txt");
    window
        .rt
        .drop_files(vec![pictures, ours, letter.clone()], at);
    wait_until(&mut window.rt, "both files are open", |s| {
        s.editor.tabs.len() == 2
    });
    let names = window.rt.state.editor.tabs.iter();
    let names: Vec<String> = names.map(|tab| tab.name.clone()).collect();
    assert_eq!(names[0], "notes.txt");
    assert!(names[1].ends_with("/letter.txt"), "{names:?}");
    assert_eq!(window.cards(), [""; 0]);
}

/// U33, UI-60: rows that the pointer takes out of the window are files for the program under it.
#[test]
fn u33_rows_are_dragged_out_of_the_window() {
    let mut window = window();
    window.select("src/a/deep.ts");
    window.press_with(also(), "notes.txt");
    window.take_to("notes.txt", (300., 300.));
    assert!(window.rt.take_drag_out().is_none(), "still in the window");
    window.rt.pointer_move(-40., 300.);
    let out = window.rt.take_drag_out().expect("the system drags it");
    let root = window.project.root();
    let files = ["src/a/deep.ts", "notes.txt"].map(|path| root.join(path));
    assert_eq!(real(out.item.paths()), real(&files));
}

/// LG-033: Cut and Paste asks about the imports, and the row is selected after the answer.
#[test]
fn n17_lg033_paste_of_a_cut_file_asks_about_the_imports() {
    let project = support::project().file("lib/uses.ts", "import '../src/a/deep';\n");
    let mut window = window_of(project);
    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "cmd-x");
    wait_until(&mut window.rt, "the row is muted", |s| {
        s.tool_windows.cut() == Some("src/a/deep.ts")
    });
    window.select("lib");
    press_keys(&mut window.rt, "cmd-v");
    wait_until(&mut window.rt, "the question", is_asked);
    settle(&mut window.rt, 30);
    assert!(window.exists("src/a/deep.ts"), "not yet");
    click(&mut window.rt, UPDATE_ID);
    window.until_read("lib/uses.ts", "import './deep';\n");
    window.until_selected("lib/deep.ts");
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: Delete… asks with the name and with what is lost. Cancel, Escape, Return and the cross keep the file, and the
/// focus is in the tree again. Delete moves it to the Trash and closes its tab.
#[test]
fn rs13_ui23_delete_asks_and_moves_the_file_to_the_trash() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let mut window = window();
    open_file(&mut window.rt, "src/a/deep.ts");
    type_text(&mut window.rt, "/");
    window.choose("src/a/deep.ts", "project-tree.delete");
    let asked = window.until_question();
    let title = "Delete the file “deep.ts”?";
    let detail = "It goes to the Trash. The changes that are not saved in its open file are lost.";
    assert_eq!(asked, (title.to_owned(), detail.to_owned()));
    let answers: [fn(&mut Runtime<State>); 4] = [
        |rt| click(rt, KEEP_ID),
        |rt| press_keys(rt, "escape"),
        |rt| press_keys(rt, "enter"),
        |rt| click(rt, "delete-dialog-close"),
    ];
    for (number, answer) in answers.into_iter().enumerate() {
        answer(&mut window.rt);
        settle(&mut window.rt, 30);
        assert_eq!(window.question(), None, "answer {number}");
        assert!(window.exists("src/a/deep.ts"), "answer {number}");
        // The key works where the focus was: in the tree.
        press_keys(&mut window.rt, "backspace");
        assert_eq!(window.until_question().0, title, "after answer {number}");
    }
    assert!(trashed.trashed().is_empty());
    assert_eq!(window.text_of("src/a/deep.ts"), "/let d;\n");

    click(&mut window.rt, DELETE_ID);
    wait_until(&mut window.rt, "the tab is closed", |s| {
        s.editor.tabs.is_empty()
    });
    assert_eq!(
        trashed.trashed(),
        [window.project.root().join("src/a/deep.ts")]
    );
    assert!(!window.exists("src/a/deep.ts"));
    wait_until(&mut window.rt, "the row is gone", |s| {
        let rows = s.tool_windows.rows(TREE);
        !rows.iter().any(|row| row.trim() == "deep.ts")
    });
    // What the person threw away does not come back with a key.
    press_keys(&mut window.rt, "cmd-shift-t");
    settle(&mut window.rt, 10);
    assert!(window.rt.state.editor.tabs.is_empty());
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: a directory goes with all that it has; the question counts the open files whose changes are lost, and their
/// tabs close; the others stay.
#[test]
fn rs13_ui23_delete_of_a_directory_says_it_goes_with_what_it_has() {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let mut window = window();
    std::fs::write(window.project.root().join("src/a/two.ts"), "let t;\n").unwrap();
    for path in ["src/a/deep.ts", "src/a/two.ts", "lib/util.ts"] {
        open_file(&mut window.rt, path);
        type_text(&mut window.rt, "/");
    }
    window.choose("src/a", "project-tree.delete");
    let (title, detail) = window.until_question();
    assert_eq!(title, "Delete the directory “a”?");
    assert_eq!(
        detail,
        "It goes to the Trash with all that it has. The changes that are not saved in 2 of its open files are lost."
    );
    click(&mut window.rt, DELETE_ID);
    wait_until(&mut window.rt, "the tabs are closed", |s| {
        s.editor.tabs.len() == 1
    });
    assert!(!window.exists("src/a"));
    assert_eq!(window.text_of("lib/util.ts"), "/let u;\n");
}

/// UI-23: macOS 13 and 14 have no program of the Trash: Delete says so in words and deletes nothing.
#[cfg(target_os = "macos")]
#[test]
fn rs13_ui23_without_the_program_of_the_trash_delete_says_so_and_keeps_the_file() {
    let _trash = writes::trash_without_the_program();
    let mut window = window();
    open_file(&mut window.rt, "src/a/deep.ts");
    window.choose("src/a/deep.ts", "project-tree.delete");
    window.until_question();
    click(&mut window.rt, DELETE_ID);
    window.until_card(writes::NO_TRASH_PROGRAM);
    assert!(window.exists("src/a/deep.ts"));
    assert_eq!(window.text_of("src/a/deep.ts"), "let d;\n");
}

/// UI-23: Reveal in Finder shows the file of the row, and the directory of the project for the root.
#[test]
fn rs13_ui23_reveal_in_finder_shows_the_file_of_the_row() {
    let mut window = window();
    let root = window.project.root().to_owned();
    for (row, shown) in [("src/a/deep.ts", root.join("src/a/deep.ts")), ("", root)] {
        window.choose(row, "project-tree.reveal-in-finder");
        let project = &window.project;
        wait_until(&mut window.rt, "it is shown", |_| {
            project.revealed().last() == Some(&shown)
        });
    }
    assert_eq!(window.project.revealed().len(), 2);
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: Copy Path and Copy Path From Project Root put the path of the row on the clipboard.
#[test]
fn rs13_ui23_the_paths_of_a_row() {
    let mut window = window();
    // The path is the one the project was opened with, or the real one.
    let root = window.project.root().to_owned();
    let roots = [root.canonicalize().unwrap(), root];
    let clipboard = window.clipboard.clone();
    window.choose("src/a/deep.ts", "project-tree.copy-path");
    wait_until(&mut window.rt, "the absolute path", |_| {
        let copied = clipboard.text();
        copied.is_some_and(|path| {
            let mut roots = roots.iter();
            roots.any(|root| root.join("src/a/deep.ts") == Path::new(&*path))
        })
    });
    window.choose("src/a/deep.ts", "project-tree.copy-relative-path");
    wait_until(&mut window.rt, "the path from the root", |_| {
        let copied = clipboard.text();
        copied.is_some_and(|path| *path == *"src/a/deep.ts")
    });
    assert_eq!(window.cards(), [""; 0]);
}

/// U35: a file opens in the application the system has for it, a page in the browser too; the keys show the directories
/// above the row, and the one that is chosen opens in the file manager.
#[test]
fn u35_a_row_opens_outside() {
    let mut window = window_of(support::project().file("page.html", "<p>\n"));
    let root = window.project.root().to_owned();
    let has_a_browser = |shown: Vec<String>| {
        let line = shown.into_iter().find(|line| line.starts_with("Open In ▸"));
        line.expect("Open In").contains("Browser")
    };
    assert!(has_a_browser(window.menu_of("page.html")));
    assert!(!has_a_browser(window.menu_of("notes.txt")));
    let of_a_directory = window.menu_of("lib").join("\n");
    assert!(
        of_a_directory.contains("Associated Application (off)"),
        "{of_a_directory}"
    );
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    window.choose("notes.txt", "editor.open-in-associated-application");
    window.until_opened_outside(&[root.join("notes.txt")]);

    window.select("src/a/deep.ts");
    press_keys(&mut window.rt, "alt-cmd-f12");
    wait_until(&mut window.rt, "the directories", |s| {
        s.tool_windows.menu(TREE).is_some()
    });
    settle(&mut window.rt, 2);
    let lines = window.rt.state.tool_windows.menu(TREE).unwrap();
    let shown = shown_in_menu(&lines);
    assert_eq!(shown[..3], ["deep.ts", "a", "src"]);
    assert_eq!(shown.last().map(String::as_str), Some("/"));
    // From the nearest directory to the one above it.
    press_keys(&mut window.rt, "down");
    press_keys(&mut window.rt, "enter");
    window.until_opened_outside(&[root.join("notes.txt"), root.join("src")]);
    assert!(window.rt.state.tool_windows.menu(TREE).is_none());
    assert_eq!(window.cards(), [""; 0]);
}

/// UI-23: Open in Terminal opens a shell in the directory of the row, of a file its directory, and the terminal has the
/// focus.
#[cfg(feature = "builtin-terminal")]
#[test]
fn rs13_ui23_open_in_terminal_opens_a_shell_in_the_directory_of_the_row() {
    use crate::tool_windows::played::{played, terminal_with_played_shells};
    let project = TestProject::new().with_plugins(
        webcyclone_app::register_builtin_plugins,
        terminal_with_played_shells,
    );
    let mut window = window_of(project);
    let directories = || -> Vec<Option<String>> {
        let shells = played().running().into_iter();
        shells.map(|(command, _)| command.directory).collect()
    };
    let mut expected = Vec::new();
    for (row, directory) in [("src/a/deep.ts", "src/a"), ("lib", "lib")] {
        window.choose(row, "project-tree.open-in-terminal");
        expected.push(Some(directory.to_owned()));
        wait_until(&mut window.rt, row, |_| directories() == expected);
    }
    settle(&mut window.rt, 2);
    let keys = webcyclone_ui::tool_windows::focused_context_keys(&window.rt.state);
    let keys = keys.expect("a tool window has the focus");
    assert_eq!(keys.values("tool-window").next(), Some("terminal.window"));
    assert_eq!(window.cards(), [""; 0]);
}

/// The key that adds a row to the selected ones: ⌘ on macOS, Ctrl elsewhere.
fn also() -> Mods {
    match cfg!(target_os = "macos") {
        true => Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        },
        false => Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        },
    }
}

const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};

/// U10: ⌘ and a press add a row, ⇧ and a press and ⇧↓ select up to a row. The menu on a selected row is about all of them:
/// what is done with one file at a time is inactive. Enter opens every file.
#[test]
fn u10_several_rows_are_selected_with_the_pointer_and_the_keys() {
    let mut window = window();
    window.select("lib/util.ts");
    window.press_with(also(), "src/a/deep.ts");
    window.press_with(also(), "notes.txt");
    assert_eq!(
        window.chosen(),
        ["lib/util.ts", "src/a/deep.ts", "notes.txt"]
    );
    window.press_with(also(), "notes.txt");
    assert_eq!(window.chosen(), ["lib/util.ts", "src/a/deep.ts"]);
    let shown = window.menu_of("lib/util.ts");
    assert_eq!(window.chosen(), ["lib/util.ts", "src/a/deep.ts"]);
    let line = |words: &str| shown.iter().any(|line| line == words);
    for words in [
        "Cut File",
        "Copy File",
        "Copy Path/Reference ▸ Copy Path, Copy Path From Project Root, Copy GitLab or GitHub Link (off)",
        "Refactor ▸ Rename File… (off), Move…, Copy File To… (off), —, Safe Delete…",
        "Find Usages (off)",
        "Reformat Code (off)",
        "Delete…",
        "Open in Right Split (off)",
    ] {
        assert!(line(words), "{words}: {shown:?}");
    }
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "both files are open", |s| {
        s.editor.named("lib/util.ts").is_some() && s.editor.named("src/a/deep.ts").is_some()
    });

    window.select("src");
    press_keys(&mut window.rt, "shift-down");
    press_keys(&mut window.rt, "shift-down");
    settle(&mut window.rt, 1);
    assert_eq!(window.chosen(), ["src", "src/a", "src/a/deep.ts"]);
    press_keys(&mut window.rt, "shift-up");
    settle(&mut window.rt, 1);
    assert_eq!(window.chosen(), ["src", "src/a"]);
    window.press_with(SHIFT, "lib");
    assert_eq!(window.chosen(), ["lib", "lib/util.ts", "src"]);
    window.select("lib");
    assert_eq!(window.chosen(), [""; 0]);
    // The menu on another row is about that one.
    window.press_with(also(), "src");
    let of_one = window.menu_of("notes.txt");
    assert_eq!(window.chosen(), [""; 0]);
    assert!(of_one.contains(&"Find Usages".to_owned()), "{of_one:?}");
}

/// U10: Copy Path, Cut and Paste, and Delete take all the selected rows; a name that is taken is asked about, and the
/// others go meanwhile.
#[test]
fn u10_the_commands_take_all_the_selected_rows() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = support::project().file("src/a/util.ts", "let other;\n");
    let mut window = window_of(project);
    window.select("src/a/deep.ts");
    window.press_with(SHIFT, "src/a/util.ts");
    window.choose("src/a/deep.ts", "project-tree.copy-relative-path");
    let clipboard = window.clipboard.clone();
    wait_until(&mut window.rt, "the paths on the clipboard", |_| {
        let text = clipboard.text();
        text.is_some_and(|text| text.as_str() == "src/a/deep.ts\nsrc/a/util.ts")
    });

    press_keys(&mut window.rt, "cmd-x");
    wait_until(&mut window.rt, "the rows are muted", |s| {
        s.tool_windows.cut() == Some("src/a/deep.ts\nsrc/a/util.ts")
    });
    let muted = |window: &Window, path: &str| {
        webcyclone_ui::testing::element(&window.rt, &row_key(TREE, path)).opacity < 1.
    };
    settle(&mut window.rt, 2);
    assert!(muted(&window, "src/a/deep.ts") && muted(&window, "src/a/util.ts"));
    assert!(!muted(&window, "lib/util.ts"));
    window.select("lib");
    press_keys(&mut window.rt, "cmd-v");
    let (typed, error) = window.asked();
    assert_eq!(typed, "util.ts");
    assert!(error.is_some());
    window.answer("util2.ts");
    window.until_read("lib/deep.ts", "let d;\n");
    window.until_read("lib/util2.ts", "let other;\n");
    assert_eq!(window.read("lib/util.ts"), "let u;\n");
    wait_until(&mut window.rt, "nothing is cut", |s| {
        s.tool_windows.cut().is_none()
    });
    assert!(!window.exists("src/a/deep.ts") && !window.exists("src/a/util.ts"));

    window.until_row("util2.ts");
    window.select("lib/deep.ts");
    window.press_with(also(), "lib/util2.ts");
    press_keys(&mut window.rt, "backspace");
    let (title, detail) = window.until_question();
    assert_eq!(title, "Delete 2 files and directories?");
    assert!(detail.contains("deep.ts, util2.ts"), "{detail}");
    click(&mut window.rt, DELETE_ID);
    wait_until(&mut window.rt, "both are in the Trash", |_| {
        trashed.trashed().len() == 2
    });
    assert!(window.exists("lib/util.ts"));
    assert_eq!(window.cards(), [""; 0]);
}

/// U6: in the window Project the keys that act on files are the ones of the search while it is open: Backspace takes back
/// a letter and nothing is asked about. Enter opens the file that was found.
#[test]
fn u6_a_file_is_found_by_typing_in_the_tree() {
    let mut window = window();
    window.select("src/a/deep.ts");
    type_text(&mut window.rt, "utix");
    let searched = |window: &Window| {
        let searched = window.rt.state.tool_windows.searched(TREE);
        searched.map(str::to_owned)
    };
    assert_eq!(searched(&window).as_deref(), Some("utix"));
    window.until_selected("lib/util.ts");
    press_keys(&mut window.rt, "backspace");
    settle(&mut window.rt, 5);
    assert_eq!(searched(&window).as_deref(), Some("uti"));
    assert!(window.rt.find(DELETE_ID).is_none(), "nothing is deleted");
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "the file is open", |s| {
        s.editor.named("lib/util.ts").is_some()
    });
    assert_eq!(searched(&window), None);
}

/// U7: the menu "⋮" of the window Project has the looks and the behavior of the tree; what is on has a check mark.
/// Without Folders Always on Top the directories stand among the files, and Sort by Type puts the files with one extension
/// together. The rows are in the new order at once.
#[test]
fn u7_the_menu_of_the_title_orders_the_rows() {
    let project = support::project()
        .file("b.ts", "1;\n")
        .file("a10.ts", "1;\n")
        .file("a9.ts", "1;\n")
        .file("d.css", "\n")
        .file("c/x.ts", "1;\n");
    let mut rt = open(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let mut window = Window {
        project,
        rt,
        clipboard,
    };
    click(&mut window.rt, &options_key(TREE));
    settle(&mut window.rt, 2);
    let lines = window.rt.state.tool_windows.menu(TREE);
    assert_eq!(
        shown_in_menu(&lines.expect("the menu is open")),
        [
            "Appearance ▸ Folders Always on Top, Sort by Type, —, Excluded Files, —, Show Tree Indent Guides, \
             Use Smaller Indents in Trees",
            "—",
            "Behavior ▸ Enable Preview Tab, Open Files with Single Click, Open Folders with Single Click, —, \
             Always Select Opened File",
            "—",
            "File Nesting…",
            // What the menu of every tool window ends with (U1, U3, U25).
            "—",
            "Move To ▸ Left Top, Left Bottom, Bottom Left, Bottom Right, Right Top, Right Bottom",
            "View Mode ▸ Dock Pinned, Dock Unpinned, Undock, Float, Window",
            "Resize ▸ Stretch Tool Window, Shrink Tool Window, —, Maximize Tool Window",
            "—",
            "Hide",
        ]
    );
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    window.until_rows(&["c", "a9.ts", "a10.ts", "b.ts", "d.css"]);
    window.turn("editor.toggle-tree-folders-first");
    window.until_rows(&["a9.ts", "a10.ts", "b.ts", "c", "d.css"]);
    window.turn("editor.toggle-tree-sort-by-type");
    window.until_rows(&["c", "d.css", "a9.ts", "a10.ts", "b.ts"]);
}

/// U31: what is made from a file, and its test, stand under it once it is expanded. It is a file all the same: a double
/// click only opens it, and its menu is the one of a file. What is selected by its path is shown there, also a new file.
/// The rules are in the settings; without nesting the files stand in the directory.
#[test]
fn u31_the_files_of_a_source_stand_under_it_in_the_tree() {
    let project = support::project()
        .file("lib/util.js", "u;\n")
        .file("lib/util.spec.ts", "s;\n");
    let mut window = window_of(project);
    let in_lib = |window: &Window| -> Vec<String> {
        let rows = window.rt.state.tool_windows.rows(TREE);
        let rows = rows.iter().map(|row| row.trim().to_owned());
        rows.filter(|row| row.starts_with("util")).collect()
    };
    assert_eq!(in_lib(&window), ["util.ts"]);
    double_click(&mut window.rt, &row_key(TREE, "lib/util.ts"));
    wait_until(&mut window.rt, "the file is open", |s| {
        s.editor.named("lib/util.ts").is_some()
    });
    settle(&mut window.rt, 10);
    assert_eq!(in_lib(&window), ["util.ts"], "it does not expand");
    let menu = window.menu_of("lib/util.ts").into_iter();
    press_keys(&mut window.rt, "escape");
    // Run names the file (R2).
    let menu: Vec<String> = menu
        .map(|line| line.replace("util.ts", "deep.ts"))
        .collect();
    assert_eq!(menu, window.menu_of("src/a/deep.ts"));
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);

    let chevron = format!("{}/chevron", row_key(TREE, "lib/util.ts"));
    click(&mut window.rt, &chevron);
    window.until_row("util.js");
    assert_eq!(in_lib(&window), ["util.ts", "util.js", "util.spec.ts"]);
    click(&mut window.rt, &chevron);
    settle(&mut window.rt, 2);
    assert_eq!(in_lib(&window), ["util.ts"]);

    window.choose("lib", "project-tree.new");
    window.answer("util.test.ts");
    window.until_selected("lib/util.test.ts");
    window.until_row("util.test.ts");
    let all = ["util.ts", "util.js", "util.spec.ts", "util.test.ts"];
    assert_eq!(in_lib(&window), all);

    window.turn("editor.file-nesting");
    wait_until(&mut window.rt, "the settings", |s| {
        s.settings_window.is_open()
    });
    let found = window.rt.state.settings_window.found();
    let rules = ["project-tree.file-nesting", "project-tree.nesting-rules"];
    assert!(
        rules.iter().all(|rule| found.contains(&(*rule).into())),
        "{found:?}"
    );
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);

    window.set(
        "project-tree.nesting-rules",
        vec![".ts: .js".to_owned()].into(),
    );
    let of_the_rules = ["util.spec.ts", "util.test.ts", "util.ts", "util.js"];
    window.until("the rules of the person", |window| {
        in_lib(window) == of_the_rules
    });
    window.set("project-tree.file-nesting", false.into());
    let in_order = ["util.js", "util.spec.ts", "util.test.ts", "util.ts"];
    window.until("the files in the directory", |window| {
        in_lib(window) == in_order
    });
    assert_eq!(window.cards(), [""; 0]);
}

/// L14, UI-170: the person says what is not shown, by names with `*`, wherever it is; the tree follows at once.
#[test]
fn l14_ui170_what_is_ignored_is_not_shown() {
    let files = ["a.pyc", "a.py", ".DS_Store", "cache/b.txt"];
    let project = files
        .into_iter()
        .fold(support::project(), |project, file| project.file(file, ""));
    let mut window = window_of(project);
    let has = |window: &Window, name: &str| {
        let rows = window.rt.state.tool_windows.rows(TREE);
        rows.iter().any(|row| row.trim() == name)
    };
    assert!(has(&window, "a.pyc") && has(&window, "cache") && !has(&window, ".DS_Store"));
    let ignored = ["*.pyc", "cache"].map(str::to_owned).to_vec();
    window.set("project-tree.ignored", ignored.into());
    window.until("the tree without them", |window| {
        !has(window, "a.pyc") && !has(window, "cache")
    });
    assert!(has(&window, "a.py") && has(&window, ".DS_Store"));
}

/// U36: Mark Directory As ▸ writes a mark into the settings of the project. The tree says it after the name of the
/// directory; what is excluded has the background of what is not of the project, with all that is in it. The same item takes
/// the mark back, a directory has one mark, and several directories get it at once. A file has no such items.
#[test]
fn u36_directories_are_marked() {
    const EXCLUDED: &str = "editor.mark-directory-as-excluded";
    const TESTS: &str = "editor.mark-directory-as-tests";
    let mut window = window();
    let kind = |window: &Window, path: &str| {
        let key = format!("{}/{KIND_ID}", row_key(TREE, path));
        let said = element_text(&window.rt, &key)?;
        let said: serde_json::Value = serde_json::from_str(&said).unwrap();
        let said = said["name"].as_str().or(said["value"].as_str());
        said.map(str::to_owned)
    };
    let items = |window: &mut Window, path: &str| {
        let shown = window.menu_of(path);
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 1);
        let mut shown = shown.into_iter();
        shown.find(|line| line.starts_with("Mark Directory As"))
    };
    let lines = |window: &Window, key: &str| {
        use webcyclone_core::api::settings::Settings as _;
        let settings = &window.rt.state.project.as_ref().unwrap().settings;
        match settings.get(key.into()) {
            Ok(Value::Texts(lines)) => lines,
            other => panic!("{key}: {other:?}"),
        }
    };
    let fill = |window: &Window, path: &str| element(&window.rt, &row_key(TREE, path)).fill;
    let all = "Mark Directory As ▸ Excluded, Test Sources Root, Resource Root";
    assert_eq!(items(&mut window, "lib").as_deref(), Some(all));
    assert_eq!(items(&mut window, "notes.txt"), None);
    let before = fill(&window, "lib/util.ts");

    window.choose("lib", EXCLUDED);
    window.until("lib is excluded", |window| {
        kind(window, "lib").as_deref() == Some("excluded")
    });
    assert_eq!(lines(&window, "search.excluded"), ["/lib/"]);
    window.until("it is in the settings of the project", |window| {
        let file = window.project.root().join(".webcyclone/settings.toml");
        std::fs::read_to_string(file).is_ok_and(|text| text.contains("/lib/"))
    });
    // A colour comes and goes in some frames.
    window.until("what is in it has the colour too", |window| {
        let inside = fill(window, "lib/util.ts");
        inside != before && inside == fill(window, "lib")
    });
    assert_eq!(fill(&window, "src/a/deep.ts"), before);
    let cancels = "Mark Directory As ▸ Cancel Exclusion, Test Sources Root, Resource Root";
    assert_eq!(items(&mut window, "lib").as_deref(), Some(cancels));

    window.choose("lib", TESTS);
    window.until("lib has tests", |window| {
        kind(window, "lib").as_deref() == Some("test sources root")
    });
    assert_eq!(lines(&window, "search.excluded"), [""; 0]);
    assert_eq!(lines(&window, "editor.test-directories"), ["lib"]);
    window.until("the colour is gone", |window| {
        fill(window, "lib/util.ts") == before
    });

    window.select("lib");
    window.press_with(also(), "src/a");
    window.choose("lib", TESTS);
    window.until("both have tests", |window| {
        kind(window, "src/a").as_deref() == Some("test sources root")
    });
    assert_eq!(lines(&window, "editor.test-directories"), ["lib", "src/a"]);
    window.choose("lib", TESTS);
    window.until("none has a mark", |window| {
        kind(window, "src/a").is_none() && kind(window, "lib").is_none()
    });
    assert_eq!(lines(&window, "editor.test-directories"), [""; 0]);
    assert_eq!(window.cards(), [""; 0]);
}

/// U7, UI-49: without Excluded Files in the menu "⋮" the tree has no excluded directories, no files with an excluded name
/// and nothing of what is excluded while they are hidden; they come back with the same item, as they were expanded.
#[test]
fn u7_ui49_the_excluded_files_are_hidden() {
    const TOGGLE: &str = "editor.toggle-tree-excluded";
    let mut window = window_of(support::project().file("lib/old.log", "o\n"));
    let until_rows = |window: &mut Window, expected: &str| {
        window.until(expected, |window| {
            let rows = window.rt.state.tool_windows.rows(TREE);
            let names = rows.iter().skip(1).map(|row| row.trim());
            // The settings of the project have the marks.
            let names: Vec<&str> = names.filter(|name| *name != ".webcyclone").collect();
            names.join(" ") == expected
        });
    };
    let whole = "lib old.log util.ts src a deep.ts notes.txt";
    until_rows(&mut window, whole);
    window.choose("src/a", "editor.mark-directory-as-excluded");
    let settings = window.project.root().join(".webcyclone/settings.toml");
    let marks = || std::fs::read_to_string(&settings).unwrap_or_default();
    window.until("src/a is excluded", |window| {
        marks().contains("\"/src/a/\"")
            && (window.rt.state.tool_windows.marks()).is_excluded("src/a", true)
    });
    settle(&mut window.rt, 20);
    until_rows(&mut window, whole);

    window.turn(TOGGLE);
    until_rows(&mut window, "lib old.log util.ts src notes.txt");
    let and_logs = marks().replace("\"/src/a/\"", "\"/src/a/\", \"*.log\"");
    std::fs::write(&settings, and_logs).unwrap();
    until_rows(&mut window, "lib util.ts src notes.txt");
    window.choose("lib", "editor.mark-directory-as-excluded");
    until_rows(&mut window, "src notes.txt");
    window.turn(TOGGLE);
    until_rows(&mut window, whole);
    assert_eq!(window.cards(), [""; 0]);
}

/// U7: with Always Select Opened File the tree goes to the file that comes to the front, and at once to the one that is
/// there when the person turns it on. A file opened from the tree does not take the selection back.
#[test]
fn u7_the_tree_goes_to_the_file_of_the_editor() {
    let mut window = window();
    window.focus_editor("lib/util.ts");
    window.focus_editor("notes.txt");
    settle(&mut window.rt, 10);
    assert_eq!(window.chosen(), Vec::<String>::new());
    let selected = |window: &Window| window.rt.state.tool_windows.selected_element(TREE);
    assert_eq!(selected(&window).as_deref(), Some("lib"), "as it was");
    window.turn("editor.toggle-tree-follows-editor");
    window.until_selected("notes.txt");
    window.focus_editor("src/a/deep.ts");
    window.until_selected("src/a/deep.ts");

    double_click(&mut window.rt, &row_key(TREE, "lib/util.ts"));
    window.select("src");
    wait_until(&mut window.rt, "the file is in front", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "lib/util.ts")
    });
    settle(&mut window.rt, 20);
    assert_eq!(selected(&window).as_deref(), Some("src"));
}

/// U7: one press opens a file, or a directory, once the person wants it so; the second press of a double click does not
/// close the directory again.
#[test]
fn u7_one_press_opens_a_file_or_a_directory() {
    let mut window = window();
    window.select("notes.txt");
    settle(&mut window.rt, 20);
    assert!(window.rt.state.editor.named("notes.txt").is_none());
    let is_on = |s: &State, setting: &str| {
        use webcyclone_core::api::{settings::Settings as _, values::Value};
        let settings = &s.project.as_ref().expect("the project").settings;
        matches!(settings.get(setting.into()), Ok(Value::Boolean(true)))
    };
    window.turn("editor.toggle-tree-files-on-click");
    window.turn("editor.toggle-tree-directories-on-click");
    wait_until(&mut window.rt, "both are on", |s| {
        is_on(s, "project-tree.open-files-on-click")
            && is_on(s, "project-tree.open-directories-on-click")
    });
    click(&mut window.rt, &row_key(TREE, "notes.txt"));
    wait_until(&mut window.rt, "the file is open", |s| {
        s.editor.named("notes.txt").is_some()
    });
    let has_util = |window: &Window| {
        let rows = window.rt.state.tool_windows.rows(TREE);
        rows.iter().any(|row| row.contains("util.ts"))
    };
    assert!(has_util(&window));
    double_click(&mut window.rt, &row_key(TREE, "lib"));
    settle(&mut window.rt, 5);
    assert!(!has_util(&window), "the first press closed it");
}

/// U11: a selected row takes the other selected ones along, onto a directory or onto a file in it; what is there already
/// stays. With Option, Ctrl on the other systems, they are copied. A row that is not selected goes alone.
#[test]
fn u11_several_rows_are_dragged_into_a_directory() {
    let project = support::project()
        .file("one.txt", "1\n")
        .file("two.txt", "2\n");
    let mut window = window_with(project, "update-imports = \"always\"\n");
    window.select("one.txt");
    window.press_with(also(), "two.txt");
    window.press_with(also(), "lib/util.ts");
    assert_eq!(window.chosen(), ["lib/util.ts", "one.txt", "two.txt"]);
    assert!(window.drag("one.txt", "lib/util.ts"), "the directory of it");
    window.until_read("lib/one.txt", "1\n");
    window.until_read("lib/two.txt", "2\n");
    assert!(!window.exists("one.txt") && !window.exists("two.txt"));
    assert!(window.exists("lib/util.ts"));
    window.until_row_of("lib/one.txt");
    window.until_row_of("lib/two.txt");

    window.select("lib/one.txt");
    window.press_with(also(), "lib/two.txt");
    let copies = Mods {
        alt: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Mods::NONE
    };
    let to = window.rt.find(&row_key(TREE, "src/a")).expect("the row");
    window.take_to("lib/two.txt", to);
    window.rt.physical_input(PhysicalInput::Modifiers(copies));
    window.rt.pointer_up(to.0, to.1);
    window
        .rt
        .physical_input(PhysicalInput::Modifiers(Mods::NONE));
    window.until_read("src/a/one.txt", "1\n");
    window.until_read("src/a/two.txt", "2\n");
    assert!(window.exists("lib/one.txt") && window.exists("lib/two.txt"));
    settle(&mut window.rt, 5);

    window.select("lib/one.txt");
    window.press_with(also(), "lib/two.txt");
    assert!(window.drag("notes.txt", "src"));
    window.until_read("src/notes.txt", "n\n");
    assert!(window.exists("lib/one.txt") && window.exists("lib/two.txt"));
    assert_eq!(window.cards(), [""; 0]);
}

/// U11, UI-59: files that are dropped on an editor open there, in the split under the pointer; a directory does not.
#[test]
fn u11_files_are_dropped_on_an_editor() {
    let mut window = window();
    let shown = |window: &Window| window.rt.state.editor.groups_shown();
    let [_, _, width, height] = webcyclone_ui::testing::rect(&window.rt, "editors");
    let at = |window: &Window, part: f32| {
        let [x, y, _, _] = webcyclone_ui::testing::rect(&window.rt, "editors");
        (x + width * part, y + height / 2.)
    };
    let to = at(&window, 0.5);
    window.take_to("lib", to);
    window.rt.pointer_up(to.0, to.1);
    settle(&mut window.rt, 20);
    assert_eq!(shown(&window), "");
    window.take_to("notes.txt", to);
    window.rt.pointer_up(to.0, to.1);
    wait_until(&mut window.rt, "the file is open", |s| {
        s.editor.groups_shown() == "[notes.txt*!]"
    });

    open_file(&mut window.rt, "src/a/deep.ts");
    let project = window.rt.state.project.clone().expect("the project");
    let split = project
        .calls
        .run_command_by_person("ui.split-and-move-right", Vec::new())
        .expect("the command");
    split.detach();
    wait_until(&mut window.rt, "two splits", |s| {
        s.editor.groups_shown().matches('[').count() == 2
    });
    settle(&mut window.rt, 30);
    window.select("lib/util.ts");
    window.press_with(also(), "lib");
    let left = at(&window, 0.2);
    window.take_to("lib/util.ts", left);
    window.rt.pointer_up(left.0, left.1);
    wait_until(&mut window.rt, "the file is open in the left split", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "lib/util.ts" && tab.edit.focused)
    });
    // Behind the tab of that split, though the other one had the focus.
    assert_eq!(
        shown(&window),
        "[notes.txt lib/util.ts*!] | [src/a/deep.ts*]"
    );
    assert_eq!(window.cards(), [""; 0]);
}

/// U11: a collapsed directory expands when the pointer stays over it with a file.
#[test]
fn u11_a_directory_expands_under_a_drag() {
    let project = support::project().file("deeper/still/x.ts", "1;\n");
    let mut window = window_of(project);
    window.until_row("deeper");
    let to = window.rt.find(&row_key(TREE, "deeper")).expect("the row");
    let has_still = |s: &State| {
        let rows = s.tool_windows.rows(TREE);
        rows.iter().any(|row| row.contains("still"))
    };
    window.take_to("notes.txt", to);
    settle(&mut window.rt, 2);
    assert!(!has_still(&window.rt.state), "not at once");
    wait_until(&mut window.rt, "the directory is expanded", has_still);
    let to = window
        .rt
        .find(&row_key(TREE, "deeper/still"))
        .expect("the row");
    window.rt.pointer_move(to.0, to.1);
    settle(&mut window.rt, 1);
    window.rt.pointer_up(to.0, to.1);
    wait_until(&mut window.rt, "the dialog Move", is_asked);
}

/// RS-12: the name of a file that is wider than the window Project is told whole to a pointer over it; one that is seen
/// whole is not said twice.
#[test]
fn rs12_a_name_that_is_cut_is_whole_under_the_pointer() {
    let long =
        "a-name-that-is-much-longer-than-the-window-with-the-files-of-the-project-is-wide.txt";
    let mut window = window_of(support::project().file(long, "").file("b.txt", ""));
    for (path, expected) in [(long, Some(long)), ("b.txt", None)] {
        let label = format!("{}/label", row_key(TREE, path));
        webcyclone_ui::testing::words_under_pointer(&mut window.rt, &label);
        let told = window.rt.help_tooltip().map(|(words, _)| words);
        assert_eq!(told, expected, "{path}");
    }
}

//! The tests of the menu of the text in the window (E19, ED-40, docs/decisions/0177): on `rune::Runtime` without a
//! screen.

use rune::{Key, Mods, Runtime, clipboard::MemoryClipboard};

use super::{
    copy, git,
    items::{THEMES, title_of},
    open_in, run,
    view::{MENU, SUBMENU, item_key, submenu_key},
};
use crate::{
    editor::{
        language, plugin,
        splits::commands::SHOW_IN_RIGHT_SPLIT,
        tests::{done, front_text, open, press, typed, until_text, window},
        view::{PAD_X, PAD_Y, text_key},
    },
    menus::{Line, Place},
    testing::{TestProject, click, press_keys, rect, select, settle, wait_until},
    window::State,
};

fn started() -> (TestProject, Runtime<State>, MemoryClipboard) {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.txt", "one\ntwo\nthree\n")
        .file("b.txt", "bee\n");
    let mut rt = window(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    open(&mut rt, "b.txt");
    open(&mut rt, "a.txt");
    (project, rt, clipboard)
}

/// The place of a character of the text in front, a little to the right of its left edge.
fn place_of(rt: &Runtime<State>, line: usize, character: usize) -> (f32, f32) {
    let front = rt.state.editor.front.expect("a tab in front");
    let [x, y, ..] = rect(rt, &text_key(front));
    let style = rt.state.code_font.style();
    let digit = rune::text::advance("0", style);
    (
        x + PAD_X + character as f32 * digit + 1.,
        y + PAD_Y + (line as f32 + 0.5) * style.line_px(),
    )
}

/// The right button at a place of the text.
fn right_click(rt: &mut Runtime<State>, line: usize, character: usize) {
    let (x, y) = place_of(rt, line, character);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
}

/// `Cut Copy | Go To(…)`: the titles, `—` between the groups, a submenu with its items.
fn lines(rt: &Runtime<State>) -> Vec<String> {
    let Some(open) = &rt.state.editor.parts.menu.open else {
        return Vec::new();
    };
    let lines = open.lines().iter().map(|line| match line {
        Line::Separator => "—".to_owned(),
        Line::Item(item) => item.title.clone(),
        Line::Submenu { name, lines, .. } => {
            let items = lines.iter().filter_map(|line| match line {
                Line::Item(item) => Some(item.title.as_str()),
                _ => None,
            });
            format!("{name}: {}", items.collect::<Vec<_>>().join(", "))
        }
    });
    lines.collect()
}

fn is_open(rt: &Runtime<State>) -> bool {
    rt.state.editor.parts.menu.open.is_some()
}

fn here(rt: &Runtime<State>) -> Place {
    let open = rt.state.editor.parts.menu.open.as_ref();
    open.unwrap().place().clone()
}

fn plain(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
}

#[test]
fn e19_the_right_button_opens_the_menu_of_the_text() {
    let (_project, mut rt, _) = started();
    right_click(&mut rt, 1, 1);
    let shown = lines(&rt);
    let expected = [
        "Show Context Actions",
        "—",
        "Cut",
        "Copy",
        "Paste",
        "—",
        "Find Usages",
        "go-to: Declaration, Implementation, Type Declaration, Super Method",
        "—",
        "Rename…",
        "—",
        "Open in Right Split",
        "open-in: Finder, Associated Application, File Path…, GitHub or GitLab",
    ];
    // The other parts of the editor add theirs between them.
    let mut left = shown.iter();
    for line in expected {
        assert!(left.any(|shown| shown == line), "{line} in {shown:?}");
    }
    assert!(
        shown.iter().any(|line| line == "Find in Files"),
        "{shown:?}"
    );
    // At the pointer, with the keys of the commands; the caret went to the place.
    let (x, y) = place_of(&rt, 1, 1);
    let menu = rect(&rt, MENU);
    assert!(
        (menu[0] - x).abs() < 1. && (menu[1] - y).abs() < 1.,
        "{menu:?}"
    );
    let copy = crate::testing::element_text(&rt, &item_key(plugin::COPY)).unwrap();
    assert!(copy.contains("⌘C"), "{copy}");
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, 5);
    // The editor knows of it: the status bar says the line.
    let status = rt.state.shell.status.document.as_ref();
    assert_eq!(
        status.map(|status| (status.line, status.column)),
        Some((2, 2))
    );
}

/// Every submenu has a title and only commands of the editors; an item that is in the menu is there once.
#[test]
fn e19_the_menu_names_what_there_is() {
    let (_project, mut rt, _) = started();
    for theme in &THEMES {
        let title = title_of(theme);
        assert!(title != theme.name && !title.contains('.'), "{title}");
        // Git ▸ has the commands of the plugin of git (G4), Local History ▸ its own (U18).
        let own = match theme.name {
            name if name == git::NAME => "git.",
            "local-history" => "local-history.",
            name if name == run::NAME => "runs.",
            _ => "editor.",
        };
        // The column of the authors is drawn by the editor (G16).
        let is_own = |id: &&str| id.starts_with(own) || *id == crate::editor::blame::ANNOTATE;
        assert!(theme.commands.iter().all(is_own));
    }
    right_click(&mut rt, 0, 0);
    let mut shown = lines(&rt);
    shown.retain(|line| line != "—");
    let all = shown.len();
    shown.sort();
    shown.dedup();
    assert_eq!(shown.len(), all, "{shown:?}");
}

/// A right click in the selection keeps it, so Copy takes it; the text has the focus afterwards.
#[test]
fn e19_an_item_works_on_the_selection_and_the_text_keeps_the_focus() {
    let (_project, mut rt, clipboard) = started();
    select(&mut rt, 4..7);
    right_click(&mut rt, 1, 1);
    click(&mut rt, &item_key(plugin::COPY));
    until_copied(&mut rt, &clipboard, "two");
    assert!(!is_open(&rt));
    typed(&mut rt, "2");
    assert_eq!(front_text(&rt), "one\n2\nthree\n");
    // Without a selection the caret is where the button was.
    right_click(&mut rt, 2, 0);
    click(&mut rt, &item_key(plugin::PASTE));
    until_text(&mut rt, "one\n2\ntwothree\n");
}

#[test]
fn e19_the_keys_go_through_the_menu_and_its_submenu() {
    let (_project, mut rt, _) = started();
    right_click(&mut rt, 1, 1);
    let caret = rt.state.editor.front().unwrap().edit.focus;
    plain(&mut rt, Key::Down);
    assert_eq!(here(&rt), Place::line(0));
    let lines_there = lines(&rt);
    let go_to = lines_there
        .iter()
        .position(|line| line.starts_with("go-to"));
    while here(&rt).at != go_to {
        plain(&mut rt, Key::Down);
    }
    assert!(rt.find(SUBMENU).is_none());
    plain(&mut rt, Key::Right);
    settle(&mut rt, 1);
    assert!(rt.find(SUBMENU).is_some());
    assert_eq!(here(&rt).open, [go_to.unwrap()]);
    assert_eq!(here(&rt).at, Some(0));
    // The submenu stands at the right of its line.
    let (menu, submenu) = (rect(&rt, MENU), rect(&rt, SUBMENU));
    let line = rect(&rt, &submenu_key("go-to"));
    assert!(submenu[0] >= line[0] + line[2], "{menu:?} {submenu:?}");
    assert!((submenu[1] - line[1]).abs() < 2., "{line:?} {submenu:?}");
    plain(&mut rt, Key::Left);
    assert!(is_open(&rt) && here(&rt).open.is_empty());
    // A letter is not for the text while the menu is open.
    plain(&mut rt, Key::Text("x".into()));
    assert!(is_open(&rt));
    plain(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(
        (tab.edit.focus, tab.edit.text.as_str()),
        (caret, "one\ntwo\nthree\n")
    );
}

/// The whole menu is in the window wherever the button is pressed. One that is higher than the window, here with the
/// programs of the person, scrolls, and the line that the keys choose comes into sight.
#[test]
fn e19_ed40_all_of_the_menu_can_be_reached() {
    let project = TestProject::new().file("a.txt", &"a line\n".repeat(40));
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    let (_, whole) = crate::window::SIZE;
    let is_inside = |rt: &Runtime<State>| {
        let [_, y, _, height] = rect(rt, MENU);
        assert!(y >= 7.9 && y + height <= whole - 7.9, "{y} {height}");
    };
    right_click(&mut rt, 20, 2);
    let [_, y, _, height] = rect(&rt, MENU);
    let (_, pointer) = place_of(&rt, 20, 2);
    assert!(
        pointer + height > whole,
        "it does not fit under the pointer"
    );
    assert!(
        y < pointer && y + height > pointer,
        "it goes up only so far"
    );
    is_inside(&rt);
    let ends = |rt: &Runtime<State>| {
        let open = rt.state.editor.parts.menu.open.as_ref().unwrap();
        let lines = open.lines();
        [lines.first(), lines.last()].map(|line| match line.unwrap() {
            Line::Item(item) => item_key(&item.command),
            Line::Submenu { name, .. } => submenu_key(name),
            Line::Separator => panic!("a menu begins and ends with a line"),
        })
    };
    let bottom = |rt: &Runtime<State>, key: &str| {
        let [_, y, _, height] = rect(rt, key);
        y + height
    };
    let [_, last] = ends(&rt);
    assert!(bottom(&rt, &last) <= whole - 8.);
    drop(rt);

    let tools = (0..30).map(|at| format!("[[tool]]\nname = \"Tool {at}\"\nprogram = \"true\"\n"));
    let file = project.paths().config_dir().join("external-tools.toml");
    std::fs::write(file, tools.collect::<String>()).unwrap();
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    wait_until(&mut rt, "the programs of the person", |s| {
        let items = super::view::items(s);
        items
            .iter()
            .filter(|item| item.title.starts_with("Tool "))
            .count()
            == 30
    });
    right_click(&mut rt, 20, 2);
    is_inside(&rt);
    let [first, last] = ends(&rt);
    assert!(bottom(&rt, &last) > whole, "it is out of sight at first");
    plain(&mut rt, Key::Up);
    settle(&mut rt, 60);
    assert!(is_open(&rt));
    assert!(
        bottom(&rt, &last) <= bottom(&rt, MENU),
        "Up goes to the last line"
    );
    plain(&mut rt, Key::Down);
    settle(&mut rt, 60);
    assert!(
        rect(&rt, &first)[1] >= rect(&rt, MENU)[1],
        "and Down to the first one"
    );
}

/// The submenu opens under the pointer and closes when it goes to another line; a press outside of both closes the menu
/// and is not lost, one in the submenu chooses.
#[test]
fn e19_the_pointer_opens_the_submenu() {
    let (_project, mut rt, _) = started();
    right_click(&mut rt, 0, 0);
    let to = |rt: &mut Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_move(x, y);
        settle(rt, 2);
    };
    to(&mut rt, &submenu_key("go-to"));
    assert!(rt.find(SUBMENU).is_some());
    let item = item_key(language::GO_TO_IMPLEMENTATION);
    to(&mut rt, &item);
    assert!(rt.find(SUBMENU).is_some(), "the pointer went into it");
    to(&mut rt, &item_key(plugin::COPY));
    assert!(rt.find(SUBMENU).is_none());
    to(&mut rt, &submenu_key("go-to"));
    click(&mut rt, &item);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));

    right_click(&mut rt, 0, 0);
    let front = rt.state.editor.front.unwrap();
    let [x, y, width, height] = rect(&rt, &crate::editor::scroll_key(front));
    let (x, y) = (x + width - 40., y + height - 20.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
}

/// In a split that the person does not work in the menu is about its text; Open in Right Split shows it beside.
#[test]
fn e19_e26_the_menu_is_of_the_split_under_the_pointer() {
    let (_project, mut rt, _) = started();
    done(&mut rt, crate::plugin::SPLIT_AND_MOVE_RIGHT);
    assert_eq!(rt.state.editor.groups_shown(), "[b.txt*] | [a.txt*!]");
    let left = rt.state.editor.named("b.txt").unwrap().id;
    let [x, y, ..] = rect(&rt, &text_key(left));
    rt.secondary_down(x + PAD_X + 1., y + PAD_Y + 5.);
    rt.secondary_up(x + PAD_X + 1., y + PAD_Y + 5.);
    settle(&mut rt, 2);
    assert!(is_open(&rt));
    assert_eq!(rt.state.editor.front, Some(left));
    click(&mut rt, &item_key(SHOW_IN_RIGHT_SPLIT));
    wait_until(&mut rt, "the file is in both splits", |s| {
        s.editor.groups_shown() == "[b.txt*] | [a.txt b.txt*!]"
    });
}

/// Another tab in front closes the menu: it was about the text that is gone.
#[test]
fn e19_another_tab_closes_the_menu() {
    let (_project, mut rt, _) = started();
    right_click(&mut rt, 0, 0);
    assert!(is_open(&rt));
    open(&mut rt, "b.txt");
    assert!(!is_open(&rt));
}

fn runs(rt: &mut Runtime<State>, command: &str) {
    done(rt, command);
}

fn copied(clipboard: &MemoryClipboard) -> Option<String> {
    clipboard.text().map(|text| text.to_string())
}

/// Waits for the clipboard to have a text: a key or an item of the menu runs its command on a thread of the core.
fn until_copied(rt: &mut Runtime<State>, clipboard: &MemoryClipboard, expected: &str) {
    let clipboard = clipboard.clone();
    wait_until(rt, expected, |_| {
        copied(&clipboard).as_deref() == Some(expected)
    });
}

const COMMIT: &str = "0123456789012345678901234567890123456789";

/// The project in a directory of a repository with a remote on GitHub.
fn repository(project: &TestProject) {
    let git = project.root().join(".git");
    std::fs::create_dir(&git).unwrap();
    std::fs::write(git.join("HEAD"), COMMIT).unwrap();
    let config = "[remote \"origin\"]\n\turl = git@github.com:owner/project.git\n";
    std::fs::write(git.join("config"), config).unwrap();
}

#[test]
fn e9_the_keys_copy_the_path_and_the_place() {
    let (project, mut rt, clipboard) = started();
    select(&mut rt, 5..5);
    press_keys(&mut rt, "cmd-shift-c");
    let file = project.root().join("a.txt");
    let file = file.canonicalize().unwrap();
    let there = clipboard.clone();
    wait_until(&mut rt, "the path", |_| copied(&there).is_some());
    let path = copied(&clipboard).unwrap();
    assert_eq!(std::path::Path::new(&path).canonicalize().unwrap(), file);
    press_keys(&mut rt, "alt-shift-cmd-c");
    until_copied(&mut rt, &clipboard, "a.txt:2");
    runs(&mut rt, copy::COPY_FILE_NAME);
    assert_eq!(copied(&clipboard).as_deref(), Some("a.txt"));
}

/// U35: Open In of the text: the file in the file manager, in the application of the system and on the page of its
/// repository with the lines of the selection; the keys show the directories above it, the nearest one chosen.
#[test]
fn u35_the_file_in_front_opens_outside() {
    let (project, mut rt, _) = started();
    runs(&mut rt, open_in::HOSTING);
    wait_until(&mut rt, "why there is no page", |s| {
        let note = s.editor.language.tools.note();
        note.is_some_and(|note| note.contains("repository"))
    });
    assert!(rt.take_url_requests().is_empty());

    runs(&mut rt, open_in::FINDER);
    wait_until(&mut rt, "the file manager", |_| {
        !project.revealed().is_empty()
    });
    assert!(project.revealed()[0].ends_with("a.txt"));
    runs(&mut rt, open_in::ASSOCIATED);
    wait_until(&mut rt, "the application", |_| {
        !project.opened_outside().is_empty()
    });
    assert!(project.opened_outside()[0].ends_with("a.txt"));

    press_keys(&mut rt, "alt-cmd-f12");
    wait_until(&mut rt, "the directories", |s| {
        s.editor.parts.menu.open.is_some()
    });
    let shown = lines(&rt);
    let root = project.root().file_name().unwrap().to_string_lossy();
    assert_eq!(shown[..2], ["a.txt".to_owned(), root.into_owned()]);
    assert_eq!(here(&rt).at, Some(1));
    plain(&mut rt, Key::Enter);
    wait_until(&mut rt, "the directory", |_| {
        project.opened_outside().len() == 2
    });
    assert!(project.opened_outside()[1].is_dir());
    assert!(!is_open(&rt));

    repository(&project);
    select(&mut rt, 4..12);
    runs(&mut rt, open_in::HOSTING);
    let link = format!("https://github.com/owner/project/blob/{COMMIT}/a.txt#L2-L3");
    let mut asked = Vec::new();
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while asked.is_empty() {
        assert!(std::time::Instant::now() < deadline, "no page");
        settle(&mut rt, 1);
        asked = rt.take_url_requests();
    }
    assert_eq!(asked, [link]);
}

/// The list has a row for each way there is for the file, with what it copies; Enter copies the first one.
#[test]
fn e9_the_list_shows_what_each_way_copies() {
    let (project, mut rt, clipboard) = started();
    select(&mut rt, 4..12);
    let opened = |rt: &mut Runtime<State>| -> Vec<(String, String)> {
        runs(rt, copy::COPY_PATH_OR_REFERENCE);
        wait_until(rt, "the list", |s| s.editor.parts.menu.open.is_some());
        settle(rt, 2);
        let open = rt.state.editor.parts.menu.open.as_ref().unwrap();
        let items = open.lines().iter().map(|line| match line {
            Line::Item(item) => (item.title.clone(), item.detail.clone().unwrap()),
            _ => panic!("only items"),
        });
        items.collect()
    };
    let titles = |items: &[(String, String)]| -> Vec<String> {
        items.iter().map(|(title, _)| title.clone()).collect()
    };
    let without = opened(&mut rt);
    let expected = [
        "Absolute Path",
        "File Name",
        "Path From Content Root",
        "Path With Line Number",
    ];
    assert_eq!(titles(&without), expected, "no repository");
    plain(&mut rt, Key::Enter);
    until_copied(&mut rt, &clipboard, &without[0].1);
    assert!(!is_open(&rt));

    repository(&project);
    let with = opened(&mut rt);
    let link = format!("https://github.com/owner/project/blob/{COMMIT}/a.txt#L2-L3");
    assert_eq!(titles(&with)[3], "Path From Repository Root");
    assert_eq!(with[5], ("GitHub Link".to_owned(), link.clone()));
    // At the caret, and the text did not change.
    let front = rt.state.editor.front.unwrap();
    let (menu, text) = (rect(&rt, MENU), rect(&rt, &text_key(front)));
    assert!(menu[0] >= text[0] && menu[1] > text[1], "{menu:?} {text:?}");
    click(&mut rt, &item_key(copy::COPY_HOSTING_LINK));
    until_copied(&mut rt, &clipboard, &link);
    assert_eq!(front_text(&rt), "one\ntwo\nthree\n");
}

/// Without a repository the commands that need one say so at the caret and leave the clipboard as it is.
#[test]
fn e9_a_way_that_there_is_not_says_so() {
    let (_project, mut rt, clipboard) = started();
    runs(&mut rt, copy::COPY_FILE_NAME);
    for command in [
        copy::COPY_PATH_FROM_REPOSITORY_ROOT,
        copy::COPY_HOSTING_LINK,
    ] {
        rt.update(|s, _| crate::editor::language::tools::say(&mut s.editor, String::new()));
        runs(&mut rt, command);
        wait_until(&mut rt, "a note", |s| {
            let note = s.editor.language.tools.note();
            note.is_some_and(|note| note.contains("repository"))
        });
        assert_eq!(copied(&clipboard).as_deref(), Some("a.txt"));
    }
}

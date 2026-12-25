//! N9: the window Find in Files as the reference has it: its parts, its rows, the masks and the scopes, the code of the
//! chosen line, its place, the way to the tool window Find.

use rune::Runtime;
use webcyclone_core::{
    SearchUpdate,
    api::{
        commands::Argument,
        search::{SearchKind, SearchOptions},
    },
};
use webcyclone_ui::{
    State,
    editor::language::windows::FIND_WINDOW,
    find_in_files::{
        CARD, DIRECTORY_FIELD, IN_DIRECTORY, IN_PROJECT, LINES, MASK_FIELD, MASK_ON, MATCH_CASE,
        PREVIEW, QUERY, REGEX, STATUS, Scope, TO_FIND_WINDOW, TOP, WHOLE_WORDS, row_key,
    },
    plugin::{FIND_IN_FILES, NOTHING_FOR_FIND_WINDOW, OPEN_IN_FIND_WINDOW},
    testing::{
        element, element_text, open_file, press_keys, select, settle, type_text, wait_until,
    },
};

use super::{NEEDLES, Window, searching, window};

const TREE: &str = "project-tree.project";

fn right([x, _, width, _]: [f32; 4]) -> f32 {
    x + width
}

fn bottom([_, y, _, height]: [f32; 4]) -> f32 {
    y + height
}

fn middle([x, y, width, height]: [f32; 4]) -> (f32, f32) {
    (x + width / 2., y + height / 2.)
}

/// Drags with the left button.
pub(super) fn drag(rt: &mut Runtime<State>, (x, y): (f32, f32), (dx, dy): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.frame(1. / 60.);
    for step in 1..=4 {
        let part = step as f32 / 4.;
        rt.pointer_move(x + dx * part, y + dy * part);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x + dx, y + dy);
    settle(rt, 40);
}

/// Where the editor is: the file in front, the line and the column of the caret, from 0.
fn place(s: &State) -> Option<(String, usize, usize)> {
    let tab = s.editor.front()?;
    let start = tab.edit.text[..tab.edit.focus]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    Some((tab.name.clone(), tab.caret_line, tab.edit.focus - start))
}

/// The order of the parts is the one of the reference, from the top: the title with the counter, the masks on the right;
/// the query with its switches inside of it on the right; where to look; the lines; the code, bigger than the list; Open
/// in Find Window at the bottom on the right.
#[test]
fn n9_the_parts_of_the_window_are_in_the_order_of_the_reference() {
    let mut window = searching("needle");
    settle(&mut window.rt, 40);
    let rects = [CARD, TOP, STATUS, MASK_ON, MASK_FIELD, QUERY].map(|key| window.rect(key));
    let [card, top, status, mask_on, mask, query] = rects;
    assert_eq!(window.status(), "5 matches in 4 files");
    assert!(status[0] > top[0] + 40. && right(status) <= right(top));
    assert!(mask_on[0] >= right(top) && mask[0] >= right(mask_on));
    assert!(mask[0] > middle(card).0, "on the right: {mask:?}");
    assert!(query[1] >= bottom(top), "{query:?} {top:?}");
    let switches = [MATCH_CASE, WHOLE_WORDS, REGEX].map(|key| window.rect(key));
    let [case, words, regex] = switches;
    assert!(right(query) <= case[0] && right(case) <= words[0] && right(words) <= regex[0]);
    assert!(right(card) - right(regex) < 30., "inside of the field");
    for switch in switches {
        assert!(
            (middle(switch).1 - middle(query).1).abs() < 2.,
            "{switch:?}"
        );
    }
    let rects = [IN_PROJECT, IN_DIRECTORY, LINES, PREVIEW, TO_FIND_WINDOW];
    let [project, directory, lines, preview, button] = rects.map(|key| window.rect(key));
    assert!(project[1] >= bottom(query) && right(project) <= directory[0]);
    assert!(lines[1] >= bottom(project));
    assert!(preview[1] >= bottom(lines));
    assert!(preview[3] > lines[3], "{preview:?} {lines:?}");
    assert!(button[1] >= bottom(preview) && bottom(button) <= bottom(card));
    assert!(button[0] > middle(card).0, "on the right: {button:?}");
}

/// A row for each line, without rows of files: its code on the left, the file and the number of the line on the right.
#[test]
fn n9_a_row_is_its_line_with_the_file_and_the_number_on_the_right() {
    let window = searching("needle");
    assert_eq!(window.lines(), NEEDLES);
    let places = [
        "guide.md:3",
        "guide.md:4",
        "MainMenu.tsx:2",
        "long.ts:251",
        "main.ts:2",
    ];
    for (index, says) in places.into_iter().enumerate() {
        let row = window.rect(&row_key(index));
        let place = window.rect(&format!("{}-place", row_key(index)));
        assert!(place[0] > middle(row).0 && right(place) <= right(row));
        let read = window.says(&row_key(index)).unwrap();
        assert!(read.ends_with(says), "{read}");
        let row = element(&window.rt, &row_key(index));
        let is_selected = row.test_id.as_deref();
        assert_eq!(
            is_selected == Some(webcyclone_view_api::SELECTED),
            index == 0,
            "{index}"
        );
    }
    let row = element_text(&window.rt, &row_key(0)).unwrap();
    assert!(row.contains("A NEEDLE in the guide."), "{row}");
}

/// The switches work by a press and by the keys that the search in the file has.
#[test]
fn n9_the_switches_look_again() {
    let mut window = searching("needle");
    window.click(MATCH_CASE);
    assert_eq!(window.lines().len(), 4, "{:?}", window.lines());
    window.press("alt-c");
    assert_eq!(window.lines(), NEEDLES);
    window.press("cmd-a");
    window.write("line25");
    assert!(window.lines().len() > 5);
    window.press("alt-w");
    assert_eq!(window.lines(), ["src/long.ts:26 const line25 = 25;"]);
    window.press("alt-w alt-x cmd-a");
    window.write("line2(49|51) ");
    assert_eq!(
        window.lines(),
        [
            "src/long.ts:250 const line249 = 249;",
            "src/long.ts:252 const line251 = 251;"
        ]
    );
    window.press("cmd-a");
    window.write("line(");
    assert!(window.lines().is_empty());
    let says = window.status();
    assert!(says.starts_with("The search did not work: "), "{says}");
    assert_eq!(window.focused().as_deref(), Some(QUERY));
}

/// The mask works while its box is checked; unchecked, its text stays for the next time.
#[test]
fn n9_the_masks_work_while_their_box_is_checked() {
    let mut window = searching("needle");
    window.click(MASK_ON);
    assert_eq!(window.focused().as_deref(), Some(MASK_FIELD));
    window.write("*.ts");
    assert_eq!(window.lines(), NEEDLES[3..]);
    window.write(", *.md, !long.ts");
    assert_eq!(window.lines(), [NEEDLES[0], NEEDLES[1], NEEDLES[4]]);
    window.click(MASK_ON);
    assert_eq!(window.lines(), NEEDLES);
    assert_eq!(window.focused().as_deref(), Some(QUERY));
    assert_eq!(window.dialog().mask.text, "*.ts, *.md, !long.ts");
    window.click(MASK_ON);
    assert_eq!(window.lines().len(), 3);
}

/// The project by default; a directory with its field, whose text stays.
#[test]
fn n9_the_scope_is_the_project_or_a_directory() {
    let mut window = searching("needle");
    assert!(window.rt.find(DIRECTORY_FIELD).is_none());
    window.click(IN_DIRECTORY);
    assert_eq!(window.focused().as_deref(), Some(DIRECTORY_FIELD));
    window.write("docs");
    assert_eq!(window.lines(), NEEDLES[..2]);
    window.click(IN_PROJECT);
    assert_eq!(window.lines(), NEEDLES);
    assert!(window.rt.find(DIRECTORY_FIELD).is_none());
    window.click(IN_DIRECTORY);
    assert_eq!(window.lines(), NEEDLES[..2]);
}

/// UI-68: ⌘⇧F on a directory of the window Project looks in it at once, on the root in the project; a file leaves the
/// scope as it was. The item of the menu does the same with the directory of a file.
#[test]
fn n9_ui68_the_chosen_directory_of_the_project_is_where_to_look() {
    let mut window = window();
    wait_until(&mut window.rt, "the window Project", |s| {
        s.tool_windows.rows(TREE).len() > 3
    });
    let mut look_from = |path: &str| {
        let row = webcyclone_ui::tool_windows::row_key(TREE, path);
        window.click(&row);
        settle(&mut window.rt, 2);
        window.open();
        let dialog = window.dialog();
        let found = (dialog.scope, dialog.directory.text.clone());
        window.press("escape");
        found
    };
    assert_eq!(look_from("docs"), (Scope::Directory, "docs".into()));
    assert_eq!(look_from(".gitignore"), (Scope::Directory, "docs".into()));
    assert_eq!(look_from("src"), (Scope::Directory, "src".into()));
    let root = webcyclone_ui::tool_windows::row_key(TREE, "");
    assert!(window.rt.find(&root).is_some(), "the root has a row");
    let mut in_directory = |element: &str| {
        let arguments = vec![Argument::new("element", element)];
        window.execute("project-tree.find-in-directory", arguments);
        wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
        let dialog = window.dialog();
        let found = (dialog.scope, dialog.directory.text.clone());
        window.press("escape");
        found
    };
    assert_eq!(
        in_directory("docs/guide.md"),
        (Scope::Directory, "docs".into())
    );
    assert_eq!(in_directory("src"), (Scope::Directory, "src".into()));
    assert_eq!(in_directory("").0, Scope::Project);
}

/// The code of the chosen line under the name of its file: its line in sight, what was found marked.
#[test]
fn n9_the_code_of_the_chosen_line_is_below() {
    let mut window = searching("needle");
    let title = format!("{PREVIEW}-title");
    assert_eq!(window.says(&title).as_deref(), Some("guide.md docs"));
    window.press("down down down");
    assert_eq!(window.says(&title).as_deref(), Some("long.ts src"));
    let preview = window.dialog().preview();
    assert_eq!(preview.place(), Some(("src/long.ts", 250)));
    assert_eq!(preview.marked(), ["needle"]);
    // The line came to the middle, and it is painted.
    settle(&mut window.rt, 30);
    let band = window.rect(&format!("{PREVIEW}-line"));
    let code = window.rect(PREVIEW);
    assert!(
        band[1] > code[1] && bottom(band) < bottom(code),
        "{band:?} in {code:?}"
    );
    window.press("up up up up");
    assert_eq!(window.dialog().selected(), Some(0), "it stops at the end");
    window.press("pagedown");
    assert_eq!(window.dialog().selected(), Some(4));
}

/// A press chooses a line and leaves the focus in the query; a double press and Enter open it.
#[test]
fn n9_a_line_opens_at_its_place() {
    let mut window = searching("needle");
    window.click(&row_key(3));
    assert_eq!(window.dialog().selected(), Some(3));
    assert_eq!(window.focused().as_deref(), Some(QUERY));
    window.press("enter");
    assert!(!window.dialog().is_open);
    wait_until(&mut window.rt, "the place", |s| {
        place(s) == Some(("src/long.ts".into(), 250, 17))
    });

    window.open();
    let (x, y) = middle(window.rect(&row_key(4)));
    for _ in 0..2 {
        window.rt.pointer_down(x, y);
        window.rt.pointer_up(x, y);
        window.rt.frame(1. / 60.);
    }
    assert!(!window.dialog().is_open);
    wait_until(&mut window.rt, "the other place", |s| {
        place(s) == Some(("src/main.ts".into(), 1, 11))
    });
}

/// The mouse moves the window by its top row, inside of the window of the project; the focus stays in the query. Closed
/// and opened again, it is where it was left.
#[test]
fn n9_the_window_moves_by_its_top_row_and_stays_inside() {
    let mut window = searching("needle");
    settle(&mut window.rt, 40);
    let [x, y, width, height] = window.rect(CARD);
    let (room, tall) = webcyclone_ui::window::SIZE;
    assert!((x * 2. + width - room).abs() <= 2., "in the middle: {x}");
    let title = |window: &Window| {
        let top = window.rect(TOP);
        (top[0] + 20., middle(top).1)
    };
    let at = title(&window);
    drag(&mut window.rt, at, (-60., 20.));
    let moved = window.rect(CARD);
    assert!((moved[0] - (x - 60.)).abs() < 1., "{moved:?} from {x}");
    assert!((moved[1] - (y + 20.)).abs() < 1., "{moved:?} from {y}");
    assert_eq!(window.focused().as_deref(), Some(QUERY));

    // Not by the fields.
    let at = middle(window.rect(QUERY));
    drag(&mut window.rt, at, (60., 60.));
    assert_eq!(window.rect(CARD), moved);

    window.press("escape");
    window.open();
    settle(&mut window.rt, 40);
    assert_eq!(window.rect(CARD), moved, "where it was left");

    let at = title(&window);
    drag(&mut window.rt, at, (-5000., -5000.));
    assert_eq!(window.rect(CARD)[..2], [0., 0.]);
    let at = title(&window);
    drag(&mut window.rt, at, (5000., 5000.));
    let corner = window.rect(CARD);
    assert!((right(corner) - room).abs() < 1., "{corner:?}");
    assert!((corner[1] + height - tall).abs() < 1., "{corner:?}");
}

/// Open in Find Window, by its button, by ⌘↩ and by ⌥F7: the lines are in the tool window by their files, which has the
/// focus with the first line chosen; Enter there opens it.
#[test]
fn n9_ui21_open_in_find_window_shows_the_lines_by_files() {
    let expected = [
        "5 matches of “needle” in 4 files",
        "docs/guide.md",
        "A NEEDLE in the guide.",
        "needle again",
        "src/components/MainMenu.tsx",
        "export function menu() { return 'needle'; }",
        "src/long.ts",
        "const line250 = 'needle';",
        "src/main.ts",
        "menu(); // needle",
    ];
    let mut window = searching("needle");
    let chosen =
        |s: &State| s.tool_windows.selected_element(FIND_WINDOW).as_deref() == Some("1/usage:0");
    for way in ["the button", "cmd-enter", "alt-f7"] {
        if !window.dialog().is_open {
            window.open();
        }
        match way {
            "the button" => window.click(TO_FIND_WINDOW),
            keys => window.press(keys),
        }
        assert!(!window.dialog().is_open, "{way}");
        wait_until(&mut window.rt, way, |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            rows.len() == expected.len() && !rows.iter().any(|row| row.trim() == "…")
        });
        assert_eq!(window.rows(FIND_WINDOW), expected);
        wait_until(&mut window.rt, "the first line is chosen", |s| {
            chosen(s) && s.shell.places.has_focus(FIND_WINDOW)
        });
        settle(&mut window.rt, 2);
        // The next way finds another line chosen: it chooses the first one again.
        press_keys(&mut window.rt, "down");
        assert!(!chosen(&window.rt.state));
    }
    press_keys(&mut window.rt, "enter");
    wait_until(&mut window.rt, "the line", |s| {
        place(s) == Some(("docs/guide.md".into(), 3, 0))
    });
}

/// Open in Find Window with Find in Files closed looks for the last query again, with what changed since; before any
/// search it says that there is none.
#[test]
fn n9_ui21_open_in_find_window_of_a_closed_window() {
    let mut window = window();
    window.execute(OPEN_IN_FIND_WINDOW, Vec::new());
    wait_until(&mut window.rt, "it says that there is no search", |s| {
        let mut shown = s.shell.cards.notifications.iter();
        shown.any(|shown| shown.id == NOTHING_FOR_FIND_WINDOW)
    });
    assert!(window.rows(FIND_WINDOW).is_empty());

    window.open();
    window.write("needle again");
    window.press("escape");
    std::fs::write(
        window.project.root().join("src/again.ts"),
        "// needle again\n",
    )
    .unwrap();
    let root = window.project.root().to_owned();
    let project = window.rt.state.project.as_ref().unwrap();
    project.watcher.saw(&root.join("src/again.ts"), true);
    // The list of the files, which the search of the text goes through, has it a moment later.
    let search = project.services.search.clone();
    wait_until(&mut window.rt, "the search knows the file", |_| {
        let options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        let run = search.start(SearchKind::Files, "again.ts", 10, &options);
        let mut run = run.unwrap();
        futures_lite::future::block_on(async {
            while let Some(update) = run.next().await {
                if matches!(&update, SearchUpdate::Results { results, .. } if !results.is_empty()) {
                    return true;
                }
            }
            false
        })
    });
    window.execute(OPEN_IN_FIND_WINDOW, Vec::new());
    wait_until(&mut window.rt, "the new line too", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.len() == 5 && !rows.iter().any(|row| row.trim() == "…")
    });
    assert_eq!(
        window.rows(FIND_WINDOW),
        [
            "2 matches of “needle again” in 2 files",
            "docs/guide.md",
            "needle again",
            "src/again.ts",
            "// needle again",
        ]
    );
    assert!(!window.dialog().is_open);
}

/// The command says where to look, for the plugins and the agents: from the root of the project.
#[test]
fn n9_the_command_takes_a_directory() {
    let mut window = window();
    let docs = vec![Argument::new("directory", "docs")];
    window.execute(FIND_IN_FILES, docs);
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    window.write("needle");
    assert_eq!(window.lines(), NEEDLES[..2]);
    window.execute(FIND_IN_FILES, vec![Argument::new("directory", "")]);
    wait_until(&mut window.rt, "the whole project", |s| {
        s.find_in_files.scope == Scope::Project
    });
    window.ended();
    assert_eq!(window.lines(), NEEDLES);
}

/// The lines have what is not saved, as every search of the core does.
#[test]
fn n9_a_text_that_is_not_saved_is_found() {
    let project = super::project().settings("[editor]\nautosave = false\n");
    let mut window = super::window_of(project);
    open_file(&mut window.rt, "src/main.ts");
    select(&mut window.rt, 0..0);
    type_text(&mut window.rt, "unsaved ");
    window.open();
    window.write("unsaved import");
    wait_until(&mut window.rt, "the line", |s| {
        s.find_in_files.live().shown().lines.len() == 1
    });
}

//! The window Commit on Rune (RS-2, GIT-2, UI-27) with the state of the plugin made by the test and a shelf of the test:
//! what `main` checks of the views of GPUI (`crates/app/tests/builtin/git/commit_window.rs` and `commit_view.rs`), and
//! what the rows of this one draw.

mod checks;
mod elsewhere;
mod lists;
mod message;
mod new_files;
mod patch;
mod rollback;
mod shelved;

use std::{collections::BTreeMap, sync::Mutex};

use jiff::{Timestamp, tz::TimeZone};
use rune::{ElementInfo, Key, Runtime};
use webcyclone_plugin_api::{BoxFuture, texts::Message, themes::ColorRole};

use super::*;
use crate::{
    commit::{
        COLLAPSE_ALL, COMMIT, COMMIT_AND_PUSH, Change, DROP_SHELVED, EXPAND_ALL,
        GROUP_BY_DIRECTORY, JUMP_TO_SOURCE, Kind, LastCommit, REFRESH, ROLLBACK,
        SELECT_OPENED_FILE, SHELVE, SHOW_COMMIT_DIFF, SHOW_IGNORED, SHOW_SHELVED_DIFF,
        ShelfRequest, TOGGLE_AMEND, UNSHELVE, UNSHELVE_AND_DROP,
        amended::CHOOSE,
        commands::{CHANGES_KEY, SHELF_KEY},
        message::HISTORY,
        selected::SHOW_HISTORY,
    },
    failure::{Failure, Reason},
    merge::commands::RESOLVE,
    repository::Operation,
    shelf::{ShelvedEntry, ShelvedFile, ShelvedKind, ShelvedState},
    views::testing::{
        FakeHost, SIZE, Stage, click, double_click, element, focus, found, is_checked, is_off,
        is_selected, label, pictures_in, press, right_click, rows_of, settle, stage_of, wait_until,
        words_of,
    },
};

/// A shelf of the test: its entries and their files, and how often each was read.
#[derive(Default)]
struct TestShelf {
    entries: Mutex<Option<Vec<ShelvedEntry>>>,
    files: BTreeMap<String, Vec<ShelvedFile>>,
    problem: Option<String>,
    read: Mutex<Vec<String>>,
}

impl ShelfSource for TestShelf {
    fn entries(&self) -> BoxFuture<'static, Result<Option<Vec<ShelvedEntry>>, String>> {
        self.read.lock().unwrap().push("the entries".into());
        let entries = match &self.problem {
            Some(problem) => Err(problem.clone()),
            None => Ok(self.entries.lock().unwrap().clone()),
        };
        Box::pin(async move { entries })
    }

    fn files(&self, id: &str) -> BoxFuture<'static, Result<Vec<ShelvedFile>, String>> {
        self.read.lock().unwrap().push(id.to_owned());
        let files = self.files.get(id).cloned().unwrap_or_default();
        Box::pin(async move { Ok(files) })
    }
}

fn shelved(id: &str, message: &str, branch: &str, time: i64) -> ShelvedEntry {
    ShelvedEntry {
        id: id.into(),
        message: message.into(),
        branch: Some(branch.into()),
        time,
        state: ShelvedState::Shelved,
    }
}

/// Two shelved entries, the newest first: the second has an untracked file.
fn two_shelved() -> TestShelf {
    let file = |path: &str, kind: ShelvedKind, commit: &str| ShelvedFile {
        path: path.into(),
        old_path: None,
        kind,
        commit: commit.into(),
    };
    TestShelf {
        entries: Mutex::new(Some(vec![
            shelved("aaaa", "Before the release", "main", 1_766_150_000),
            shelved(
                "bbbb",
                "WIP: 1a2b3c4 Fix the parser",
                "feature/a",
                1_766_000_000,
            ),
        ])),
        files: BTreeMap::from([
            (
                "aaaa".to_owned(),
                vec![
                    file("src/core/a.ts", ShelvedKind::Modified, "aaaa"),
                    file("README.md", ShelvedKind::Deleted, "aaaa"),
                ],
            ),
            (
                "bbbb".to_owned(),
                vec![file("notes.txt", ShelvedKind::Untracked, "cccc")],
            ),
        ]),
        ..TestShelf::default()
    }
}

fn change(path: &str, kind: Kind) -> Change {
    Change {
        path: path.into(),
        in_project: path.into(),
        kind,
    }
}

fn changes() -> Vec<Change> {
    let from = "lib/old.ts".to_owned();
    vec![
        change("src/core/b.ts", Kind::Modified),
        change("README.md", Kind::Deleted),
        change("lib/new.ts", Kind::Renamed { from }),
        change("notes.txt", Kind::Untracked),
    ]
}

/// The window Commit of a state and of a shelf on the stage, with the focus in the list of its tab in front.
struct Opened {
    rt: Runtime<Stage>,
    core: Rc<Core>,
    host: Rc<FakeHost>,
}

fn open(commit: &Arc<Commit>, shelf: TestShelf) -> Opened {
    open_with(commit, Arc::new(shelf))
}

fn open_with(commit: &Arc<Commit>, shelf: Arc<TestShelf>) -> Opened {
    open_in(commit, shelf, false)
}

/// The same in a light or in a dark theme.
fn open_in(commit: &Arc<Commit>, shelf: Arc<TestShelf>, dark: bool) -> Opened {
    open_of(commit, shelf, dark, SIZE)
}

fn open_of(commit: &Arc<Commit>, shelf: Arc<TestShelf>, dark: bool, size: (f32, f32)) -> Opened {
    let window = CommitWindow::new(commit.clone(), shelf);
    let core = window.core.clone();
    let (mut rt, host) = stage_of(Rc::new(window), size, dark);
    // The words of when do not depend on the machine.
    core.shelf.borrow_mut().zone = Some(TimeZone::UTC);
    core.touch();
    let read = core.clone();
    wait_until(&mut rt, "the shelf is read", |_| {
        !matches!(read.shelf.borrow().entries, shelf::Entries::Reading)
    });
    let list = core.focus_key();
    focus(&mut rt, list);
    Opened { rt, core, host }
}

/// The key of the flag of a row, by the key of the row.
fn flag_of(row: &str) -> String {
    row.replacen("commit-row", "commit-check", 1)
}

impl Opened {
    /// The plugin changed its state: the window draws it.
    fn settle(&mut self) {
        settle(&mut self.rt, 3);
    }

    fn press(&mut self, key: Key) {
        press(&mut self.rt, key);
    }

    fn space(&mut self) {
        self.press(Key::Text(" ".into()));
    }

    /// What a person sees of the tab of the changes, in a line.
    fn describe(&self) -> String {
        let mut state = self.core.commit.lock();
        let rows = state.rows();
        let cursor = state.cursor.clone().unwrap_or_default();
        format!("{} of {} at {cursor:?}", rows.chosen, rows.total)
    }

    fn cursor(&self) -> Option<String> {
        self.core.commit.lock().cursor.clone()
    }

    fn selected(&self) -> Option<String> {
        self.core.shelf.borrow().selected.clone()
    }

    fn rows(&self, list: &str) -> Vec<ElementInfo> {
        rows_of(&self.rt, list)
    }

    /// The same rows as they read, one a line: two spaces for each level, the flag, the texts from the left.
    fn drawn(&self, list: &str) -> Vec<String> {
        let line = |row: ElementInfo| {
            let texts = words_of(&self.rt, &row);
            let key = row.key.as_deref().unwrap_or_default();
            let flag = match is_checked(&self.rt, &flag_of(key)).as_deref() {
                Some("checked") => "[x] ",
                Some("unchecked") => "[ ] ",
                Some("mixed") => "[-] ",
                _ => "",
            };
            let indent = "  ".repeat(row.level.unwrap_or(1) as usize - 1);
            format!("{indent}{flag}{}", texts.join(" · "))
        };
        self.rows(list).into_iter().map(line).collect()
    }

    /// The row whose place says that it is selected.
    fn plate(&self, list: &str) -> Option<String> {
        let rows = self.rows(list).into_iter();
        let mut selected = rows.filter(|row| {
            let key = row.key.as_deref().unwrap_or_default();
            is_selected(&self.rt, key)
        });
        let row = selected.next()?.label;
        assert!(selected.next().is_none(), "one row is selected");
        row
    }
}

/// UI-27 (decision 58): the changes are a list by default — the name in the color of its state, its directory muted
/// beside it, a renamed file with where it came from — with the groups and how many files they have; the readers of
/// the screen hear the state and the directory of each row. Grouped by directory, the tree of before.
#[test]
fn rs2_ui27_the_list_has_the_name_the_directory_and_the_state() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    assert_eq!(
        window.drawn(CHANGES),
        [
            "[x] Changes · 3 files",
            "  [x] README.md",
            "  [x] b.ts · src/core",
            "  [x] new.ts · lib  from lib/old.ts",
            "[ ] Unversioned Files · 1 file",
            "  [ ] notes.txt",
        ]
    );
    let spoken: Vec<(Option<String>, Option<String>)> = window
        .rows(CHANGES)
        .into_iter()
        .map(|row| (row.label, row.description))
        .collect();
    let said =
        |label: &str, description: &str| (Some(label.to_owned()), Some(description.to_owned()));
    assert_eq!(spoken[0], (Some("Changes".to_owned()), None));
    assert_eq!(spoken[1], said("README.md", "Deleted"));
    assert_eq!(spoken[2], said("b.ts", "Modified, src/core"));
    assert_eq!(spoken[5], said("notes.txt", "Not in git"));
    commit.set_grouped(true);
    window.settle();
    assert_eq!(
        window.drawn(CHANGES),
        [
            "[x] Changes · 3 files",
            "  [x] lib/ · 1 file",
            "    [x] new.ts · from lib/old.ts",
            "  [x] src/core/ · 1 file",
            "    [x] b.ts",
            "  [x] README.md",
            "[ ] Unversioned Files · 1 file",
            "  [ ] notes.txt",
        ]
    );
}

/// GT-154: the files with conflicts are over the changes, with the words that open the window Conflicts; Enter on such a
/// file opens it too, on another one its difference.
#[test]
fn g20_gt154_the_conflicts_over_the_changes() {
    let commit = Commit::new();
    commit.set_changes(vec![
        change("src/a.ts", Kind::Conflicted),
        change("src/b.ts", Kind::Modified),
    ]);
    let mut window = open(&commit, TestShelf::default());
    assert_eq!(
        window.drawn(CHANGES),
        [
            "[x] Merge Conflicts · 1 file · Resolve",
            "  [x] a.ts · src",
            "[x] Changes · 1 file",
            "  [x] b.ts · src",
        ]
    );
    click(&mut window.rt, RESOLVE_KEY);
    assert_eq!(window.host.take_ran(), [RESOLVE]);
    for (file, command) in [("src/a.ts", RESOLVE), ("src/b.ts", SHOW_COMMIT_DIFF)] {
        commit.set_cursor(Some(format!("file:{file}")));
        focus(&mut window.rt, CHANGES);
        press(&mut window.rt, Key::Enter);
        assert_eq!(window.host.take_ran(), [command], "{file}");
    }
}

/// UI-27: the name of a file has the color of its state, the directory beside it is muted, the count under the list says
/// how many are chosen.
#[test]
fn rs2_ui27_the_colors_of_the_states_and_the_count() {
    let kinds = [
        (Kind::Added, ColorRole::VcsAdded),
        (Kind::Modified, ColorRole::VcsModified),
        (Kind::Deleted, ColorRole::VcsDeleted),
        (
            Kind::Renamed {
                from: "old.ts".into(),
            },
            ColorRole::VcsRenamed,
        ),
        (Kind::Untracked, ColorRole::VcsUntracked),
        (Kind::Conflicted, ColorRole::VcsConflicted),
    ];
    let commit = Commit::new();
    let named = |at: usize| format!("dir/f{at}.ts");
    let changes = kinds.iter().enumerate();
    commit.set_changes(
        changes
            .map(|(at, (kind, _))| change(&named(at), kind.clone()))
            .collect(),
    );
    let window = open(&commit, TestShelf::default());
    let look = Look::standard(false);
    let elements = window.rt.elements();
    let color_of = |row: &str, text: &str| {
        let own = format!("{}/", element(&window.rt, row).path);
        let mut inside = elements
            .iter()
            .filter(|element| element.path.starts_with(&own));
        let found = inside.find(|element| element.text.as_deref() == Some(text));
        found.expect("the text is drawn").text_color
    };
    for (at, (kind, role)) in kinds.iter().enumerate() {
        let row = change_key(&format!("file:{}", named(at)));
        let color = color_of(&row, &format!("f{at}.ts"));
        assert_eq!(color, Some(look.color(*role)), "{kind:?}");
        if !matches!(kind, Kind::Renamed { .. }) {
            assert_eq!(color_of(&row, "dir"), Some(look.muted()), "{kind:?}");
        }
    }
    let count = label(&window.rt, "commit-count");
    assert_eq!(count.as_deref(), Some("5 of 6 files chosen"));
}

/// UI-27, UI-4: every button of the strip runs its command of the registry; what cannot be done now is gray —
/// Rollback without a tracked change under the selected row, Show Diff without a file; Group by Directory is pressed
/// while the changes are grouped. The strip is a toolbar for the readers of the screen.
#[test]
fn rs2_ui27_ui4_the_strip_runs_its_commands_and_grays_what_cannot_be_done() {
    let commit = Commit::new();
    let mut window = open(&commit, TestShelf::default());
    assert!(is_off(&window.rt, REFRESH), "no repository was found yet");
    assert!(is_off(&window.rt, EXPAND_ALL), "there are no changes yet");
    commit.set_changes(changes());
    window.settle();
    assert!(is_off(&window.rt, ROLLBACK), "no row is selected");
    assert!(is_off(&window.rt, SHOW_COMMIT_DIFF));
    assert!(!is_off(&window.rt, REFRESH));
    assert!(!is_off(&window.rt, SHELVE));
    // The untracked file: nothing to roll back.
    commit.set_cursor(Some("file:notes.txt".into()));
    window.settle();
    assert!(is_off(&window.rt, ROLLBACK));
    assert!(!is_off(&window.rt, SHOW_COMMIT_DIFF));
    commit.set_cursor(Some("file:src/core/b.ts".into()));
    window.settle();
    assert!(!is_off(&window.rt, ROLLBACK));
    let all = [
        REFRESH,
        ROLLBACK,
        SHOW_COMMIT_DIFF,
        SHELVE,
        GROUP_BY_DIRECTORY,
        SELECT_OPENED_FILE,
        EXPAND_ALL,
        COLLAPSE_ALL,
    ];
    let toolbar = element(&window.rt, "commit-toolbar");
    assert_eq!(toolbar.role, "toolbar");
    let mut left = toolbar.rect[0];
    for command in all {
        let at = element(&window.rt, command).rect[0];
        assert!(at > left, "{command} is after the one before it");
        left = at;
        click(&mut window.rt, command);
    }
    assert_eq!(window.host.take_ran(), all);
    let pressed = |window: &Opened| is_checked(&window.rt, GROUP_BY_DIRECTORY);
    assert_eq!(pressed(&window).as_deref(), Some("unchecked"));
    commit.set_grouped(true);
    window.settle();
    assert_eq!(pressed(&window).as_deref(), Some("checked"));
}

/// The bottom of an element.
fn bottom(rt: &Runtime<Stage>, key: &str) -> f32 {
    let rect = element(rt, key).rect;
    rect[1] + rect[3]
}

fn text_color(rt: &Runtime<Stage>, words: &str) -> rune::Color {
    let mut elements = rt.elements().into_iter();
    let found = elements.find(|it| it.text.as_deref() == Some(words) && !it.exiting);
    let found = found.unwrap_or_else(|| panic!("no text {words}"));
    found.text_color.expect("the color of a text")
}

/// RS-12, UI-27: the parts of the window Commit are as high and as wide as in `main`: the strip with the line under it, a
/// little room around the rows, the line of the count, Amend, the message, the two buttons.
#[test]
fn rs12_ui27_the_window_commit_has_the_sizes_of_main() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, two_shelved());
    let rt = &window.rt;
    let size = |key: &str| element(rt, key).rect[2..].to_vec();
    let left = |key: &str| element(rt, key).rect[0];
    assert_eq!(size("commit-toolbar")[1], 33.);
    assert_eq!((left(REFRESH), size(REFRESH)), (4., vec![32., 24.]));
    assert_eq!((left(ROLLBACK), size(ROLLBACK)), (38., vec![24., 24.]));
    // The line between the groups.
    let after = left(SHELVE) + 32.;
    assert_eq!(left(GROUP_BY_DIRECTORY), after + 2. + 4. + 1. + 4. + 2.);
    let rows = window.rows(CHANGES);
    assert_eq!(rows[0].rect[1], bottom(rt, "commit-toolbar") + 4.);
    // What is under the list goes from the bottom of the window up.
    assert_eq!(size(COMMIT_BUTTON)[1], 24.);
    assert_eq!(bottom(rt, COMMIT_BUTTON), SIZE.1 - 8.);
    let place = element(rt, "commit-message-place").rect;
    assert_eq!((place[0], place[3]), (8., 92.));
    assert_eq!(place[1] + 92., element(rt, COMMIT_BUTTON).rect[1] - 8.);
    assert_eq!(size(AMEND)[1], 21.);
    assert_eq!(bottom(rt, AMEND), place[1] - 4.);
    let count = element(rt, "commit-count").rect;
    let middle = count[1] + count[3] / 2.;
    let expected = element(rt, AMEND).rect[1] - 4. - 28.4 / 2.;
    assert!((middle - expected).abs() < 1., "{middle} {expected}");
    // The shelf has the same strip and the same room.
    commit.ask_to_show(WindowTab::Shelf);
    window.settle();
    assert_eq!(element(&window.rt, "shelf-toolbar").rect[3], 33.);
    let rows = window.rows(SHELF);
    assert_eq!(rows[0].rect[1], bottom(&window.rt, "shelf-toolbar") + 4.);
}

/// RS-12, UI-27: the buttons of the strips have the pictures of `main`. An icon of the contract keeps its gray; a picture
/// of the interface has the color of the text, and is pale when there is nothing to do.
#[test]
fn rs12_ui27_the_strips_have_the_pictures_of_main() {
    for dark in [false, true] {
        let commit = Commit::new();
        commit.set_changes(changes());
        let mut window = open_in(&commit, Arc::new(two_shelved()), dark);
        let look = Look::standard(dark);
        let (none, text) = (rune::Color::TRANSPARENT, look.text());
        let pale = look.muted().alpha(0.5);
        let glyph = |name: &str, color| (name.to_owned(), 14., color);
        let icon = |name: &str| (format!("Action({name})"), 16., none);
        let drawn = pictures_in(&window.rt, "commit-toolbar");
        let expected = |of_file| {
            [
                icon("Refresh"),
                glyph("Undo", of_file),
                glyph("Compare", of_file),
                icon("Stash"),
                glyph("Directories", text),
                icon("Locate"),
                icon("ExpandAll"),
                icon("CollapseAll"),
            ]
        };
        assert_eq!(drawn, expected(pale), "dark: {dark}");
        commit.set_cursor(Some("file:src/core/b.ts".into()));
        window.settle();
        let drawn = pictures_in(&window.rt, "commit-toolbar");
        assert_eq!(drawn, expected(text), "dark: {dark}");
        commit.ask_to_show(WindowTab::Shelf);
        window.settle();
        let drawn = pictures_in(&window.rt, "shelf-toolbar");
        let names: Vec<&str> = drawn.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(
            names[2..6],
            ["TakeOut", "TakeOutAndDrop", "Drop", "Compare"]
        );
    }
}

/// RS-12, UI-27: Commit is filled with the accent and its text can be read on it, Commit and Push has a border, the
/// message lies on the ground of a field; the boxes have the border of a field, and their marks the color made for the
/// accent.
#[test]
fn rs12_ui27_the_buttons_the_boxes_and_the_message_have_the_colors_of_main() {
    for dark in [false, true] {
        let commit = Commit::new();
        commit.set_changes(changes());
        let mut window = open_in(&commit, Arc::new(TestShelf::default()), dark);
        let look = Look::standard(dark);
        let said = format!("dark: {dark}");
        let (field, border) = (look.field(), Some(look.field_border()));
        let main = element(&window.rt, COMMIT_BUTTON);
        assert_eq!(main.fill, look.accent(), "{said}");
        assert_eq!(text_color(&window.rt, "Commit"), look.on_accent(), "{said}");
        let push = element(&window.rt, AND_PUSH);
        assert_eq!((push.fill, push.border_color), (field, border), "{said}");
        assert_eq!(text_color(&window.rt, "Commit and Push"), look.text());
        let place = element(&window.rt, "commit-message-place");
        assert_eq!((place.fill, place.border_color), (field, border), "{said}");
        let checked = check_key("file:README.md");
        assert_eq!(element(&window.rt, &checked).fill, look.accent(), "{said}");
        let mark = ("Check".to_owned(), 12., look.on_accent());
        assert_eq!(pictures_in(&window.rt, &checked), [mark], "{said}");
        let empty = element(&window.rt, &check_key("file:notes.txt"));
        assert_eq!(empty.border_color, border, "{said}");
        // The focus shows on the border of the message.
        focus(&mut window.rt, MESSAGE);
        let place = element(&window.rt, "commit-message-place");
        assert_eq!(place.border_color, Some(look.color(ColorRole::FocusBorder)));
        // While git commits the buttons are pale.
        commit.lock().busy = true;
        commit.set_message("Fix".into());
        window.settle();
        let main = element(&window.rt, COMMIT_BUTTON);
        assert!(main.disabled && main.fill == look.accent().alpha(0.15));
        let pale = look.muted().alpha(0.5);
        assert_eq!(text_color(&window.rt, "Commit"), pale, "{said}");
    }
}

/// RS-12: the words of the window have the color of the text of a tool window, not the one of the editors.
#[test]
fn rs12_ui27_the_words_have_the_color_of_a_tool_window() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, two_shelved());
    let color = webcyclone_plugin_api::themes::Color {
        red: 1,
        green: 2,
        blue: 3,
        alpha: 255,
    };
    let theme = webcyclone_plugin_api::themes::Theme {
        id: "test.theme".into(),
        name_key: "theme".into(),
        appearance: webcyclone_plugin_api::themes::Appearance::Light,
        colors: vec![webcyclone_plugin_api::themes::ThemeColor {
            role: ColorRole::PanelForeground,
            color,
        }],
    };
    window.rt.state.look = Look::of(&theme);
    commit.set_grouped(true);
    commit.set_last_commit(Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    }));
    window.settle();
    let of_the_window = Look::of(&theme).panel_text();
    for words in ["Changes", "lib/", "Amend"] {
        assert_eq!(text_color(&window.rt, words), of_the_window, "{words}");
    }
    commit.ask_to_show(WindowTab::Shelf);
    window.settle();
    assert_eq!(text_color(&window.rt, "Before the release"), of_the_window);
}

/// UI-27, G38: the menu of the right button of a row has Show Diff, Jump to Source, Show History, Rollback, Shelve, Show Ignored Files and
/// Refresh, gray where they do nothing for the row: a deleted file is not on the disk; a section has no difference of its
/// own. The row is selected and the focus is in the list, where the commands of the menu look for it.
#[test]
fn rs2_ui27_the_menu_of_a_row() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.lock().repository = Some(true);
    let mut window = open(&commit, TestShelf::default());
    let menu_of = |window: &mut Opened, id: &str| {
        focus(&mut window.rt, MESSAGE);
        right_click(&mut window.rt, &change_key(id));
        assert_eq!(window.cursor().as_deref(), Some(id));
        assert!(element(&window.rt, CHANGES).focused);
        let mut menu = window.host.take_menu();
        // What git does with new files has a test of its own.
        let own = [
            "git.add-selected",
            "git.ignore-selected",
            "git.exclude-selected",
            "git.delete-selected",
            "git.save-to-shelf",
            "git.create-patch",
            "git.copy-as-patch",
            "git.set-active-changelist",
            "git.edit-changelist",
            "git.delete-changelist",
            "git.move-to-changelist",
            "git.new-changelist",
            "git.preview-diff",
        ];
        menu.retain(|(command, _)| !own.contains(&command.as_str()));
        menu
    };
    let of = |on: [bool; 6]| -> Vec<(String, bool)> {
        let on = [on[0], on[1], on[2], on[3], on[4], true, on[5]];
        let commands = [
            SHOW_COMMIT_DIFF,
            JUMP_TO_SOURCE,
            SHOW_HISTORY,
            ROLLBACK,
            SHELVE,
            SHOW_IGNORED,
            REFRESH,
        ];
        let commands = commands.iter().map(|command| (*command).to_owned());
        commands.zip(on).collect()
    };
    let menu = menu_of(&mut window, "file:src/core/b.ts");
    assert_eq!(menu, of([true, true, true, true, true, true]));
    let menu = menu_of(&mut window, "file:README.md");
    assert_eq!(menu, of([true, false, true, true, true, true]));
    let menu = menu_of(&mut window, "section:untracked");
    assert_eq!(menu, of([false, false, false, false, true, true]));
    assert!(window.host.take_ran().is_empty(), "a menu runs nothing");
}

/// UI-27 (decision 59): the flag Amend is gray with the reason in its description before the first commit; on, it
/// runs its command, and the buttons say Amend Commit and Amend Commit and Push.
#[test]
fn rs2_ui27_the_flag_amend_and_the_names_of_the_buttons() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    let why = |window: &Opened| element(&window.rt, AMEND).description;
    assert!(is_off(&window.rt, AMEND));
    assert_eq!(is_checked(&window.rt, AMEND).as_deref(), Some("unchecked"));
    assert_eq!(
        why(&window).as_deref(),
        Some("Amend: the branch has no commit yet")
    );
    click(&mut window.rt, AMEND);
    assert!(window.host.take_ran().is_empty(), "gray: it does nothing");
    commit.set_last_commit(Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    }));
    window.settle();
    assert_eq!(
        why(&window).as_deref(),
        Some("Replace the last commit with the chosen changes and the message")
    );
    click(&mut window.rt, AMEND);
    assert_eq!(window.host.take_ran(), [TOGGLE_AMEND]);
    let names = |window: &Opened| [COMMIT_BUTTON, AND_PUSH].map(|key| label(&window.rt, key));
    let of = |commit: &str, push: &str| [Some(commit.to_owned()), Some(push.to_owned())];
    assert_eq!(names(&window), of("Commit", "Commit and Push"));
    commit.set_amend(true);
    window.settle();
    assert_eq!(is_checked(&window.rt, AMEND).as_deref(), Some("checked"));
    assert_eq!(names(&window), of("Amend Commit", "Amend Commit and Push"));
    // The message of the last commit came into the field with the flag.
    let field = element(&window.rt, MESSAGE).text;
    assert_eq!(field.as_deref(), Some("Fix"));
}

/// UI-27, G7: every flag and button under the list is seen whole however narrow the window is, with Amend too: what does
/// not fit beside the others goes to the next line. The widths are measured first: the letters of a test are of another
/// font than the ones of the program.
#[test]
fn g7_ui27_what_is_under_the_list_has_room_in_a_narrow_window() {
    const FLAGS: [&str; 6] = [
        AMEND,
        CHOOSE,
        HOOKS,
        WRITE,
        crate::commit::checks::SHOW,
        HISTORY,
    ];
    const BUTTONS: [&str; 2] = [COMMIT_BUTTON, AND_PUSH];
    let open = |width: f32| {
        let commit = Commit::new();
        commit.set_changes(changes());
        commit.set_amend(true);
        let shelf = Arc::new(TestShelf::default());
        let mut window = open_of(&commit, shelf, false, (width, 700.));
        window.settle();
        window
    };
    let wide = open(1000.);
    let length = |keys: &[&str]| -> f32 {
        let widths = keys.iter().map(|key| element(&wide.rt, key).rect[2]);
        widths.sum()
    };
    // With the gaps between them and the room at both edges.
    let flags = length(&FLAGS) + 2. + 8. + 8. + 2. + 2. + 16.;
    let buttons = length(&BUTTONS) + 8. + 16.;
    for (keys, needed) in [(&FLAGS[..], flags), (&BUTTONS[..], buttons)] {
        for (width, is_one_line) in [(needed + 1., true), (needed - 2., false)] {
            let window = open(width);
            for key in FLAGS.iter().chain(&BUTTONS) {
                let [x, y, wide, high] = element(&window.rt, key).rect;
                assert!(
                    x >= 7.9 && x + wide <= width - 7.9 && y + high <= 700.,
                    "{key} in {width}: {x} {y} {wide} {high}"
                );
            }
            let middle = |key: &str| {
                let [_, y, _, high] = element(&window.rt, key).rect;
                y + high / 2.
            };
            let apart = middle(keys[keys.len() - 1]) - middle(keys[0]);
            assert_eq!(
                apart.abs() < 1.,
                is_one_line,
                "{keys:?} in {width}: {apart}"
            );
        }
    }
}

/// UI-27 (decision 60): the window has the tabs Commit and Shelf, Commit in front; a tab selected is told to the
/// plugin, and a tab a command asked for — Show Shelf, before the window had its view too — comes to the front.
#[test]
fn rs2_ui27_the_tabs_commit_and_shelf() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.ask_to_show(WindowTab::Shelf);
    let mut window = open(&commit, two_shelved());
    let tabs = window.rt.state.view.content_tabs().expect("the tabs");
    let named: Vec<(&str, &str)> = tabs
        .tabs
        .iter()
        .map(|tab| (tab.id.as_ref(), tab.label.as_ref()))
        .collect();
    assert_eq!(named, [("commit", "Commit"), ("shelf", "Shelf")]);
    assert_eq!(tabs.selected, "shelf", "asked before the view was made");
    assert_eq!(commit.lock().tab, WindowTab::Shelf);
    assert_eq!(window.drawn(SHELF).len(), 2);
    assert!(found(&window.rt, CHANGES).is_none());
    let view = window.rt.state.view.clone();
    view.select_tab("commit").expect("a tab of the window");
    drop(view);
    window.rt.invalidate();
    window.settle();
    assert_eq!(commit.lock().tab, WindowTab::Commit);
    assert_eq!(window.drawn(CHANGES).len(), 6);
    assert!(found(&window.rt, SHELF).is_none());
    commit.ask_to_show(WindowTab::Shelf);
    window.settle();
    assert_eq!(window.core.shown.get(), WindowTab::Shelf);
    let refused = window.rt.state.view.select_tab("console");
    assert!(refused.is_err(), "no such tab");
    assert_eq!(window.core.shown.get(), WindowTab::Shelf);
}

/// UI-27 (decision 56): the shelf lists the entries — the message, the branch, when in words — and an entry expands
/// into its files with their directories and states; the buttons and the menu run the actions of the selected row,
/// which the element of the view gives them; Expand All and Collapse All of the plugin reach the tab.
#[test]
fn rs2_ui27_the_shelf_lists_the_entries_and_their_files() {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let shelf = Arc::new(two_shelved());
    let mut window = open_with(&commit, shelf.clone());
    let rows = window.drawn(SHELF);
    assert_eq!(
        rows,
        [
            "Before the release · on main · 2025-12-19 13:13",
            "WIP: 1a2b3c4 Fix the parser · on feature/a · 2025-12-17 19:33",
        ]
    );
    let actions = [UNSHELVE, UNSHELVE_AND_DROP, DROP_SHELVED];
    for command in actions {
        assert!(is_off(&window.rt, command), "nothing is selected");
    }
    window.press(Key::Down);
    window.press(Key::Right);
    let read = |window: &mut Opened, rows: usize| {
        let core = window.core.clone();
        wait_until(&mut window.rt, "the files are read", |_| {
            core.shelf.borrow().rows.len() == rows
        });
    };
    read(&mut window, 4);
    assert_eq!(window.selected().as_deref(), Some("aaaa"));
    let element_of = |window: &Opened| window.rt.state.view.element();
    assert_eq!(element_of(&window).as_deref(), Some("aaaa"));
    assert_eq!(
        &window.drawn(SHELF)[1..3],
        ["  a.ts · src/core", "  README.md"]
    );
    assert!(is_off(&window.rt, SHOW_SHELVED_DIFF), "an entry is no file");
    right_click(&mut window.rt, &shelf_key("aaaa"));
    let menu = |file: bool| {
        [
            (UNSHELVE.to_owned(), true),
            (UNSHELVE_AND_DROP.to_owned(), true),
            (SHOW_SHELVED_DIFF.to_owned(), file),
            (DROP_SHELVED.to_owned(), true),
        ]
    };
    // What came with G41 has a test of its own.
    let menu_of_the_row = |window: &Opened| {
        let mut lines = window.host.take_menu();
        let known = [UNSHELVE, UNSHELVE_AND_DROP, SHOW_SHELVED_DIFF, DROP_SHELVED];
        lines.retain(|(command, _)| known.contains(&command.as_str()));
        lines
    };
    assert_eq!(menu_of_the_row(&window), menu(false));
    for command in actions {
        click(&mut window.rt, command);
    }
    assert_eq!(window.host.take_ran(), actions);
    // A file: Enter shows its difference.
    window.press(Key::Down);
    assert_eq!(element_of(&window).as_deref(), Some("aaaa:src/core/a.ts"));
    window.press(Key::Enter);
    assert_eq!(window.host.take_ran(), [SHOW_SHELVED_DIFF]);
    right_click(&mut window.rt, &shelf_key("aaaa:src/core/a.ts"));
    assert_eq!(menu_of_the_row(&window), menu(true));
    // The readers of the screen hear the state of a file.
    let spoken = window.rows(SHELF).swap_remove(1).label;
    assert_eq!(spoken.as_deref(), Some("a.ts, Modified, src/core"));
    // Expand All and Collapse All of the plugin.
    commit.ask_the_shelf(ShelfRequest::ExpandAll);
    read(&mut window, 5);
    assert_eq!(window.drawn(SHELF)[4], "  notes.txt");
    commit.ask_the_shelf(ShelfRequest::CollapseAll);
    read(&mut window, 2);
    assert_eq!(window.drawn(SHELF).len(), 2);
    // The selected file went with its entry; the files of an entry are read once.
    assert_eq!(window.selected().as_deref(), Some("aaaa"));
    let read = shelf.read.lock().unwrap().clone();
    assert_eq!(read, ["the entries", "aaaa", "bbbb"]);
}

/// UI-27: the keys and the clicks of the shelf: Left from a file goes to its entry and collapses it, a double click
/// expands an entry and shows the difference of a file, Home and End.
#[test]
fn rs2_ui27_the_keys_and_the_clicks_of_the_shelf() {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let mut window = open(&commit, two_shelved());
    let rows = |window: &mut Opened, count: usize| {
        let core = window.core.clone();
        wait_until(&mut window.rt, "the rows", |_| {
            core.shelf.borrow().rows.len() == count
        });
    };
    double_click(&mut window.rt, &shelf_key("bbbb"));
    rows(&mut window, 3);
    assert_eq!(window.selected().as_deref(), Some("bbbb"));
    settle(&mut window.rt, 60);
    double_click(&mut window.rt, &shelf_key("bbbb:notes.txt"));
    assert_eq!(window.host.take_ran(), [SHOW_SHELVED_DIFF]);
    window.press(Key::Left);
    assert_eq!(window.selected().as_deref(), Some("bbbb"));
    window.press(Key::Right);
    assert_eq!(window.selected().as_deref(), Some("bbbb:notes.txt"));
    window.press(Key::Home);
    assert_eq!(window.selected().as_deref(), Some("aaaa"));
    window.press(Key::Up);
    assert_eq!(window.selected().as_deref(), Some("aaaa"));
    window.press(Key::End);
    assert_eq!(window.selected().as_deref(), Some("bbbb:notes.txt"));
    window.press(Key::Left);
    window.press(Key::Left);
    rows(&mut window, 2);
    window.press(Key::Enter);
    rows(&mut window, 3);
    let plate = window.plate(SHELF).expect("the selected row");
    assert!(plate.starts_with("WIP: 1a2b3c4 Fix the parser, on feature/a"));
}

/// UI-27: the stash changed: the entries are read again, what was expanded stays, and an entry that is gone takes the
/// selection with it.
#[test]
fn rs2_ui27_the_shelf_follows_the_news_of_the_plugin() {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let shelf = Arc::new(two_shelved());
    let mut window = open_with(&commit, shelf.clone());
    click(&mut window.rt, &shelf_key("aaaa"));
    shelf.entries.lock().unwrap().as_mut().unwrap().remove(0);
    settle(&mut window.rt, 3);
    assert_eq!(window.drawn(SHELF).len(), 2, "no news yet");
    commit.shelf_changed();
    let core = window.core.clone();
    wait_until(&mut window.rt, "the entries are read again", |_| {
        core.shelf.borrow().rows.len() == 1
    });
    assert_eq!(window.selected(), None);
    assert!(is_off(&window.rt, UNSHELVE));
    assert!(window.drawn(SHELF)[0].starts_with("WIP: 1a2b3c4"));
}

/// UI-27: an empty shelf says what comes there; without a repository it says there is none, and a stash that cannot be
/// read says why.
#[test]
fn rs2_ui27_an_empty_shelf_says_what_comes_there() {
    let says = |shelf: TestShelf| {
        let commit = Commit::new();
        commit.ask_to_show(WindowTab::Shelf);
        let window = open(&commit, shelf);
        assert!(window.rows(SHELF).is_empty());
        assert!(is_off(&window.rt, EXPAND_ALL));
        label(&window.rt, "commit-shelf-empty").expect("the words")
    };
    let empty = TestShelf {
        entries: Mutex::new(Some(Vec::new())),
        ..TestShelf::default()
    };
    assert!(says(empty).starts_with("Nothing is shelved. The changes you put aside come here"));
    let nowhere = says(TestShelf::default());
    assert!(nowhere.starts_with("The project is not in a Git repository"));
    let broken = TestShelf {
        problem: Some("the stash is broken".into()),
        ..TestShelf::default()
    };
    assert_eq!(
        says(broken),
        "The shelf could not be read: the stash is broken"
    );
}

/// UI-27: when an entry was shelved, in words: today and yesterday with the time, an older one with its date.
#[test]
fn rs2_ui27_when_in_words() {
    let now = Timestamp::from_second(1_766_150_000).unwrap(); // 2025-12-19 13:13:20 UTC
    let words = |seconds: i64| {
        let message: Message = shelf::time_words(seconds, now, &TimeZone::UTC);
        let arguments = message.arguments.iter();
        let arguments: Vec<String> = arguments.map(|argument| argument.value.clone()).collect();
        format!("{} {}", message.key, arguments.join(" "))
    };
    assert_eq!(words(1_766_149_000), "shelf.today 12:56");
    assert_eq!(words(1_766_150_000 - 86_400), "shelf.yesterday 13:13");
    assert_eq!(words(1_766_000_000), "shelf.date 2025-12-17 19:33");
}

/// UI-2: what the window says before the changes are read, without a repository and without changes.
#[test]
fn rs2_ui2_the_window_says_why_it_has_no_list() {
    let commit = Commit::new();
    let mut window = open(&commit, TestShelf::default());
    let says = |window: &Opened| {
        assert!(window.rows(CHANGES).is_empty());
        label(&window.rt, "commit-changes-empty").expect("the words")
    };
    assert_eq!(says(&window), "Reading the changes…");
    commit.no_repository();
    window.settle();
    assert_eq!(
        says(&window),
        "The project is not in a Git repository, so there is nothing to commit."
    );
    commit.set_changes(Vec::new());
    window.settle();
    assert_eq!(says(&window), "No changes: everything is committed.");
    // The keys of the list do nothing there, and break nothing.
    for key in [Key::Down, Key::End, Key::Left, Key::Right, Key::Enter] {
        window.press(key);
    }
    assert_eq!(window.cursor(), None);
    assert!(window.host.take_ran().is_empty());
}

/// GIT-2, UI-2: the keys of the tree: Down and Up through the rows, Left collapses and goes to the parent, Right expands
/// and goes in, Home and End, Page Down; Space checks and unchecks; Enter runs Show Diff of the file, or collapses a
/// directory; a click on a flag and on the buttons.
#[test]
fn rs2_git2_ui2_the_keys_the_flags_and_the_buttons_of_the_window() {
    let commit = Commit::new();
    commit.set_changes(vec![
        change("src/a.ts", Kind::Modified),
        change("src/b.ts", Kind::Deleted),
        change("n.txt", Kind::Untracked),
    ]);
    commit.set_grouped(true);
    let mut window = open(&commit, TestShelf::default());
    let rows = |window: &Opened| window.drawn(CHANGES).len();
    assert_eq!(window.describe(), "2 of 3 at \"\"");
    // Changes, src/, a.ts, b.ts, Unversioned Files, n.txt.
    window.press(Key::Down);
    assert_eq!(window.cursor().as_deref(), Some("section:changes"));
    window.press(Key::Down);
    window.press(Key::Down);
    assert_eq!(window.cursor().as_deref(), Some("file:src/a.ts"));
    assert_eq!(window.plate(CHANGES).as_deref(), Some("a.ts"));
    window.space();
    assert_eq!(window.describe(), "1 of 3 at \"file:src/a.ts\"");
    assert_eq!(window.drawn(CHANGES)[1], "  [-] src/ · 2 files");
    window.space();
    assert_eq!(window.describe(), "2 of 3 at \"file:src/a.ts\"");
    window.press(Key::Enter);
    assert_eq!(window.host.take_ran(), [SHOW_COMMIT_DIFF]);

    // Left: to the directory, then it collapses; Right expands it and goes in.
    let directory = "directory:section:changes:src";
    window.press(Key::Left);
    assert_eq!(window.cursor().as_deref(), Some(directory));
    window.press(Key::Left);
    assert_eq!(rows(&window), 4, "src/ is collapsed");
    window.press(Key::Right);
    assert_eq!(rows(&window), 6);
    window.press(Key::Right);
    assert_eq!(window.cursor().as_deref(), Some("file:src/a.ts"));
    // A directory: Enter collapses it, Space unchecks all that is in it.
    window.press(Key::Up);
    window.space();
    assert_eq!(window.describe(), format!("0 of 3 at {directory:?}"));
    window.press(Key::Enter);
    assert!(window.host.take_ran().is_empty());
    assert_eq!(rows(&window), 4);
    window.press(Key::End);
    assert_eq!(window.cursor().as_deref(), Some("file:n.txt"));
    window.press(Key::Home);
    assert_eq!(window.cursor().as_deref(), Some("section:changes"));
    window.press(Key::PageDown);
    assert_eq!(
        window.cursor().as_deref(),
        Some("file:n.txt"),
        "a page is more than the rows"
    );

    // The flag of the section of the untracked files, clicked: the cursor stays, and so does the focus — Space goes on to
    // act on the row of the cursor; the buttons run the commands.
    window.press(Key::Home);
    click(&mut window.rt, &check_key("section:untracked"));
    assert_eq!(window.describe(), "1 of 3 at \"section:changes\"");
    assert!(element(&window.rt, CHANGES).focused);
    window.space();
    assert_eq!(window.describe(), "3 of 3 at \"section:changes\"");
    // From nothing Home is the first row and End the last one.
    for (key, id) in [(Key::End, "file:n.txt"), (Key::Home, "section:changes")] {
        commit.set_cursor(None);
        window.press(key);
        assert_eq!(window.cursor().as_deref(), Some(id));
    }
    // Tab goes from the list to what is under it, not through the flags of every row.
    window.press(Key::Tab);
    // Amend is gray before the first commit: the flag of the hooks is the next one.
    let under = [AMEND, HOOKS, MESSAGE].map(|key| element(&window.rt, key).focused);
    assert_eq!(under, [false, true, false]);
    click(&mut window.rt, COMMIT_BUTTON);
    click(&mut window.rt, AND_PUSH);
    assert_eq!(window.host.take_ran(), [COMMIT, COMMIT_AND_PUSH]);
}

/// UI-27: a double click on a file shows its difference, on a directory it expands or collapses; the arrow does it at one
/// click, without the selection.
#[test]
fn rs2_ui27_a_double_click_shows_the_difference() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.set_grouped(true);
    let mut window = open(&commit, TestShelf::default());
    let file = change_key("file:src/core/b.ts");
    click(&mut window.rt, &file);
    assert_eq!(window.cursor().as_deref(), Some("file:src/core/b.ts"));
    assert!(window.host.take_ran().is_empty(), "one click selects");
    settle(&mut window.rt, 60);
    double_click(&mut window.rt, &file);
    assert_eq!(window.host.take_ran(), [SHOW_COMMIT_DIFF]);
    let directory = "directory:section:changes:src/core";
    let expanded = |window: &Opened| element(&window.rt, &change_key(directory)).expanded;
    assert_eq!(expanded(&window), Some(true));
    double_click(&mut window.rt, &change_key(directory));
    assert_eq!(expanded(&window), Some(false));
    assert!(window.host.take_ran().is_empty());
    commit.set_cursor(None);
    window.settle();
    click(&mut window.rt, &rows::escaped("commit-arrow", directory));
    assert_eq!(expanded(&window), Some(true));
    assert_eq!(window.cursor(), None);
}

/// GIT-2: while a merge or a rebase waits git commits every change: the flags of the tracked files are locked and the
/// window says why; the ones of the untracked files are not.
#[test]
fn rs2_git2_the_flags_are_locked_while_an_operation_waits() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    assert!(found(&window.rt, "commit-operation").is_none());
    commit.set_operation(Some(Operation::Merge));
    window.settle();
    let words = label(&window.rt, "commit-operation").expect("the note");
    assert!(words.starts_with("A merge, a rebase"), "{words}");
    for id in ["section:changes", "file:src/core/b.ts"] {
        assert!(is_off(&window.rt, &check_key(id)), "{id}");
        click(&mut window.rt, &check_key(id));
    }
    assert!(window.describe().starts_with("3 of 4 "), "still chosen");
    for id in ["section:untracked", "file:notes.txt"] {
        assert!(!is_off(&window.rt, &check_key(id)), "{id}");
    }
    click(&mut window.rt, &check_key("file:notes.txt"));
    assert!(window.describe().starts_with("4 of 4 "));
    assert!(is_off(&window.rt, SHELVE) && is_off(&window.rt, AMEND));
}

/// GIT-2: why a commit did not happen is said next to the buttons, the words of a hook all of them; a project that is
/// not trusted has the button that trusts it. While a commit runs, its buttons wait and the count says so.
#[test]
fn rs2_git2_the_window_says_why_not() {
    let commit = Commit::new();
    commit.set_changes(vec![change("a.txt", Kind::Modified)]);
    let mut window = open(&commit, TestShelf::default());
    assert!(found(&window.rt, SAID).is_none());
    commit.set_busy(true);
    window.settle();
    let count = label(&window.rt, "commit-count");
    assert_eq!(count.as_deref(), Some("Committing…"));
    click(&mut window.rt, COMMIT_BUTTON);
    click(&mut window.rt, AND_PUSH);
    assert!(window.host.take_ran().is_empty(), "one commit at a time");
    commit.set_last_commit(Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    }));
    commit.set_amend(true);
    window.settle();
    let count = label(&window.rt, "commit-count");
    assert_eq!(count.as_deref(), Some("Amending…"));
    commit.set_amend(false);
    commit.set_busy(false);
    commit.refused(Failure {
        reason: Reason::HookRejected,
        text: "lint: 2 errors\n  a.txt:1 no semicolon".into(),
        code: Some(1),
    });
    window.settle();
    assert_eq!(element(&window.rt, SAID).role, "alert");
    let place = element(&window.rt, "commit-git-words").path;
    let elements = window.rt.elements();
    let mut words = elements
        .iter()
        .filter(|element| element.path.starts_with(&place));
    let words = words.find_map(|element| element.text.clone());
    assert_eq!(
        words.as_deref(),
        Some("lint: 2 errors\n  a.txt:1 no semicolon")
    );
    assert!(found(&window.rt, "commit-trust").is_none());
    commit.refused(Failure {
        reason: Reason::Untrusted,
        text: String::new(),
        code: None,
    });
    window.settle();
    assert!(found(&window.rt, "commit-git-words").is_none());
    click(&mut window.rt, "commit-trust");
    assert_eq!(window.host.take_ran(), ["app.trust-project"]);
}

/// GIT-2: the message the person types is the plugin's, with its lines; the field is cleared when the plugin clears it
/// after a commit, and the window says what was committed. The focus of the window comes back to the field.
#[test]
fn rs2_git2_the_field_and_the_message_of_the_plugin() {
    let commit = Commit::new();
    commit.set_changes(vec![change("a.txt", Kind::Modified)]);
    let mut window = open(&commit, TestShelf::default());
    let focus_key = |window: &Opened| window.rt.state.view.focus_key();
    assert_eq!(focus_key(&window).as_deref(), Some(CHANGES));
    click(&mut window.rt, MESSAGE);
    assert_eq!(focus_key(&window).as_deref(), Some(MESSAGE));
    for sign in "Fix".chars() {
        window.press(Key::Text(sign.to_string()));
    }
    window.press(Key::Enter);
    window.space();
    window.press(Key::Text("x".into()));
    assert_eq!(commit.lock().message, "Fix\n x");
    assert!(window.host.take_ran().is_empty(), "Enter is a new line");
    assert_eq!(window.describe(), "1 of 1 at \"\"", "Space is a sign");
    let plan = commit.plan(false).expect("a plan");
    let left = Default::default();
    commit.committed(&plan, "1234567".into(), "Fix".into(), &left);
    window.settle();
    let field = element(&window.rt, MESSAGE).text.unwrap_or_default();
    assert_eq!(field, "");
    let said = element(&window.rt, SAID);
    assert_eq!(said.role, "status");
    assert_eq!(said.label.as_deref(), Some("Committed 1234567: Fix"));
    click(&mut window.rt, &change_key("section:changes"));
    assert_eq!(focus_key(&window).as_deref(), Some(CHANGES));
}

/// UI-27: a button of the strip pressed with the focus elsewhere brings it into the list, where the command looks for the
/// selected row; the focus in the message stays there. The conditions of the keys see which list has it.
#[test]
fn rs2_ui27_the_focus_and_the_conditions_of_the_keys() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, two_shelved());
    let tag = |window: &Opened, tag: &str| window.rt.active_key_context().has_tag(tag);
    assert!(tag(&window, CHANGES_KEY) && !tag(&window, SHELF_KEY));
    focus(&mut window.rt, MESSAGE);
    assert!(!tag(&window, CHANGES_KEY), "the field is not the list");
    click(&mut window.rt, GROUP_BY_DIRECTORY);
    assert!(element(&window.rt, MESSAGE).focused);
    focus(&mut window.rt, COMMIT_BUTTON);
    click(&mut window.rt, GROUP_BY_DIRECTORY);
    assert!(element(&window.rt, CHANGES).focused);
    commit.ask_to_show(WindowTab::Shelf);
    window.settle();
    focus(&mut window.rt, SHELF);
    assert!(tag(&window, SHELF_KEY) && !tag(&window, CHANGES_KEY));
}

/// AR-4, UI-2: a tree of ten thousand changed files draws the rows that are in sight only; End goes to the last one and
/// it is drawn; a row a command selects comes into sight.
#[test]
fn rs2_ar4_ui2_thousands_of_changes_draw_the_rows_in_sight_only() {
    let commit = Commit::new();
    let named = |n: usize| format!("src/dir{}/file{n}.ts", n % 100);
    let changes = (0..10_000).map(|n| change(&named(n), Kind::Modified));
    commit.set_changes(changes.collect());
    let mut window = open(&commit, TestShelf::default());
    assert_eq!(window.describe(), "10000 of 10000 at \"\"");
    // The list without directories (UI-27, decision 58): the section and the files.
    assert_eq!(commit.lock().rows().rows.len(), 1 + 10_000);
    commit.set_grouped(true);
    window.settle();
    let rows = commit.lock().rows();
    // The section, src/, the directories, the files.
    assert_eq!(rows.rows.len(), 1 + 1 + 100 + 10_000);
    let key = |at: usize| change_key(&rows.rows[at].id);
    let last = rows.rows.len() - 1;
    assert!(found(&window.rt, &key(0)).is_some());
    assert!(found(&window.rt, &key(200)).is_none(), "not in sight");
    assert!(window.rows(CHANGES).len() < 100);
    window.press(Key::End);
    window.settle();
    let in_sight = |window: &Opened, at: usize| {
        let (list, row) = (element(&window.rt, CHANGES), found(&window.rt, &key(at)));
        row.is_some_and(|row| {
            let (top, bottom) = (list.rect[1], list.rect[1] + list.rect[3]);
            row.rect[1] >= top - 0.5 && row.rect[1] + row.rect[3] <= bottom + 0.5
        })
    };
    assert!(in_sight(&window, last), "the last one is drawn");
    assert!(found(&window.rt, &key(0)).is_none());
    assert!(commit.reveal(&named(4_321)), "it is among the changes");
    window.settle();
    let at = rows.position(&format!("file:{}", named(4_321)));
    let at = at.expect("the row of the file");
    assert!(in_sight(&window, at), "a command selected it");
    let (list, row) = (
        element(&window.rt, CHANGES).rect,
        element(&window.rt, &key(at)).rect,
    );
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    assert!((middle(list) - middle(row)).abs() < 13., "in the middle");
    // Once: the person scrolls on from there, and the list stays where they left it, whatever comes from the plugin.
    window.rt.wheel_xy(list[0] + 40., middle(list), 0., -48.);
    window.settle();
    commit.set_busy(true);
    window.settle();
    let scrolled = element(&window.rt, &key(at)).rect;
    assert!(
        (row[1] - scrolled[1] - 48.).abs() < 1.,
        "{row:?} {scrolled:?}"
    );
    commit.set_busy(false);
    // Page Up goes by what is in sight but one.
    window.press(Key::PageUp);
    let page = (list[3] / rows::ROW) as usize - 1;
    let cursor = window.cursor().expect("a row");
    assert_eq!(rows.position(&cursor), Some(at - page));
}

/// UI-27: in a row without room for all of it what is beside the name is cut and the name is whole; a name longer than the
/// row is cut itself.
#[test]
fn rs2_ui27_the_name_is_cut_after_what_is_beside_it() {
    let deep = format!("{}/name.ts", "directory".repeat(30));
    let long = format!("{}.ts", "name".repeat(70));
    let commit = Commit::new();
    commit.set_changes(vec![
        change(&deep, Kind::Modified),
        change(&long, Kind::Modified),
    ]);
    let window = open(&commit, TestShelf::default());
    let cut = |path: &str, text: &str| {
        let row = element(&window.rt, &change_key(&format!("file:{path}")));
        let elements = window.rt.elements().into_iter();
        let mut inside = elements.filter(|element| element.path.starts_with(&row.path));
        let found = inside.find(|element| element.text.as_deref() == Some(text));
        let found = found.expect("the text of the row");
        let right = row.rect[0] + row.rect[2];
        assert!(found.rect[0] + found.rect[2] <= right, "inside the row");
        found.text_cut
    };
    assert!(!cut(&deep, "name.ts"), "the name is whole");
    assert!(cut(&deep, &"directory".repeat(30)));
    assert!(cut(&long, &long));
}

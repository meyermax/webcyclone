//! The window Project (UI-13, docs/decisions/0140): the buttons of its title — New File or Directory…, Select Opened
//! File, Expand Selected, Collapse All — and the row of the root of the project at the top of the tree.

use std::rc::Rc;

use gpui_kit::{Entity, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::Keys;
use webcyclone_core::api::{
    commands::{Argument, Command},
    tool_windows::ToolWindow,
};
use webcyclone_ui::{
    DETAIL_ID, KeptTree, TreeState, pick_lists::TextPromptView, stripes::tooltip_text,
    tool_window_action_id, tool_window_element_id,
};

use crate::support::{FILE, Profile, Running, TREE};

const NEW: &str = "project-tree.new";
const SELECT_OPENED_FILE: &str = "project-tree.select-opened-file";
const EXPAND_SELECTED: &str = "ui.expand-selected";
const COLLAPSE_ALL: &str = "ui.collapse-all";

/// The project of [`Profile::new`] with `src/a/b/deep.ts` and `src/a/c/other.ts` besides.
fn start(cx: &mut TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    for file in ["src/a/b/deep.ts", "src/a/c/other.ts"] {
        let path = profile.project().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "let x;\n").unwrap();
    }
    let running = profile.start(cx);
    (profile, running)
}

/// The name of the directory of the project: the label of the root.
fn root(profile: &Profile) -> String {
    let name = profile.project().file_name().unwrap();
    name.to_string_lossy().into_owned()
}

fn rows(running: &Running) -> Vec<String> {
    running.rows(TREE).expect("the tree is shown")
}

fn click(running: &Running, command: &str) {
    running.update(|window, cx| window.click(tool_window_action_id(command), cx));
    running.settle();
}

fn prompt(running: &Running) -> Option<Entity<TextPromptView>> {
    let prompt = running.update(|_, cx| running.app.main_window.read(cx).text_prompt());
    prompt.filter(|prompt| running.update(|_, cx| prompt.read(cx).is_open()))
}

/// The title, the text and the error of the open field.
fn asked(running: &Running) -> Option<(String, String, Option<String>)> {
    let prompt = prompt(running)?;
    running.update(|_, cx| {
        let prompt = prompt.read(cx);
        let error = prompt.error().map(str::to_owned);
        Some((prompt.title().to_owned(), prompt.text(cx), error))
    })
}

/// Types the name in the open field and presses Enter.
fn answer(running: &Running, name: &str) {
    running.press("cmd-a");
    if !name.is_empty() {
        running.type_text(name);
    } else {
        running.press("backspace");
    }
    running.press("enter");
}

/// UI-13, UI-4: the title of the window Project has four buttons, each a command of the registry with a title, which
/// Find Action has.
#[gpui_kit::test]
fn ui13_the_title_of_the_window_project_has_four_commands_of_the_registry(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    let registry = &running.app.registry;
    let window = registry.find::<ToolWindow>(TREE).unwrap();
    let actions: Vec<_> = window
        .value
        .actions
        .iter()
        .map(|action| action.command.as_str())
        .collect();
    assert_eq!(
        actions,
        [NEW, SELECT_OPENED_FILE, EXPAND_SELECTED, COLLAPSE_ALL]
    );
    let titles: Vec<_> = actions
        .iter()
        .map(|id| {
            let command = registry.find::<Command>(id).expect(id);
            let required = command
                .value
                .parameters
                .iter()
                .any(|parameter| parameter.required);
            assert!(!required, "{id} is in Find Action");
            registry.text(command.plugin.as_str(), &command.value.title_key, "en")
        })
        .collect();
    assert_eq!(
        titles,
        [
            "New File or Directory…",
            "Select Opened File",
            "Expand Selected",
            "Collapse All Nodes"
        ]
    );
    running.update(|window, _| {
        for command in actions {
            let button = window.find(tool_window_action_id(command));
            assert_eq!(button.label(), Some(titles_of(command)), "{command}");
        }
    });
}

/// UI-18: the buttons of the window Project have the icons of the contract 0.4.2 for New and Select Opened File — the
/// plus and the target of the reference —, and every one is a picture of the reference of one color.
#[gpui_kit::test]
fn ui18_the_buttons_of_the_window_project_have_the_icons_of_the_reference(cx: &mut TestAppContext) {
    use webcyclone_core::api::icons::{ActionIcon, Icon};
    let (_profile, running) = start(cx);
    let window = running.app.registry.find::<ToolWindow>(TREE).unwrap();
    let icons: Vec<_> = window
        .value
        .actions
        .iter()
        .map(|action| action.icon.clone())
        .collect();
    let expected = [
        ActionIcon::Add,
        ActionIcon::Locate,
        ActionIcon::ExpandAll,
        ActionIcon::CollapseAll,
    ];
    assert_eq!(icons, expected.map(Icon::Action));
    let pictures = ["add", "locate", "expandAll", "collapseAll"];
    for (icon, name) in icons.iter().zip(pictures) {
        let picture = webcyclone_ui::icons::picture(icon);
        assert_eq!(
            picture.path.as_ref(),
            format!("webcyclone/reference/platform/icons/src/expui/general/{name}.svg"),
            "{icon:?}"
        );
        assert!(picture.tone().is_some(), "{icon:?}: a button draws a mask");
    }
}

fn titles_of(command: &str) -> &'static str {
    match command {
        NEW => "New File or Directory…",
        SELECT_OPENED_FILE => "Select Opened File",
        EXPAND_SELECTED => "Expand Selected",
        _ => "Collapse All Nodes",
    }
}

/// UI-13: the first row of the tree is the root of the project, expanded, with its name and where it is; it collapses
/// and expands as any directory, and opens nothing.
#[gpui_kit::test]
fn ui13_the_first_row_is_the_root_of_the_project(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let name = root(&profile);
    assert_eq!(rows(&running)[..2], [name.clone(), "src".to_owned()]);
    assert_eq!(
        details(&running),
        [shown_root(&profile)],
        "only the root has a detail"
    );

    running.click_row(TREE, &name, 2);
    assert_eq!(rows(&running), std::slice::from_ref(&name), "collapsed");
    assert_eq!(running.opened(), [""; 0]);
    running.click_row(TREE, &name, 2);
    assert_eq!(rows(&running)[1], "src", "expanded again");
}

/// UI-13: in a repository the row of the root is the same: the branch is not in the contract (docs/decisions/0140,
/// question 1 of docs/plans/stage-6a/report-tree.md).
#[cfg(feature = "builtin-git")]
#[gpui_kit::test]
fn ui13_in_a_repository_the_root_row_has_the_name_and_the_path(cx: &mut TestAppContext) {
    let profile = Profile::new();
    crate::diff::make_the_repository_of_the_place(&profile);
    // The plugin git reads the repository on threads of its own (docs/decisions/0053).
    cx.executor().allow_parking();
    let running = profile.start(cx);
    assert_eq!(rows(&running)[0], root(&profile));
    assert_eq!(details(&running), [shown_root(&profile)]);
}

/// The details of the rows of the tree.
fn details(running: &Running) -> Vec<String> {
    running.update(|window, _| {
        let details = window
            .within(tool_window_element_id(TREE))
            .find_all(DETAIL_ID);
        let details = details
            .iter()
            .map(|detail| detail.label().unwrap().to_owned());
        details.collect()
    })
}

/// Where the project is, with `~` for the home: the project tells its root without symbolic links, as the system
/// writes it.
fn shown_root(profile: &Profile) -> String {
    let path = profile.project().canonicalize().unwrap();
    let path = path.display().to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() && rest.starts_with('/') => format!("~{rest}"),
        _ => path,
    }
}

/// UI-13: New File or Directory… asks for a name in the selected directory: a file is made with the directories its
/// name names and opened, `/` at the end makes a directory; the tree shows the new node selected.
#[gpui_kit::test]
fn ui13_a_new_file_and_a_new_directory_are_made_where_the_selection_is(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.click_row(TREE, "src", 1);
    click(&running, NEW);
    let (title, text, error) = asked(&running).expect("asked");
    assert_eq!(
        (title.as_str(), text.as_str(), error),
        ("New File or Directory", "", None)
    );
    answer(&running, "x/new.ts");
    assert!(prompt(&running).is_none());
    assert!(profile.project().join("src/x/new.ts").is_file());
    let tab = running.tab("src/x/new.ts");
    assert!(tab.is_some(), "the file is open");
    assert_eq!(running.selected_row(TREE).as_deref(), Some("new.ts"));

    // Beside a selected file: in its directory. A directory with `/` at the end.
    running.click_row(TREE, "new.ts", 1);
    click(&running, NEW);
    answer(&running, "lib/");
    assert!(profile.project().join("src/x/lib").is_dir());
    assert_eq!(running.selected_row(TREE).as_deref(), Some("lib"));
}

/// UI-2, UI-8: the window Project of each of two projects makes the new file where the selection of that window is, by
/// its button and from Find Action: the element of the command comes from the window where it runs. Before
/// docs/decisions/0152 the windows of scripts of npm held it.
#[gpui_kit::test]
fn ui2_ui8_each_of_two_windows_makes_the_new_file_where_its_selection_is(cx: &mut TestAppContext) {
    let (first_profile, first) = start(cx);
    let second_profile = first_profile.of_the_same_user();
    let lib = second_profile.project().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("util.ts"), "let u;\n").unwrap();
    let second = second_profile.open_in(&first);
    first.click_row(TREE, "src", 1);
    second.click_row(TREE, "lib", 1);

    click(&first, NEW);
    answer(&first, "one.ts");
    second.run_from_palette("New File or Directory");
    answer(&second, "two.ts");
    assert!(first_profile.project().join("src/one.ts").is_file());
    assert!(second_profile.project().join("lib/two.ts").is_file());
    assert!(!second_profile.project().join("src/two.ts").exists());
    assert_eq!(second.selected_row(TREE).as_deref(), Some("two.ts"));
}

/// UI-13: a name that is empty, leaves the directory, or the project has asks again with why; nothing is made.
#[gpui_kit::test]
fn ui13_a_name_that_is_not_one_or_is_taken_asks_again_with_why(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let name = root(&profile);
    running.click_row(TREE, &name, 1);
    click(&running, NEW);
    for (typed, why) in [
        ("", "Type a name"),
        (
            "../out.ts",
            "A name is names joined with /, without . and ..",
        ),
        ("a//b.ts", "A name is names joined with /, without . and .."),
        (
            "src",
            "The project has a file or a directory with this name",
        ),
        (FILE, "The project has a file or a directory with this name"),
        (
            "src/main.ts/inner.ts",
            "There is a file where a directory has to be",
        ),
    ] {
        answer(&running, typed);
        let (_, text, error) = asked(&running).expect(typed);
        assert_eq!(
            (text.as_str(), error.as_deref()),
            (typed, Some(why)),
            "{typed:?}"
        );
    }
    assert!(!profile.project().parent().unwrap().join("out.ts").exists());
    running.press("escape");
    assert!(prompt(&running).is_none());
}

/// UI-13: Select Opened File selects the file of the editor in the tree, the directories above it expanded, also after
/// Collapse All collapsed the root.
#[gpui_kit::test]
fn ui13_select_opened_file_shows_the_file_of_the_editor(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let name = root(&profile);
    running.open_file("src/a/b/deep.ts");
    click(&running, COLLAPSE_ALL);
    assert_eq!(rows(&running), std::slice::from_ref(&name));
    click(&running, SELECT_OPENED_FILE);
    let rows = rows(&running);
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    let at = rows.iter().position(|row| row == "deep.ts").unwrap();
    assert_eq!(rows[at - 3..at], ["src", "a", "b"], "{rows:?}");
    // A directory on the way that the person collapsed is expanded again.
    running.click_row(TREE, "a", 2);
    assert!(!rows_now_have(&running, "deep.ts"));
    click(&running, SELECT_OPENED_FILE);
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    // Without an editor, nothing to show: it is said, and the selection stays.
    running.execute(webcyclone_editor::CLOSE_TAB, Vec::new());
    click(&running, SELECT_OPENED_FILE);
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    let said = running.app.services.notifications.history("en").into_iter();
    let said = said.filter(|shown| shown.id.starts_with("project-tree."));
    let said: Vec<_> = said.map(|shown| shown.text).collect();
    assert_eq!(said, ["Open a file to select it in the tree."]);
}

fn rows_now_have(running: &Running, label: &str) -> bool {
    rows(running).iter().any(|row| row == label)
}

/// UI-13: Expand Selected expands the selected directory and everything below it; Collapse All collapses every
/// directory.
#[gpui_kit::test]
fn ui13_expand_selected_and_collapse_all(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let name = root(&profile);
    running.click_row(TREE, "src", 1);
    click(&running, EXPAND_SELECTED);
    for label in ["a", "b", "deep.ts", "c", "other.ts", "main.ts"] {
        assert!(
            rows_now_have(&running, label),
            "{label}: {:?}",
            rows(&running)
        );
    }
    click(&running, COLLAPSE_ALL);
    assert_eq!(rows(&running), std::slice::from_ref(&name));
    assert_eq!(
        running.selected_row(TREE),
        Some(name),
        "the selection in sight"
    );
}

/// UI-13: the commands of the core that the tree runs make a file with the directories its path names, or a directory,
/// and tell the tree at once; a path the project has is refused with why, and nothing is written.
#[gpui_kit::test]
fn ui13_the_core_makes_a_file_or_a_directory_and_refuses_what_is_there(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.click_row(TREE, "src", 2);
    let path = |path: &str| vec![Argument::new("path", path)];
    running.execute(webcyclone_editor::CREATE_FILE, path("src/x/y.ts"));
    let made = std::fs::read_to_string(profile.project().join("src/x/y.ts"));
    assert_eq!(made.unwrap(), "");
    assert!(running.tab("src/x/y.ts").is_some(), "the file is open");
    assert!(rows_now_have(&running, "x"), "{:?}", rows(&running));

    running.execute(webcyclone_editor::CREATE_DIRECTORY, path("lib/deeper"));
    assert!(profile.project().join("lib/deeper").is_dir());
    assert!(rows_now_have(&running, "lib"), "{:?}", rows(&running));
    assert!(running.tab("lib/deeper").is_none());

    let before = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    running.execute(webcyclone_editor::CREATE_FILE, path(FILE));
    let told = running.the_message();
    assert!(
        told.contains("the project has a file with this path"),
        "{told}"
    );
    let after = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(after, before);
}

/// UI-13 (docs/decisions/0140): the keys of the keymap data for the buttons — New in the window Project, Expand All
/// and Collapse All in a tree — run their commands there; in the editor the same keys fold the code and leave the
/// tree as it is.
#[gpui_kit::test]
fn ui13_the_keys_of_the_data_work_in_the_tree_and_not_in_the_editor(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let name = root(&profile);
    running.click_row(TREE, "src", 1);
    running.press("cmd-=");
    assert!(rows_now_have(&running, "deep.ts"), "{:?}", rows(&running));
    running.press("cmd--");
    assert_eq!(rows(&running), std::slice::from_ref(&name));
    running.press("cmd-n");
    let (title, _, _) = asked(&running).expect("asked");
    assert_eq!(title, "New File or Directory");
    running.press("escape");

    running.click_row(TREE, &name, 2);
    let before = rows(&running);
    running.open_file(FILE);
    for keys in ["cmd--", "cmd-=", "cmd-n"] {
        running.press(keys);
        assert_eq!(rows(&running), before, "{keys}");
    }
    assert!(prompt(&running).is_none());
}

/// UI-13: the tooltip of a button of the title has the title of its command and its shortcut, as the buttons of the
/// stripes and Hide; Select Opened File has no shortcut.
#[gpui_kit::test]
fn ui13_the_tooltips_of_the_buttons_have_their_shortcuts(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    let keys = |keys: &str| Keys::parse(keys).unwrap();
    let expected = [
        (
            NEW,
            tooltip_text("New File or Directory…", Some(&keys("cmd-n"))),
        ),
        (SELECT_OPENED_FILE, "Select Opened File".to_owned()),
        (
            EXPAND_SELECTED,
            tooltip_text("Expand Selected", Some(&keys("cmd-="))),
        ),
        (
            COLLAPSE_ALL,
            tooltip_text("Collapse All Nodes", Some(&keys("cmd--"))),
        ),
    ];
    running.update(|window, _| {
        for (command, tooltip) in expected {
            let button = window.find(tool_window_action_id(command));
            assert_eq!(button.description(), Some(tooltip.as_str()), "{command}");
        }
    });
}

/// UI-13 (docs/decisions/0140): Expand Selected that stops at its limit says so once, and the folder whose level does
/// not fit stays collapsed.
#[gpui_kit::test]
fn ui13_expand_selected_tells_when_it_stops_at_its_limit(cx: &mut TestAppContext) {
    let profile = Profile::new();
    // 3 directories of 800 files: the third does not fit in the 2000 nodes.
    for (directory, prefix) in [("d1", "a"), ("d2", "b"), ("d3", "c")] {
        let directory = profile.project().join("big").join(directory);
        std::fs::create_dir_all(&directory).unwrap();
        for n in 0..800 {
            std::fs::write(directory.join(format!("{prefix}{n}.ts")), "").unwrap();
        }
    }
    let running = profile.start(cx);
    running.click_row(TREE, "big", 1);
    click(&running, EXPAND_SELECTED);
    let said = running.app.services.notifications.history("en").into_iter();
    let said: Vec<_> = said
        .filter(|shown| shown.id == webcyclone_ui::EXPAND_SELECTED_STOPPED)
        .map(|shown| shown.text)
        .collect();
    assert_eq!(
        said,
        [
            "Expand Selected showed 2000 nodes and stopped there: the folders past them stay collapsed. Select one \
          and expand it to go on."
        ]
    );
    // `d1` and `d2` expanded, `d3` not: with the first two collapsed, it is in sight without its files.
    for directory in ["d1", "d2"] {
        let first = format!("{}0.ts", if directory == "d1" { "a" } else { "b" });
        assert!(
            rows_now_have(&running, &first),
            "{first}: {:?}",
            rows(&running)
        );
        running.click_row(TREE, directory, 2);
    }
    assert!(rows_now_have(&running, "d3"), "{:?}", rows(&running));
    assert!(!rows_now_have(&running, "c0.ts"), "{:?}", rows(&running));
}

/// REL-3, UI-13: a tree that is put back after its top came — the person saw it already — asks for the levels of
/// what it expands and selects the node when it comes.
#[gpui_kit::test]
fn ui13_rel3_a_tree_put_back_after_its_top_came_asks_for_what_it_expands(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    assert!(!rows_now_have(&running, "a"));
    let kept = TreeState {
        window: TREE.into(),
        tree: KeptTree {
            expanded: vec!["src".into(), "src/a".into()],
            collapsed: Vec::new(),
            selected: Some("src/a/c".into()),
        },
    };
    running.update(|_, cx| {
        let main_window = running.app.main_window.clone();
        main_window.update(cx, |main_window, cx| main_window.restore_trees(&[kept], cx));
    });
    running.settle();
    for label in ["a", "b", "c", "main.ts"] {
        assert!(
            rows_now_have(&running, label),
            "{label}: {:?}",
            rows(&running)
        );
    }
    assert_eq!(running.selected_row(TREE).as_deref(), Some("c"));
}

//! The menu of the right button and the keys of the window Project (UI-23, PL-5, UI-4, docs/decisions/0147): the row
//! under the pointer is selected and the menu of the window opens at the pointer with the items of the registry for
//! it — New…; Cut, Copy, Copy Path, Copy Path From Project Root, Paste; Find in Directory…; Rename…; Delete…; Open in
//! Right Split, Reveal in Finder; Show Diff of Selected File of git — with their keys at the right, gray where the
//! command does not work on the row. What they do on the disk, with the tabs and with the tree.

use std::{path::Path, rc::Rc, sync::Arc};

use gpui_kit::{
    Entity, MouseButton, Pixels, Point, Role, TestAppContext, point, px,
    test::{ClickOptions, TestWindowExt as _},
};
use webcyclone_app::Startup;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode,
        },
    },
    writes,
};
use webcyclone_ui::{
    MenuLine, ShownItem, pick_lists::TextPromptView, tool_window_element_id,
    tool_window_menu_item_id,
};

use crate::support::{FILE, NOTES_FILE, OTHER_FILE, Profile, Running, TREE};

const NEW: &str = "project-tree.new";
const CUT: &str = "project-tree.cut";
const COPY: &str = "project-tree.copy";
const COPY_PATH: &str = "project-tree.copy-path";
const COPY_RELATIVE_PATH: &str = "project-tree.copy-relative-path";
const PASTE: &str = "project-tree.paste";
const FIND_IN_DIRECTORY: &str = "project-tree.find-in-directory";
const RENAME: &str = "project-tree.rename";
const DELETE: &str = "project-tree.delete";
const OPEN_IN_RIGHT_SPLIT: &str = "project-tree.open-in-right-split";
const REVEAL_IN_FINDER: &str = "project-tree.reveal-in-finder";
#[cfg(feature = "builtin-git")]
const SHOW_FILE_DIFF: &str = "git.show-file-diff";
const OPEN_IN_TERMINAL: &str = "project-tree.open-in-terminal";

/// The project of [`Profile::new`], without saving by itself, with `src/a/deep.ts` and `lib` besides; the tree has
/// `src` and `src/a` expanded.
fn start(cx: &mut TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let deep = profile.project().join("src/a/deep.ts");
    std::fs::create_dir_all(deep.parent().unwrap()).unwrap();
    std::fs::write(deep, "let d;\n").unwrap();
    std::fs::create_dir_all(profile.project().join("lib")).unwrap();
    std::fs::write(profile.project().join("lib/util.ts"), "let u;\n").unwrap();
    let running = profile.start(cx);
    running.click_row(TREE, "src", 2);
    running.click_row(TREE, "a", 2);
    (profile, running)
}

fn rows(running: &Running) -> Vec<String> {
    running.rows(TREE).expect("the tree is shown")
}

fn panel_origin(running: &Running) -> Point<Pixels> {
    running.update(|window, _| window.find(tool_window_element_id(TREE)).bounds().origin)
}

/// The right button pressed and let go at a place of the window, as a person does.
fn right_click_at(running: &Running, at: Point<Pixels>) {
    let origin = panel_origin(running);
    running.update(|window, cx| {
        let options = ClickOptions::new()
            .with_button(MouseButton::Right)
            .with_offset(at - origin);
        window.click_with_options(tool_window_element_id(TREE), options, cx);
    });
    running.settle();
}

fn right_click_row(running: &Running, label: &str) {
    let at = running.update(|window, _| {
        let rows = window
            .within(tool_window_element_id(TREE))
            .find_all_by_role(Role::TreeItem);
        let row = rows.into_iter().find(|row| row.label() == Some(label));
        row.expect(label).bounds().center()
    });
    right_click_at(running, at);
}

/// Below the last row.
fn right_click_below_the_rows(running: &Running) {
    let at = running.update(|window, _| {
        let bounds = window.find(tool_window_element_id(TREE)).bounds();
        point(bounds.left() + px(40.), bounds.bottom() - px(20.))
    });
    right_click_at(running, at);
}

fn menu(running: &Running) -> Option<Vec<MenuLine>> {
    running.update(|_, cx| {
        let panel = running
            .app
            .main_window
            .read(cx)
            .tool_window(TREE, cx)?
            .clone();
        panel.read(cx).menu()
    })
}

/// The lines of the open menu: `—` between groups, `(off)` after an item that is inactive.
fn shown(running: &Running) -> Vec<String> {
    let lines = menu(running).expect("the menu is open");
    let lines = lines.into_iter().map(|line| match line {
        MenuLine::Separator => "—".to_owned(),
        MenuLine::Item(ShownItem {
            title,
            is_available: true,
            ..
        }) => title,
        MenuLine::Item(ShownItem { title, .. }) => format!("{title} (off)"),
    });
    lines.collect()
}

fn item(running: &Running, command: &str) -> ShownItem {
    let lines = menu(running).expect("the menu is open");
    let found = lines.into_iter().find_map(|line| match line {
        MenuLine::Item(item) if item.command == command => Some(item),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("{command} is not in the menu"))
}

fn click_item(running: &Running, command: &str) {
    running.update(|window, cx| window.click(tool_window_menu_item_id(command), cx));
    running.settle();
}

/// The menu of a file of the reference, in its order: `with_git` adds the group of git.
fn menu_of_a_file(with_git: bool) -> Vec<String> {
    let mut menu: Vec<String> = [
        "New File or Directory…",
        "—",
        "Cut File",
        "Copy File",
        "Copy Path",
        "Copy Path From Project Root",
        "Paste File",
        "—",
        "Find in Directory…",
        "—",
        "Rename File…",
        "—",
        "Delete…",
        "—",
        "Open in Right Split",
        "Reveal in Finder",
        "Open in Terminal",
    ]
    .map(str::to_owned)
    .to_vec();
    if with_git {
        menu.extend(["—", "Show Diff of Selected File"].map(str::to_owned));
    }
    menu
}

fn prompt(running: &Running) -> Option<Entity<TextPromptView>> {
    let prompt = running.update(|_, cx| running.app.main_window.read(cx).text_prompt());
    prompt.filter(|prompt| running.update(|_, cx| prompt.read(cx).is_open()))
}

/// The title, the text, the selected part of the text and the error of the open field.
fn asked(running: &Running) -> Option<(String, String, String, Option<String>)> {
    let prompt = prompt(running)?;
    running.update(|_, cx| {
        let prompt = prompt.read(cx);
        let input = prompt.input().read(cx);
        let text = input.value().to_string();
        let selected = text[input.selected_range()].to_owned();
        let error = prompt.error().map(str::to_owned);
        Some((prompt.title().to_owned(), text, selected, error))
    })
}

/// Types the name in the open field and presses Enter.
fn answer(running: &Running, name: &str) {
    running.press("cmd-a");
    match name {
        "" => running.press("backspace"),
        name => running.type_text(name),
    }
    running.press("enter");
}

fn exists(profile: &Profile, path: &str) -> bool {
    profile.project().join(path).exists()
}

/// UI-23, PL-5: the right button on a row selects it, moves the focus into the window and opens the menu of the window
/// at the pointer: the items of the registry for the window Project in the groups and the order of the reference,
/// each working on a file.
#[gpui_kit::test]
fn ui23_the_right_button_selects_the_row_and_opens_the_menu_of_a_file(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    running.open_file(FILE);
    assert_ne!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    right_click_row(&running, "deep.ts");
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    assert_eq!(shown(&running), menu_of_a_file(crate::support::HAS_GIT));
    // The menu has the focus, inside the window: its keys come first (`panel/menu.rs`).
    let context = running.context();
    assert_eq!(context.values("tool-window").next(), Some(TREE));
    running.update(|window, _| {
        let menu = window.find(webcyclone_ui::TOOL_WINDOW_MENU_ID);
        let row = window
            .within(tool_window_element_id(TREE))
            .find_all_by_role(Role::TreeItem);
        let row = row
            .iter()
            .find(|row| row.label() == Some("deep.ts"))
            .unwrap();
        assert!(menu.bounds().top() >= row.bounds().top(), "at the pointer");
        let item = window.find(tool_window_menu_item_id(CUT));
        assert_eq!(item.label(), Some("Cut File"), "a reader hears the title");
    });
}

/// UI-23: on a directory Open in Right Split and Show Diff of Selected File are inactive: they open files.
#[gpui_kit::test]
fn ui23_the_menu_of_a_directory_cannot_open_it_in_a_split(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    right_click_row(&running, "a");
    assert_eq!(running.selected_row(TREE).as_deref(), Some("a"));
    let mut expected = menu_of_a_file(crate::support::HAS_GIT);
    for line in &mut expected {
        if line == "Open in Right Split" || line == "Show Diff of Selected File" {
            line.push_str(" (off)");
        }
    }
    assert_eq!(shown(&running), expected);
}

/// UI-23 (decisions 39, 41 of docs/plans/stage-6a.md): the right button below the rows is the menu of the root of the
/// project, which is not cut, copied, renamed or deleted; Paste, Find, Copy Path and Reveal work on it. An inactive
/// item does nothing when it is clicked.
#[gpui_kit::test]
fn ui23_below_the_rows_is_the_menu_of_the_root_of_the_project(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    right_click_below_the_rows(&running);
    assert_eq!(running.selected_row(TREE), Some(profile.root_row()));
    let mut expected = menu_of_a_file(crate::support::HAS_GIT);
    for line in &mut expected {
        let off = [
            "Cut File",
            "Copy File",
            "Copy Path From Project Root",
            "Rename File…",
            "Delete…",
            "Open in Right Split",
            "Show Diff of Selected File",
        ];
        if off.contains(&line.as_str()) {
            line.push_str(" (off)");
        }
    }
    assert_eq!(shown(&running), expected);
    click_item(&running, DELETE);
    assert!(menu(&running).is_some(), "an inactive item keeps the menu");
    assert_eq!(running.dialog(), None, "and asks nothing");
}

/// UI-23, UI-1: at the right of an item its strongest keys, as Find Action shows them; the keys of the keymap data
/// the keymap is made from (NOTICE), only in the window Project.
#[gpui_kit::test]
fn ui23_the_items_show_their_keys(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    let keys = |command| item(&running, command).keys;
    for (command, shown) in [
        (NEW, Some("⌘N")),
        (CUT, Some("⌘X")),
        (COPY, Some("⌘C")),
        (COPY_PATH, Some("⇧⌘C")),
        (COPY_RELATIVE_PATH, None),
        (PASTE, Some("⌘V")),
        (FIND_IN_DIRECTORY, None),
        (RENAME, Some("⇧F6")),
        (DELETE, Some("⌫")),
        (OPEN_IN_RIGHT_SPLIT, Some("⇧⏎")),
        (REVEAL_IN_FINDER, None),
        (OPEN_IN_TERMINAL, None),
    ] {
        assert_eq!(keys(command).as_deref(), shown, "{command}");
    }
    running.update(|window, _| {
        let item = window.find(tool_window_menu_item_id(CUT));
        assert_eq!(item.description(), Some("⌘X"), "a reader hears the keys");
    });
}

/// UI-23: Escape and a click outside close the menu, and the focus is in the window again; the arrows and Enter run
/// an item.
#[gpui_kit::test]
fn ui23_escape_and_a_click_outside_close_the_menu_and_the_arrows_choose(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    running.press("escape");
    assert_eq!(menu(&running), None);
    assert_eq!(
        running.context().element(),
        Some("src/a/deep.ts"),
        "the window has the focus"
    );

    right_click_row(&running, "deep.ts");
    running.update(|window, cx| window.click(webcyclone_ui::tool_window_name_id(TREE), cx));
    running.settle();
    assert_eq!(menu(&running), None, "a click outside");

    right_click_row(&running, "deep.ts");
    // The pointer away from the menu, whose items it would select (gpui-kit selects the item under it).
    running.update(|window, cx| {
        let away = gpui_kit::MouseMoveEvent {
            position: point(px(1.), px(1.)),
            pressed_button: None,
            modifiers: gpui_kit::Modifiers::default(),
        };
        window.dispatch_event(gpui_kit::InputEvent::to_platform_input(away), cx);
    });
    // New…, Cut, Copy, Copy Path, Copy Path From Project Root.
    running.press("down down down down down");
    running.press("enter");
    assert_eq!(menu(&running), None);
    assert_eq!(running.clipboard().as_deref(), Some("src/a/deep.ts"));
    let context = running.context();
    assert_eq!(context.element(), Some("src/a/deep.ts"), "{context:?}");
}

/// The window of [`with_a_window_without_items`]: a tree of two rows whose plugin gives its menu no items.
const BARE: &str = "bare.tree";
const TOGGLE_BARE: &str = "bare.toggle";

/// The built-in plugins and a plugin of the test with [`BARE`] on the left.
fn with_a_window_without_items(registry: &Registry, host: &Host) -> Vec<ApiError> {
    struct Bare(Host);

    fn unexpected(window: &str) -> ApiError {
        ApiError::new(
            "tool-windows.wrong-content",
            format!("tool window {window}"),
            "the window is a tree",
            "a request of its kind of content",
            "ask for what the window has",
        )
    }

    impl CommandHandler for Bare {
        fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move { self.0.tool_windows.toggle(BARE.into()) })
        }
    }

    impl ToolWindowHandler for Bare {
        fn tree_children(
            &self,
            _: String,
            parent: Option<String>,
        ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
            let rows = match parent {
                None => ["build", "test"].map(|id| TreeNode::new(id, id)).into(),
                Some(_) => Vec::new(),
            };
            Box::pin(async move { Ok(rows) })
        }

        fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
            Box::pin(async move { Err(unexpected(&window)) })
        }

        fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
            Box::pin(async move { Err(unexpected(&window)) })
        }

        fn table_rows(
            &self,
            window: String,
            _: Option<TableSort>,
            _: u32,
            _: u32,
        ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
            Box::pin(async move { Err(unexpected(&window)) })
        }

        fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
            Box::pin(async move { Err(unexpected(&window)) })
        }

        fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move { Ok(()) })
        }
    }

    let window = ToolWindow {
        id: BARE.into(),
        title_key: "title".into(),
        location: Dock::Left,
        icon: None,
        toggle_command: TOGGLE_BARE.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: Vec::new(),
    };
    let toggle = Command {
        id: TOGGLE_BARE.into(),
        title_key: "title".into(),
        condition: None,
        parameters: Vec::new(),
    };
    let bare = Arc::new(Bare(registry.host_of(host, "bare")));
    let plugin = Plugin {
        manifest: Manifest {
            id: "bare".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![window.into(), toggle.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Bare\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(bare.clone()),
            tool_window_handler: Some(bare),
            ..Handlers::default()
        },
    };
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    errors.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    errors
}

/// UI-23, PL-5: the right button in a window whose plugin gives its menu no items selects the row and opens nothing.
/// The window of the test is a tree of a plugin, as the window of scripts of npm was before docs/decisions/0152.
#[gpui_kit::test]
fn ui23_a_window_without_items_opens_no_menu(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: with_a_window_without_items,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.execute(TOGGLE_BARE, Vec::new());
    running.settle();
    let at = running.update(|window, _| {
        let rows = window
            .within(tool_window_element_id(BARE))
            .find_all_by_role(Role::TreeItem);
        let row = rows.into_iter().find(|row| row.label() == Some("test"));
        row.expect("test").bounds().center()
    });
    running.update(|window, cx| {
        let origin = window.find(tool_window_element_id(BARE)).bounds().origin;
        let options = ClickOptions::new()
            .with_button(MouseButton::Right)
            .with_offset(at - origin);
        window.click_with_options(tool_window_element_id(BARE), options, cx);
    });
    running.settle();
    assert_eq!(running.selected_row(BARE).as_deref(), Some("test"));
    let open = running.update(|_, cx| {
        let panel = running.app.main_window.read(cx).tool_window(BARE, cx);
        panel.and_then(|panel| panel.read(cx).menu())
    });
    assert_eq!(open, None);
}

/// UI-23: Copy Path puts the absolute path on the clipboard, Copy Path From Project Root the one from the root; by
/// the menu and by the keys.
#[gpui_kit::test]
fn ui23_copy_path_puts_the_path_on_the_clipboard(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, COPY_RELATIVE_PATH);
    assert_eq!(running.clipboard().as_deref(), Some("src/a/deep.ts"));
    running.press("cmd-shift-c");
    let absolute = running.clipboard().unwrap();
    let real = profile
        .project()
        .canonicalize()
        .unwrap()
        .join("src/a/deep.ts");
    let given = profile.project().join("src/a/deep.ts");
    assert!(
        Path::new(&absolute) == real || Path::new(&absolute) == given,
        "{absolute}"
    );
    // The root: its directory.
    right_click_below_the_rows(&running);
    click_item(&running, COPY_PATH);
    let root = running.clipboard().unwrap();
    assert!(absolute.starts_with(&format!("{root}/")), "{root}");
}

/// UI-23 (decision 38): Copy and Paste on a directory copies the file into it, the copy is selected; Copy puts the
/// path on the clipboard. A copy in its own directory asks for another name and makes nothing until it has one.
#[gpui_kit::test]
fn ui23_copy_and_paste_copies_and_asks_for_a_name_that_is_taken(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, COPY);
    assert!(running.clipboard().unwrap().ends_with("/src/a/deep.ts"));
    right_click_row(&running, "lib");
    click_item(&running, PASTE);
    assert!(exists(&profile, "lib/deep.ts"), "copied");
    assert!(exists(&profile, "src/a/deep.ts"), "and still there");
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deep.ts"));
    assert_eq!(running.context().element(), Some("lib/deep.ts"));

    // In its own directory: the name is taken.
    running.click_row(TREE, "util.ts", 1);
    running.press("cmd-c");
    running.press("cmd-v");
    let (title, text, selected, error) = asked(&running).expect("asked for a name");
    assert_eq!(
        (title.as_str(), text.as_str(), selected.as_str()),
        ("Paste Under Another Name", "util.ts", "util")
    );
    assert_eq!(
        error.as_deref(),
        Some("The directory has a file or a directory with this name: choose another one")
    );
    answer(&running, "deep.ts");
    let (_, _, _, again) = asked(&running).expect("asked again");
    assert!(again.is_some(), "taken too");
    answer(&running, "util2.ts");
    assert_eq!(prompt(&running).map(|_| ()), None);
    assert_eq!(
        std::fs::read_to_string(profile.project().join("lib/util2.ts")).unwrap(),
        "let u;\n"
    );
}

/// UI-23 (decision 38): Cut mutes the row and says so to a reader; Paste moves the file into the directory, its tab
/// follows it with the changes that are not saved, and the row is not muted any more. Cut and Paste where it is
/// changes nothing.
#[gpui_kit::test]
fn ui23_cut_and_paste_moves_the_file_with_its_tab(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.open_file("src/a/deep.ts");
    running.type_text("// mine\n");
    right_click_row(&running, "deep.ts");
    click_item(&running, CUT);
    let described = running.row_descriptions(TREE).unwrap();
    let deep = described
        .iter()
        .find(|(label, _)| label == "deep.ts")
        .unwrap();
    assert_eq!(deep.1.as_deref(), Some("cut"));

    // Where it is: nothing moves, and it is not cut any more.
    right_click_row(&running, "a");
    click_item(&running, PASTE);
    assert!(exists(&profile, "src/a/deep.ts"));
    let described = running.row_descriptions(TREE).unwrap();
    assert!(
        described
            .iter()
            .all(|(_, description)| description.is_none())
    );

    running.focus_tool_window(TREE);
    running.click_row(TREE, "deep.ts", 1);
    running.press("cmd-x");
    running.click_row(TREE, "lib", 1);
    running.press("cmd-v");
    assert!(!exists(&profile, "src/a/deep.ts"), "moved");
    assert_eq!(
        std::fs::read_to_string(profile.project().join("lib/deep.ts")).unwrap(),
        "let d;\n",
        "the changes are not saved"
    );
    assert!(running.tab("src/a/deep.ts").is_none());
    let tab = running
        .tab("lib/deep.ts")
        .expect("the tab follows the file");
    let text = running.update(|_, cx| {
        tab.read(cx)
            .document()
            .read(cx)
            .editor()
            .read(cx)
            .text()
            .to_string()
    });
    assert_eq!(text, "// mine\nlet d;\n");
    let described = running.row_descriptions(TREE).unwrap();
    assert!(
        described
            .iter()
            .all(|(_, description)| description.is_none())
    );
    // Paste again: nothing is cut any more.
    running.press("cmd-v");
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-23: Paste without a Cut or a Copy says so, also after the person copied something else; a directory is not
/// pasted into itself.
#[gpui_kit::test]
fn ui23_paste_without_anything_to_paste_or_into_itself_says_so(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let shown = |running: &Running| -> Vec<String> {
        running
            .app
            .services
            .notifications
            .shown("en")
            .into_iter()
            .map(|shown| shown.id)
            .collect()
    };
    right_click_row(&running, "lib");
    click_item(&running, PASTE);
    assert_eq!(shown(&running), ["project-tree.nothing-to-paste"]);

    right_click_row(&running, "a");
    click_item(&running, COPY);
    running.update(|_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("x".into())));
    right_click_row(&running, "lib");
    click_item(&running, PASTE);
    assert!(!exists(&profile, "lib/a"), "the clipboard has another text");

    right_click_row(&running, "a");
    click_item(&running, COPY);
    right_click_row(&running, "deep.ts");
    click_item(&running, PASTE);
    assert!(shown(&running).contains(&"project-tree.into-itself".to_owned()));
    assert!(!exists(&profile, "src/a/a"));
}

/// UI-23 (decision 37): Rename… asks with the name the row has and its name without the extension selected; the tab
/// of the file stays open with the new path, the changes that are not saved and the history of undo; the tree selects
/// the new row.
#[gpui_kit::test]
fn ui23_rename_keeps_the_tab_its_changes_and_its_undo(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.open_file("src/a/deep.ts");
    running.type_text("// mine\n");
    right_click_row(&running, "deep.ts");
    click_item(&running, RENAME);
    let (title, text, selected, error) = asked(&running).expect("asked");
    assert_eq!(
        (title.as_str(), text.as_str(), selected.as_str(), error),
        ("Rename", "deep.ts", "deep", None)
    );
    running.type_text("deeper");
    running.press("enter");
    assert!(exists(&profile, "src/a/deeper.ts"));
    assert!(!exists(&profile, "src/a/deep.ts"));
    assert_eq!(running.selected_row(TREE).as_deref(), Some("deeper.ts"));
    assert!(running.tab("src/a/deep.ts").is_none());
    let tab = running
        .tab("src/a/deeper.ts")
        .expect("the tab has the new path");
    let text = |running: &Running| {
        running.update(|_, cx| {
            tab.read(cx)
                .document()
                .read(cx)
                .editor()
                .read(cx)
                .text()
                .to_string()
        })
    };
    assert_eq!(text(&running), "// mine\nlet d;\n");
    running.open_file("src/a/deeper.ts");
    // The new line typed last is the step of undo after the rename.
    running.press("cmd-z");
    assert_eq!(text(&running), "// minelet d;\n", "undo goes on");
}

/// UI-23 (decision 37): a name the directory has keeps the field open with why under it; nothing is renamed. A name
/// that is not one asks again too, the same name changes nothing.
#[gpui_kit::test]
fn ui23_rename_to_a_taken_name_keeps_the_field(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.click_row(TREE, "lib", 1);
    running.click_row(TREE, "lib", 2);
    running.click_row(TREE, "util.ts", 1);
    running.press("shift-f6");
    for (typed, why) in [
        ("", "Type a name"),
        ("x/y.ts", "A name without / and \\, and not . or .."),
    ] {
        answer(&running, typed);
        let (_, _, _, error) = asked(&running).expect("asked again");
        assert_eq!(error.as_deref(), Some(why), "{typed:?}");
    }
    std::fs::write(profile.project().join("lib/taken.ts"), "").unwrap();
    answer(&running, "taken.ts");
    let (_, text, _, error) = asked(&running).expect("the field stays");
    assert_eq!(text, "taken.ts");
    assert_eq!(
        error.as_deref(),
        Some("The directory has a file with this name")
    );
    assert_eq!(
        std::fs::read_to_string(profile.project().join("lib/taken.ts")).unwrap(),
        ""
    );
    answer(&running, "util.ts");
    assert!(prompt(&running).is_none());
    assert!(exists(&profile, "lib/util.ts"));
}

/// UI-23: a directory renamed keeps the tabs of its files open with their new paths.
#[gpui_kit::test]
fn ui23_rename_of_a_directory_keeps_the_tabs_of_its_files(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.open_file("src/a/deep.ts");
    running.type_text("// mine\n");
    right_click_row(&running, "a");
    click_item(&running, RENAME);
    answer(&running, "b");
    assert!(exists(&profile, "src/b/deep.ts"));
    assert!(running.tab("src/b/deep.ts").is_some());
    assert_eq!(running.selected_row(TREE).as_deref(), Some("b"));
}

/// UI-23 (decision 36): Delete… asks with the name; Cancel keeps the file. Delete moves it to the Trash, the tree has
/// it no more, and its tab closes, the changes with it, as the question said.
#[gpui_kit::test]
fn ui23_delete_asks_and_moves_the_file_to_the_trash(cx: &mut TestAppContext) {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let (profile, running) = start(cx);
    running.open_file("src/a/deep.ts");
    running.type_text("// mine\n");
    right_click_row(&running, "deep.ts");
    click_item(&running, DELETE);
    assert_eq!(
        running.dialog().as_deref(),
        Some("Delete the file “deep.ts”?")
    );
    let detail = |running: &Running| {
        running.update(|window, _| {
            let detail = window.find(webcyclone_editor::DELETE_DETAIL_ID);
            detail.label().unwrap().to_owned()
        })
    };
    assert_eq!(
        detail(&running),
        "It goes to the Trash. The changes that are not saved in its open file are lost."
    );
    running.update(|window, cx| window.click(webcyclone_editor::KEEP_ID, cx));
    running.settle();
    assert_eq!(running.dialog(), None);
    assert!(exists(&profile, "src/a/deep.ts"), "kept");

    running.focus_tool_window(TREE);
    running.click_row(TREE, "deep.ts", 1);
    running.press("delete");
    running.update(|window, cx| window.click(webcyclone_editor::DELETE_ID, cx));
    running.settle();
    assert!(!exists(&profile, "src/a/deep.ts"), "gone");
    assert_eq!(trashed.trashed(), [profile.project().join("src/a/deep.ts")]);
    assert!(running.tab("src/a/deep.ts").is_none(), "its tab closed");
    assert!(!rows(&running).contains(&"deep.ts".to_owned()));
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-23 (decision 36): a directory says that it goes with all it has, and the changes of the files in it.
#[gpui_kit::test]
fn ui23_delete_of_a_directory_says_it_goes_with_what_it_has(cx: &mut TestAppContext) {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let (profile, running) = start(cx);
    std::fs::write(profile.project().join("src/a/two.ts"), "let t;\n").unwrap();
    for file in ["src/a/deep.ts", "src/a/two.ts"] {
        running.open_file(file);
        running.type_text("// mine\n");
    }
    right_click_row(&running, "a");
    click_item(&running, DELETE);
    assert_eq!(
        running.dialog().as_deref(),
        Some("Delete the directory “a”?")
    );
    let detail = running.update(|window, _| {
        let detail = window.find(webcyclone_editor::DELETE_DETAIL_ID);
        detail.label().unwrap().to_owned()
    });
    assert_eq!(
        detail,
        "It goes to the Trash with all that it has. The changes that are not saved in 2 of its open files are lost."
    );
    running.update(|window, cx| window.click(webcyclone_editor::DELETE_ID, cx));
    running.settle();
    assert!(!exists(&profile, "src/a"));
    assert!(running.tab("src/a/deep.ts").is_none() && running.tab("src/a/two.ts").is_none());
}

/// UI-23 (decision 40): a write the system refuses this process is tried again and then is the one card of the window,
/// as every write; nothing moved.
#[gpui_kit::test]
fn ui23_a_refused_move_is_the_card_of_the_window(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let refusal = writes::refuse(profile.project(), 1);
    running.click_row(TREE, "deep.ts", 1);
    running.press("cmd-x");
    running.click_row(TREE, "lib", 1);
    running.press("cmd-v");
    running.wait_seconds(writes::LIMIT);
    let cards = running.update(|window, _| window.find_all(webcyclone_ui::WRITE_REFUSAL_ID));
    assert_eq!(cards.len(), 1);
    assert_eq!(running.messages(), [""; 0], "no card of its own");
    assert!(exists(&profile, "src/a/deep.ts"));
    drop(refusal);
}

/// UI-23 (decision 39): what moves or deletes the files of the project only a person runs: an agent gets
/// `control.person-only` (the acceptance of stage 5 runs each of them by each face), a third-party plugin cannot ask
/// for them. Copy only puts a text on the clipboard: `control.clipboard`.
#[test]
fn ui23_moving_and_deleting_files_are_the_persons() {
    for command in [
        "editor.move-file",
        "editor.delete-file",
        CUT,
        PASTE,
        "project-tree.paste-as",
        RENAME,
        "project-tree.rename-to",
        DELETE,
    ] {
        assert!(
            webcyclone_core::PERSON_ONLY_COMMANDS.contains(&command),
            "{command}"
        );
    }
    let closed = webcyclone_control_api::policy::CLOSED.iter();
    let clipboard: Vec<_> = closed
        .filter(|row| row.code == webcyclone_core::ErrorCode::ControlClipboard)
        .map(|row| row.command)
        .collect();
    for command in [COPY, COPY_PATH, COPY_RELATIVE_PATH] {
        assert!(clipboard.contains(&command), "{command}");
    }
}

/// UI-23, UI-1: the keys of the items work where the focus is in the window Project; in the editor Cmd+C copies its
/// text as before.
#[gpui_kit::test]
fn ui23_the_keys_work_in_the_window_and_not_in_the_editor(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    running.focus_tool_window(TREE);
    running.click_row(TREE, "deep.ts", 1);
    running.press("cmd-c");
    assert!(running.clipboard().unwrap().ends_with("/src/a/deep.ts"));
    running.open_file(NOTES_FILE);
    running.press("cmd-a");
    running.press("cmd-c");
    assert_eq!(running.clipboard().as_deref(), Some("let o;\n"));
}

/// UI-23: Open in Right Split opens the file of the row in a split on the right; its keys are Shift+Enter.
#[gpui_kit::test]
fn ui23_open_in_right_split_opens_the_file_on_the_right(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    running.open_file(OTHER_FILE);
    right_click_row(&running, "deep.ts");
    click_item(&running, OPEN_IN_RIGHT_SPLIT);
    // `*`: the tab in front of its split, `!`: the one with the focus.
    assert_eq!(running.layout(), "[src/other.ts*] | [src/a/deep.ts*!]");

    running.focus_tool_window(TREE);
    running.click_row(TREE, "lib", 2);
    running.click_row(TREE, "util.ts", 1);
    running.press("shift-enter");
    assert!(
        running.layout().ends_with("[lib/util.ts*!]"),
        "{}",
        running.layout()
    );

    // From Find Action, with the row selected: the scenario has no place with a file selected
    // (`scenario::AVAILABLE_ELSEWHERE`).
    running.focus_tool_window(TREE);
    running.click_row(TREE, "notes.txt", 1);
    running.run_from_palette("Open in Right Split");
    let layout = running.layout();
    assert!(layout.ends_with("[src/notes.txt*!]"), "{layout}");
}

/// UI-23: Find in Directory… opens Find in Files with the scope of the directory of the row, of a file its directory.
#[gpui_kit::test]
fn ui23_find_in_directory_searches_in_the_directory_of_the_row(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, FIND_IN_DIRECTORY);
    assert_eq!(
        running.search_palette().as_deref(),
        Some("Find in Files: src/a")
    );
    running.press("escape");
    right_click_row(&running, "lib");
    click_item(&running, FIND_IN_DIRECTORY);
    assert_eq!(
        running.search_palette().as_deref(),
        Some("Find in Files: lib")
    );
}

/// UI-23: Reveal in Finder shows the file of the row, the root its directory.
#[gpui_kit::test]
fn ui23_reveal_in_finder_shows_the_file_of_the_row(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, REVEAL_IN_FINDER);
    right_click_below_the_rows(&running);
    click_item(&running, REVEAL_IN_FINDER);
    assert_eq!(
        profile.revealed(),
        [
            profile.project().join("src/a/deep.ts"),
            profile.project().to_owned()
        ]
    );
}

/// UI-23: the item of git shows the difference of the file of the row against its base, as Show Diff does for the
/// file in front.
#[cfg(feature = "builtin-git")]
#[gpui_kit::test]
fn ui23_show_diff_of_the_selected_file_opens_its_difference(cx: &mut TestAppContext) {
    let profile = Profile::new();
    crate::diff::make_the_repository_of_the_place(&profile);
    cx.executor().allow_parking();
    let running = profile.start(cx);
    running.click_row(TREE, "src", 2);
    right_click_row(&running, "other.ts");
    click_item(&running, SHOW_FILE_DIFF);
    let differences = running.differences();
    assert!(
        differences.iter().any(|tab| tab.contains("other.ts")),
        "{differences:?}"
    );
    // From Find Action, with the row selected (`scenario::AVAILABLE_ELSEWHERE`).
    running.focus_tool_window(TREE);
    running.click_row(TREE, "main.ts", 1);
    running.run_from_palette("Show Diff of Selected File");
    let differences = running.differences();
    assert!(
        differences.iter().any(|tab| tab.contains("main.ts")),
        "{differences:?}"
    );
}

/// UI-23, UI-1 (docs/backlog.md, 2026-11-30): Home, End, Page Up and Page Down in the tree of the window Project.
#[gpui_kit::test]
fn ui23_home_and_end_go_to_the_first_and_the_last_row(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.focus_tool_window(TREE);
    running.click_row(TREE, "deep.ts", 1);
    running.press("end");
    let last = rows(&running).last().cloned();
    assert_eq!(running.selected_row(TREE), last);
    running.press("home");
    assert_eq!(running.selected_row(TREE), Some(profile.root_row()));
    running.press("pagedown");
    assert_eq!(running.selected_row(TREE), last, "fewer rows than a page");
    running.press("pageup");
    assert_eq!(running.selected_row(TREE), Some(profile.root_row()));
}

/// UI-23 (question 4 of the report, by its recommendation): Open in Terminal opens a tab of the terminal with the shell
/// in the directory of the row, of a file its directory, and shows the window with the focus; from the menu and from
/// Find Action.
#[cfg(feature = "builtin-terminal")]
#[gpui_kit::test]
fn ui23_open_in_terminal_opens_a_shell_in_the_directory_of_the_row(cx: &mut TestAppContext) {
    use crate::support::TERMINAL;
    let (_profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, OPEN_IN_TERMINAL);
    let directories = || -> Vec<Option<String>> {
        let played = crate::played_shells::played().running();
        played
            .into_iter()
            .map(|(command, _)| command.directory)
            .collect()
    };
    assert_eq!(directories(), [Some("src/a".to_owned())]);
    let shown = running.update(|_, cx| {
        running
            .app
            .main_window
            .read(cx)
            .is_tool_window_open(TERMINAL, cx)
    });
    assert_eq!(shown, Some(true));
    assert_eq!(
        running.context().values("tool-window").next(),
        Some(TERMINAL),
        "the terminal has the focus"
    );

    running.focus_tool_window(TREE);
    running.click_row(TREE, "lib", 1);
    running.run_from_palette("Open in Terminal");
    assert_eq!(
        directories(),
        [Some("src/a".to_owned()), Some("lib".to_owned())]
    );
}

/// UI-23 (question 8 of the report): the line between two groups of the menu has the color of the borders of the
/// controls of the theme, which differs from the background of the menu in both themes; one line for each separator.
#[gpui_kit::test]
fn ui23_the_line_between_the_groups_is_seen_in_both_themes(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    let separators = shown(&running).iter().filter(|line| *line == "—").count();
    let lines =
        running.update(|window, _| window.find_all(webcyclone_ui::MENU_GROUP_LINE_ID).len());
    assert_eq!(lines, separators);
    for theme in ["themes.dark", "themes.light"] {
        running.execute(
            webcyclone_ui::SELECT_THEME,
            vec![webcyclone_core::api::commands::Argument::new(
                "theme", theme,
            )],
        );
        let theme = running.theme();
        assert_ne!(theme.input, theme.popover, "the line is seen in the menu");
    }
}

/// UI-23 (question 7 of the report): a new file the system refuses this process is tried again, then is the one card of
/// the window, as every write (docs/decisions/0114).
#[gpui_kit::test]
fn ui23_a_refused_new_file_is_the_card_of_the_window(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let refusal = writes::refuse(profile.project(), 1);
    running.click_row(TREE, "lib", 1);
    running.press("cmd-n");
    answer(&running, "refused.ts");
    running.wait_seconds(writes::LIMIT);
    let cards = running.update(|window, _| window.find_all(webcyclone_ui::WRITE_REFUSAL_ID));
    assert_eq!(cards.len(), 1);
    assert_eq!(running.messages(), [""; 0], "no card of its own");
    assert!(!exists(&profile, "lib/refused.ts"));
    drop(refusal);
}

/// UI-23: where the system has no program of the Trash — macOS 13 and 14, its manual page says it comes with 15 —
/// Delete says so in words, the file stays, and nothing is deleted for good.
#[gpui_kit::test]
fn ui23_without_the_program_of_the_trash_delete_says_so_and_keeps_the_file(
    cx: &mut TestAppContext,
) {
    let _missing = writes::trash_without_the_program();
    let (profile, running) = start(cx);
    right_click_row(&running, "deep.ts");
    click_item(&running, DELETE);
    running.update(|window, cx| window.click(webcyclone_editor::DELETE_ID, cx));
    running.settle();
    assert!(exists(&profile, "src/a/deep.ts"), "kept");
    let message = running.the_message();
    assert!(message.contains(writes::NO_TRASH_PROGRAM), "{message}");
    assert!(!message.contains("os error"), "{message}");
}

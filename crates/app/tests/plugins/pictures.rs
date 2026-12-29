//! The pictures a third-party plugin brings in its folder `icons` (`icons.icon.picture`, docs/decisions/0216, section 5)
//! in every place where the contract has an icon, and the ones that cannot be drawn.

use webcyclone_core::api::themes::ColorRole;
use webcyclone_ui::{
    editor::plugin_marks::icon_key,
    icons::Tone,
    plugin::{GO_TO_SYMBOL, MORE_TOOL_WINDOWS},
    shell::{status_bar, stripes},
    tool_windows::{action_key, row_key, table_row_key},
};

use super::kit::*;
use crate::agents::support::FILE;

const PEOPLE: &str = "acme.board.people";

/// The names of the pictures of plugins in the element; the ones of the program have the paths of the reference.
fn own(running: &Running, key: &str) -> Vec<String> {
    let icons = icons(running, key).into_iter();
    icons
        .map(|(name, ..)| name)
        .filter(|name| name.starts_with("icons/"))
        .collect()
}

/// The row of the palette that is open with this name.
fn palette_row(running: &Running, label: &str) -> String {
    let at = found(running).iter().position(|(found, _)| found == label);
    format!("palette-row-{}", at.expect("the row"))
}

/// UI-5, UI-18, PL-9: a picture of a plugin is drawn wherever the plugin names one: on the button of its window, in the
/// title, in the rows of a tree and of a list, in a cell of a table, in the status bar, on the margin of the editor, in
/// More Tool Windows and in Search Everywhere.
#[test]
fn s7_ui18_a_picture_of_a_plugin_is_drawn_wherever_it_names_one() {
    let profile = Profile::new();
    install(&profile.plugins(), BOARD);
    let marked = "export const a = 1;\nexport const b = 2; // FIXME: one too few\n";
    std::fs::write(profile.project().join(FILE), marked).unwrap();
    let running = start(&profile);
    registered(&running, &[BOARD]);

    // Before a line of the code runs: the manifest names these.
    let button = stripes::button_key(TASKS);
    assert_eq!(own(&running, &button), ["icons/board.svg"]);
    let status = status_bar::item_key("acme.board.left");
    assert_eq!(own(&running, &status), ["icons/board.svg"]);

    press_button(&running, TASKS);
    running.until("the tasks", |running| !rows(running, TASKS).is_empty());
    let finish = action_key(TASKS, "acme.board.finish");
    assert_eq!(own(&running, &finish), ["icons/done.svg"]);
    assert_eq!(own(&running, &row_key(TASKS, "cart")), ["icons/task.svg"]);
    assert_eq!(own(&running, &row_key(TASKS, "shop")), [""; 0], "a folder");

    press_button(&running, PEOPLE);
    until_rows(&running, PEOPLE, &["Ada", "Grace", "Edsger"]);
    assert_eq!(own(&running, &row_key(PEOPLE, "Ada")), ["icons/person.svg"]);

    press_button(&running, SIZES);
    running.until("the table", |running| {
        running.drawn(SIZES, "row").len() == 3
    });
    assert_eq!(own(&running, &table_row_key(SIZES, 0)), [""; 0], "to do");
    assert_eq!(own(&running, &table_row_key(SIZES, 1)), ["icons/done.svg"]);

    running.open_file(FILE);
    let mark = icon_key(1);
    running.until("the mark", |running| running.shows(&mark));
    assert_eq!(own(&running, &mark), ["icons/board.svg"]);

    running.execute_by_person(MORE_TOOL_WINDOWS, Vec::new());
    let row = palette_row(&running, "Tasks");
    assert_eq!(own(&running, &row), ["icons/board.svg"]);
    press(&running, "escape");

    running.execute_by_person(GO_TO_SYMBOL, Vec::new());
    running.type_text("login");
    let task = "Remember the login";
    running.until("the task is found", |running| {
        found(running).iter().any(|(label, _)| label == task)
    });
    let row = palette_row(&running, task);
    assert_eq!(own(&running, &row), ["icons/task.svg"]);
}

/// UI-18, UI-142: whatever colors the file of a picture has, it is drawn in the one of the icons of the program, and on
/// the accent of the window with the focus in the color of a text there: it cannot pass for a severity.
#[test]
fn s7_ui142_a_picture_of_a_plugin_has_the_color_of_the_theme() {
    let (_profile, running) = with_plugin(BOARD);
    let (plain, on_the_accent) = {
        let rt = running.rt.borrow();
        let look = &rt.state.look;
        let plain = Tone::Plain.color(look.dark);
        (plain, look.color(ColorRole::AccentForeground))
    };
    let tints = |key: &str| -> Vec<_> {
        let icons = icons(&running, key).into_iter();
        icons.map(|(.., tint)| tint).collect()
    };
    let button = stripes::button_key(TASKS);
    assert_eq!(tints(&button), [Some(plain)], "the window is closed");
    press_button(&running, TASKS);
    running.until("the tasks", |running| !rows(running, TASKS).is_empty());
    // The color changes little by little.
    running.until("the button of the window with the focus", |_| {
        tints(&button) == [Some(on_the_accent)]
    });
    // The file of this picture is blue.
    let row = row_key(TASKS, "login");
    let task = icons(&running, &row).into_iter();
    let task: Vec<_> = task.filter(|(name, ..)| name == "icons/task.svg").collect();
    assert_eq!(task, [("icons/task.svg".to_owned(), 16., Some(plain))]);
}

const DRAWN: &str = "acme.drawn";
const MANIFEST: &str = r#"id = "acme.drawn"
name-key = "name"
version = "1.0.0"
api-version = "0.4.3"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.drawn.choose"
title-key = "choose"

[[pick-list]]
id = "acme.drawn.notes"
title-key = "notes"
"#;
const STRINGS: &str = "name = \"Drawn\"\nchoose = \"Choose\"\nnotes = \"Notes\"\n";
const MAIN: &str = r#"import { pickLists, type PickItem, type Plugin } from "webcyclone:plugin";
const item = (name: string): PickItem => ({
  label: { tag: "data", val: name },
  icon: { tag: "picture", val: `icons/${name}.svg` },
  pinned: false,
  command: { command: "acme.drawn.choose", arguments: [] },
});
export default {
  commandHandler: { run: () => pickLists.show("acme.drawn.notes", undefined, { tag: "center" }) },
  pickListHandler: { items: () => [item("good"), item("huge"), item("missing")] },
} satisfies Plugin;
"#;

/// PL-9, REL-1: an item of a list of a plugin has its picture; a picture that Rune does not draw, and one that is not in
/// the folder, is the icon of plugins, and the list is whole.
#[test]
fn s7_rel1_a_picture_that_cannot_be_drawn_is_the_icon_of_plugins() {
    let profile = Profile::new();
    write(&profile.plugins(), DRAWN, MANIFEST, STRINGS, MAIN);
    let icons_of_it = profile.plugins().join(DRAWN).join("icons");
    std::fs::create_dir_all(&icons_of_it).unwrap();
    let picture =
        |view: u32| format!("<svg viewBox=\"0 0 {view} {view}\"><path d=\"M2 2H14V14H2Z\"/></svg>");
    std::fs::write(icons_of_it.join("good.svg"), picture(16)).unwrap();
    // The core takes it: it is made of shapes only. Rune has a limit of its own.
    std::fs::write(icons_of_it.join("huge.svg"), picture(100_000)).unwrap();
    let running = start(&profile);
    registered(&running, &[DRAWN]);
    // The plugin works, and the window Plugins says which file it is and why.
    let mut statuses = running.app.plugins.statuses().into_iter();
    let status = statuses.rfind(|status| status.id == DRAWN).unwrap();
    let [problem] = status.problems.as_slice() else {
        panic!("one problem: {:?}", status.problems);
    };
    assert_eq!(problem.code, "icons.invalid-picture");
    assert_eq!(problem.place, format!("plugin {DRAWN}, icons/huge.svg"));
    assert!(
        problem.message.starts_with("the window cannot draw it: "),
        "{problem:?}"
    );
    running.execute_by_person("acme.drawn.choose", Vec::new());
    running.until("the list", |running| found(running).len() == 3);
    running.settle();
    let plug = webcyclone_ui::icons::picture(&webcyclone_core::api::icons::Icon::Action(
        webcyclone_core::api::icons::ActionIcon::Plugin,
    ));
    for (label, expected) in [
        ("good", "icons/good.svg"),
        ("huge", plug.path),
        ("missing", plug.path),
    ] {
        let row = palette_row(&running, label);
        let drawn = icons(&running, &row).into_iter();
        let drawn: Vec<String> = drawn.map(|(name, ..)| name).collect();
        assert_eq!(drawn, [expected], "{label}");
    }
}

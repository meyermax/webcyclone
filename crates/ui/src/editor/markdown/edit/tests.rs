//! The editing of a Markdown text in the window (L27, docs/decisions/0208): the keys, the buttons over what is chosen, the
//! settings.

use rune::Runtime;

use super::{
    commands, handles,
    toolbar::{HEADING, KEY, button_key},
};
use crate::{
    editor::{
        code_view::menu,
        markdown::PREVIEW,
        menu::view as context_menu,
        tests::{done, front_text, open, until_text, window},
        typing::change::marked,
    },
    testing::{TestProject, click, press_keys, rect, settle, type_text},
    window::State,
};

/// A window with the file, whose text has the marks of the carets ([`marked`]).
fn with(name: &str, marked: &str, settings: &str) -> (TestProject, Runtime<State>) {
    let (text, carets) = marked::read(marked);
    let project = TestProject::new().file(name, &text).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, name);
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        tab.edit.set_carets(carets[0], carets[1..].iter().copied());
        s.editor.touched();
    });
    settle(&mut rt, 2);
    (project, rt)
}

/// The text in front with the marks of its carets.
fn shown(rt: &Runtime<State>) -> String {
    let tab = rt.state.editor.front().unwrap();
    marked::show(&tab.edit.text, &tab.edit.carets())
}

fn is_there(rt: &Runtime<State>, key: &str) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// L27, LG-078, ED-147: the keys put the marks into a Markdown text; in another one they do what they did.
#[test]
fn l27_lg078_ed147_the_keys_of_the_marks() {
    for (keys, expected) in [
        ("cmd-b", "one **«two»**"),
        ("cmd-i", "one _«two»_"),
        ("cmd-shift-s", "one ~~«two»~~"),
        ("cmd-shift-c", "one `«two»`"),
        ("cmd-shift-u", "one [two](‸)"),
        ("cmd-u", "one ![two](‸)"),
    ] {
        let (_project, mut rt) = with("a.md", "one «two»", "");
        press_keys(&mut rt, keys);
        settle(&mut rt, 2);
        assert_eq!(shown(&rt), expected, "{keys}");
        press_keys(&mut rt, "cmd-z");
        settle(&mut rt, 2);
        assert_eq!(front_text(&rt), "one two", "one step of undo after {keys}");
    }
    let (_project, mut rt) = with("a.ts", "one «two»", "");
    press_keys(&mut rt, "cmd-shift-u");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "one TWO");
}

/// L27, LG-078, ED-146: Enter, Tab, Shift+Tab and Backspace know the lists; with the setting off they are plain keys.
#[test]
fn l27_lg078_ed146_the_keys_of_the_lists() {
    let (_project, mut rt) = with("a.md", "1. a‸\n2. b\n", "");
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "c");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "1. a\n2. c‸\n3. b\n");
    press_keys(&mut rt, "enter");
    press_keys(&mut rt, "tab");
    type_text(&mut rt, "d");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "1. a\n2. c\n   1. d‸\n3. b\n");
    press_keys(&mut rt, "enter");
    press_keys(&mut rt, "shift-tab");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "1. a\n2. c\n   1. d\n3. ‸\n4. b\n");
    press_keys(&mut rt, "backspace");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "1. a\n2. c\n   1. d\n‸\n3. b\n");

    let off = "[editor]\nmarkdown-lists = false\n";
    let (_project, mut rt) = with("a.md", "1. a‸\n2. b\n", off);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "1. a\n\n2. b\n");
}

/// L27: between fences the commands leave the code as it is.
#[test]
fn l27_a_code_has_no_marks() {
    let text = "```js\nlet «a» = 1;\n```\n";
    let (_project, mut rt) = with("a.md", text, "");
    press_keys(&mut rt, "cmd-b");
    done(&mut rt, "editor.markdown-heading-1");
    assert_eq!(shown(&rt), text);
    settle(&mut rt, 30);
    assert!(!is_there(&rt, KEY));
}

/// L27, LG-078, ED-147: the buttons come over a selection that rests, and stay over it after a press.
#[test]
fn l27_lg078_ed147_the_buttons_over_a_selection() {
    let (_project, mut rt) = with("a.md", "one\n\ntwo «three»\n", "");
    assert!(!is_there(&rt, KEY), "the person may still choose");
    settle(&mut rt, 30);
    let [x, y, _, height] = rect(&rt, KEY);
    let caret = rt.state.editor.front().unwrap().id;
    let [left, top, ..] = rect(&rt, &crate::editor::view::text_key(caret));
    assert!(x > left && y + height > top);

    let bold = button_key(commands::BOLD);
    click(&mut rt, &bold);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "one\n\ntwo **«three»**\n");
    assert!(is_there(&rt, KEY), "it does not blink");
    let is_on = |rt: &Runtime<State>| {
        let mut elements = rt.elements().into_iter();
        let button = elements.find(|element| element.key.as_deref() == Some(bold.as_str()));
        button.unwrap().test_id.as_deref() == Some(webcyclone_view_api::CHECKED)
    };
    assert!(is_on(&rt));
    click(&mut rt, &bold);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "one\n\ntwo «three»\n");
    assert!(!is_on(&rt));

    click(&mut rt, HEADING);
    settle(&mut rt, 2);
    let lines = &menu::opened(&rt.state).expect("the menu").lines;
    assert_eq!(lines.len(), 7);
    click(&mut rt, &menu::item_key(2));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "one\n\n## two «three»\n");

    press_keys(&mut rt, "right");
    settle(&mut rt, 2);
    assert!(!is_there(&rt, KEY));
}

/// L27: no buttons with the setting off, in another text and over the preview alone.
#[test]
fn l27_no_buttons_where_they_are_not_wanted() {
    let off = "[editor]\nmarkdown-toolbar = false\n";
    for (name, settings) in [("a.md", off), ("a.txt", "")] {
        let (_project, mut rt) = with(name, "one «two»\n", settings);
        settle(&mut rt, 30);
        assert!(!is_there(&rt, KEY), "{name}");
    }
    let (_project, mut rt) = with("a.md", "one «two»\n", "");
    settle(&mut rt, 30);
    assert!(is_there(&rt, KEY));
    done(&mut rt, PREVIEW);
    settle(&mut rt, 2);
    assert!(!is_there(&rt, KEY));
}

/// L27, LG-079, ED-146: Tab and Enter go over a table and make it even; with the setting off they are plain keys.
#[test]
fn l27_lg079_ed146_the_keys_of_a_table() {
    let (_project, mut rt) = with("a.md", "|a‸|b|\n|-|-|\n", "");
    press_keys(&mut rt, "tab");
    type_text(&mut rt, "cd");
    press_keys(&mut rt, "tab");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "| a | bcd |\n|---|-----|\n| ‸  |     |\n");
    type_text(&mut rt, "e");
    press_keys(&mut rt, "shift-tab");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "| a | bcd‸ |\n|---|-----|\n| e |     |\n");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt),
        "| a | bcd |\n|---|-----|\n| ‸  |     |\n| e |     |\n"
    );

    let off = "[editor]\nmarkdown-tables = false\n";
    let (_project, mut rt) = with("a.md", "|a|‸\n|-|\n", off);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "|a|\n\n|-|\n");
    assert!(!is_there(&rt, handles::COLUMN));
}

/// L27, LG-079, ED-146: the handles are at the column and the row of the caret; a press opens a menu, a drag carries.
#[test]
fn l27_lg079_ed146_the_handles_of_a_table() {
    const TABLE: &str = "x\n\n| a | b |\n|---|---|\n| c‸ | d |\n| e | f |\n";
    let (_project, mut rt) = with("a.md", TABLE, "");
    let column = rect(&rt, handles::COLUMN);
    let row = rect(&rt, handles::ROW);
    assert!(row[1] > column[1] && row[0] < column[0] + column[2]);

    click(&mut rt, handles::COLUMN);
    settle(&mut rt, 2);
    let menu = menu::opened(&rt.state).expect("the menu of the column");
    assert_eq!(menu.items().count(), 9);
    // Insert Column to the Right.
    click(&mut rt, &menu::item_key(1));
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt),
        "x\n\n| a |   | b |\n|---|---|---|\n| c | ‸  | d |\n| e |   | f |\n"
    );
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);

    let drag = |rt: &mut Runtime<State>, key: &str, by: [f32; 2]| {
        let (x, y) = rt.find(key).expect("a handle");
        rt.pointer_down(x, y);
        rt.pointer_move(x + by[0], y + by[1]);
        rt.frame(1. / 60.);
        assert!(is_there(rt, handles::MARK), "where it would come");
        rt.pointer_up(x + by[0], y + by[1]);
        settle(rt, 2);
        assert!(!is_there(rt, handles::MARK));
    };
    drag(&mut rt, handles::ROW, [0., row[3]]);
    assert_eq!(
        shown(&rt),
        "x\n\n| a | b |\n|---|---|\n| e | f |\n| c‸ | d |\n"
    );
    drag(&mut rt, handles::COLUMN, [column[2], 0.]);
    assert_eq!(
        shown(&rt),
        "x\n\n| b | a |\n|---|---|\n| f | e |\n| d | c‸ |\n"
    );
}

/// L27, LG-079, ED-147: the menu of a Markdown text has Insert; the one of another text has not.
#[test]
fn l27_lg079_ed147_the_menu_has_insert() {
    let (_project, mut rt) = with("a.md", "# a\n\n‸\n", "");
    done(&mut rt, commands::CONTENTS);
    let contents = "<!-- TOC -->\n* [a](#a)\n<!-- TOC -->";
    assert_eq!(front_text(&rt), format!("# a\n\n{contents}\n"));
    let has_items = |rt: &Runtime<State>| {
        let items = context_menu::items(&rt.state).into_iter();
        let commands: Vec<String> = items.map(|item| item.command).collect();
        let inserts = commands::INSERTS.into_iter();
        inserts
            .filter(|command| commands.iter().any(|it| it == command))
            .count()
    };
    assert_eq!(has_items(&rt), 4);
    let (_project, rt) = with("a.ts", "‸a\n", "");
    assert_eq!(has_items(&rt), 0);
}

/// L27, LG-079: Reformat Code makes the tables even and puts the numbers in order, and the caret stays on its line.
#[test]
fn l27_lg079_reformat_code() {
    let (_project, mut rt) = with("a.md", "1. a\n3. b\n\n|a|b|\n|-|-|\n|long|c|\n\nend‸\n", "");
    press_keys(&mut rt, "alt-cmd-l");
    until_text(
        &mut rt,
        "1. a\n2. b\n\n| a    | b |\n|------|---|\n| long | c |\n\nend\n",
    );
    assert!(shown(&rt).ends_with("\n\nend‸\n"));
}

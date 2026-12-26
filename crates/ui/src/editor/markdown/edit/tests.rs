//! The editing of a Markdown text in the window (L27, docs/decisions/0208): the keys, the buttons over what is chosen, the
//! settings.

use rune::{Key, Runtime};

use super::{
    commands, handles,
    toolbar::{HEADING, KEY, button_key},
};
use crate::{
    editor::{
        code_view::menu,
        language::{
            COMPLETE, GO_TO_DECLARATION,
            tests::{answered, labels, press, put_caret},
        },
        markdown::PREVIEW,
        menu::view as context_menu,
        tests::{done, front_text, open, run, until_text, window},
        typing::change::marked,
    },
    testing::{
        TestProject, click, press_keys, rect, settle, type_text, wait_until, words_under_pointer,
    },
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
    // From the left edge of the button, not over what is at the left of the editor.
    let (first, button) = (rect(&rt, &menu::item_key(0)), rect(&rt, HEADING));
    assert!(first[0] >= button[0] && first[1] >= button[1] + button[3]);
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
    assert!(row[1] > column[1]);
    // The handle of the row does not lie on the first bar.
    assert!(row[0] + row[2] < column[0] - 4., "{row:?} {column:?}");

    click(&mut rt, handles::COLUMN);
    settle(&mut rt, 2);
    let menu = menu::opened(&rt.state).expect("the menu of the column");
    // Two to insert, one to the right, four sides and Delete Column: the first one has no way to the left.
    assert_eq!(menu.items().count(), 8);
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

/// L27, ED-146: a row that goes on in the next lines of the window has its handle beside all of them, and is carried by the
/// height it has there.
#[test]
fn l27_ed146_a_row_of_several_lines_is_carried() {
    let long = "word ".repeat(80);
    let text = format!("| a | b |\n|---|---|\n| c‸ | {long}|\n| e | f |\n| g | h |\n");
    let (_project, mut rt) = with("a.md", &text, "");
    let line = rt.state.code_font.style().line_px();
    let [x, y, width, height] = rect(&rt, handles::ROW);
    assert!(height > 1.5 * line, "{height} {line}");
    // Its middle comes into the next row, which has one line.
    let (x, middle) = (x + width / 2., y + height / 2.);
    let below = middle + height / 2. + line / 2.;
    rt.pointer_down(x, middle);
    rt.pointer_move(x, below);
    rt.frame(1. / 60.);
    let mark = rect(&rt, handles::MARK)[1];
    assert!(
        (mark - (y + height + line)).abs() < 1.,
        "{mark} {y} {height}"
    );
    rt.pointer_up(x, below);
    settle(&mut rt, 2);
    let text = front_text(&rt);
    let first = |line: &str| line.trim_start_matches("| ").chars().next();
    let firsts: String = text.lines().filter_map(first).collect();
    assert_eq!(firsts, "a|ecg");

    // The handle of a column whose head goes on in the next line is as long as what is seen of it in the first.
    let text = format!("| a | {long}‸|\n|---|---|\n| c | d |\n");
    let (_project, rt) = with("a.md", &text, "");
    let width = rect(&rt, handles::COLUMN)[2];
    assert!(width > 100., "{width}");
}

/// L27, LG-079: what is opened lies over the handles, which lie on the text: the menu of the right button too.
#[test]
fn l27_lg079_a_menu_lies_over_the_handles() {
    let (_project, mut rt) = with("a.md", "| a | b |\n|---|---|\n| c‸ | d |\n", "");
    let [x, y, width, height] = rect(&rt, handles::ROW);
    let at = (x + width + 20., y + height / 2.);
    rt.secondary_down(at.0, at.1);
    rt.secondary_up(at.0, at.1);
    settle(&mut rt, 2);
    let elements = rt.elements();
    let place = |key: &str| {
        let place = elements
            .iter()
            .position(|it| it.key.as_deref() == Some(key));
        place.unwrap_or_else(|| panic!("no {key}"))
    };
    let menu = place(context_menu::MENU);
    assert!(place(handles::ROW) < menu && place(handles::COLUMN) < menu);
}

/// L27, LG-079: a handle says what it is for under the pointer, and not over the menu that a press opens.
#[test]
fn l27_lg079_the_words_of_a_handle_go_when_its_menu_comes() {
    const TABLE: &str = "| a | b |\n|---|---|\n| c‸ | d |\n";
    let says = |rt: &mut Runtime<State>| {
        let words = words_under_pointer(rt, handles::ROW);
        words.iter().any(|words| words.contains("press for what"))
    };
    let (_project, mut rt) = with("a.md", TABLE, "");
    assert!(says(&mut rt));

    // Pressed before the words came, Rune would show them after the press; and again when the pointer comes back.
    let (_project, mut rt) = with("a.md", TABLE, "");
    click(&mut rt, handles::ROW);
    assert!(!says(&mut rt));
    rt.pointer_move(2., 2.);
    rt.frame(1. / 60.);
    assert!(!says(&mut rt));
    assert!(menu::opened(&rt.state).is_some(), "the menu is still there");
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

/// A project whose text has links.
fn with_links(text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file("docs/a.md", text)
        .file("docs/my-notes.md", "# One\n\n## Two words\n")
        .file("docs/pictures/x.png", "");
    let mut rt = window(&project);
    open(&mut rt, "docs/a.md");
    (project, rt)
}

fn said(s: &State) -> Vec<String> {
    let services = &s.project.as_ref().expect("a project").services;
    let published = services.diagnostics.of("docs/a.md").into_iter();
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    all.map(|problem| problem.message).collect()
}

/// L27, LG-080: a link without its file or its heading is marked while the text is written.
#[test]
fn l27_lg080_the_links_that_lead_nowhere_are_marked() {
    let text = "[a](my-notes.md#two-words) [b](no.md) [c](#no) [d](my-notes.md#no)\n";
    let (_project, mut rt) = with_links(text);
    wait_until(&mut rt, "the marks", |s| said(s).len() == 3);
    assert_eq!(
        said(&rt.state),
        [
            "There is no file no.md",
            "There is no heading for #no",
            "There is no heading for my-notes.md#no",
        ]
    );
    put_caret(&mut rt, text.len());
    type_text(&mut rt, "# No");
    wait_until(&mut rt, "one is there now", |s| said(s).len() == 2);
}

/// L27, LG-080: in a link the list has the files and the headings, and goes on over the signs of their names.
#[test]
fn l27_lg080_a_link_is_completed() {
    let (_project, mut rt) = with_links("[a](");
    put_caret(&mut rt, 4);
    run(&rt, COMPLETE, Vec::new());
    settle(&mut rt, 2);
    answered(&mut rt);
    assert_eq!(labels(&rt), ["pictures", "a.md", "my-notes.md"]);
    type_text(&mut rt, "my-n");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["my-notes.md"]);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(front_text(&rt), "[a](my-notes.md");
    type_text(&mut rt, "#");
    settle(&mut rt, 2);
    answered(&mut rt);
    assert_eq!(labels(&rt), ["One", "Two words"]);
    type_text(&mut rt, "tw");
    answered(&mut rt);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(front_text(&rt), "[a](my-notes.md#two-words");
}

/// L27, LG-080: Go to Declaration in a link goes to the heading.
#[test]
fn l27_lg080_a_link_leads_to_a_heading() {
    let (_project, mut rt) = with_links("[a](my-notes.md#two-words) [b](#here)\n\n# Here\n");
    put_caret(&mut rt, "[a](my-n".len());
    run(&rt, GO_TO_DECLARATION, Vec::new());
    wait_until(&mut rt, "the other text", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "docs/my-notes.md" && tab.caret_line == 2)
    });
    open(&mut rt, "docs/a.md");
    let own = front_text(&rt).find("here)").unwrap();
    put_caret(&mut rt, own + 1);
    run(&rt, GO_TO_DECLARATION, Vec::new());
    wait_until(&mut rt, "the heading", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "docs/a.md" && tab.caret_line == 2)
    });
}

/// L27, ED-147: a file of the project that is dropped on the text is a link at the caret; another one opens.
#[test]
fn l27_ed147_a_dropped_file_is_a_link() {
    let (project, mut rt) = with_links("one two\n");
    put_caret(&mut rt, 4);
    let id = rt.state.editor.front().unwrap().id;
    let at = rt
        .find(&crate::editor::view::text_key(id))
        .expect("the text");
    let files = ["docs/pictures/x.png", "docs/my-notes.md"];
    let files = files.map(|file| project.root().join(file));
    rt.drop_files(files.to_vec(), Some(at));
    settle(&mut rt, 2);
    assert_eq!(
        front_text(&rt),
        "one ![x.png](pictures/x.png)\n[my-notes.md](my-notes.md)two\n"
    );
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("b.txt"), "x").unwrap();
    let before = front_text(&rt);
    rt.drop_files(vec![outside.path().join("b.txt")], Some(at));
    wait_until(&mut rt, "the file is open", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name.ends_with("b.txt"))
    });
    let text = &rt.state.editor.tab(id).unwrap().edit.text;
    assert_eq!(*text, before);
}

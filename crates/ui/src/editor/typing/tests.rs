//! The part in the window of a project: its commands by their keys, its settings, what a step of undo is.

use rune::{Ime, Runtime};

use webcyclone_view_api::{PRIVATE, SELECTED};

use super::{change::marked, chooser, commands, copies};
use crate::{
    editor::{
        Editor, plugin,
        tests::{front_text, open, window},
    },
    testing::{TestProject, press_keys, settle, type_text},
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

/// The text in front with the marks of its carets. The document of the plugins has the same text.
fn shown(rt: &Runtime<State>) -> String {
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(*tab.snapshot, *tab.edit.text, "the version of the document");
    marked::show(&tab.edit.text, &tab.edit.carets())
}

/// Presses keys in a TypeScript file: the text after them.
fn pressed(marked: &str, keys: &str) -> String {
    let (_project, mut rt) = with("a.ts", marked, "");
    press_keys(&mut rt, keys);
    settle(&mut rt, 2);
    shown(&rt)
}

/// Does a command as the palette does.
fn run_command(rt: &mut Runtime<State>, command: &'static str) {
    rt.update(move |s, tx| {
        let done = commands::run(s, command, &[], tx);
        assert!(matches!(done, Some(Ok(()))), "{command}");
    });
    settle(rt, 3);
}

/// E4: ⌘/ comments the line and goes to the next one, or stays with the setting; the same key and undo take it back.
#[test]
fn e4_cmd_slash_comments_the_line() {
    let (_project, mut rt) = with("a.ts", "one‸\ntwo\n", "");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one\ntwo‸\n");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one\n// two\n‸");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// one\ntwo\n", "one step of undo");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "one‸\ntwo\n");

    let off = "[editor]\ncomment-moves-caret = false\n";
    let (_project, mut rt) = with("a.ts", "one‸\ntwo\n", off);
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one‸\ntwo\n");
}

/// E4: ⌥⌘/ and ⌃⇧/ put the selection into a block comment and take it out.
#[test]
fn e4_the_keys_of_the_block_comment() {
    assert_eq!(pressed("f(«a», 1)", "alt-cmd-/"), "f(«/*a*/», 1)");
    assert_eq!(pressed("f(«/*a*/», 1)", "ctrl-?"), "f(«a», 1)");
}

/// E4: every caret has its comment, and a text without comments stays as it is.
#[test]
fn e4_every_caret_gets_its_comment() {
    assert_eq!(pressed("a‸\nb\nc‸", "cmd-/"), "// a‸\nb\n// c‸");
    let (_project, mut rt) = with("a.txt", "a‸\nb", "");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a‸\nb");
}

/// E5: ⌘D copies the line or the selection, ⌘⌫ deletes the whole line, ⌥⇧↑ and ⌥⇧↓ move it, ⌃⇧J joins it with the next one.
#[test]
fn e5_the_keys_of_the_lines() {
    assert_eq!(pressed("a‸b\nc", "cmd-d"), "ab\na‸b\nc");
    assert_eq!(pressed("«a»b", "cmd-d"), "a«a»b");
    assert_eq!(pressed("ab\nc‸d\nef", "cmd-backspace"), "ab\ne‸f");
    assert_eq!(pressed("a\nb‸\nc", "alt-shift-up"), "b‸\na\nc");
    assert_eq!(pressed("a\nb‸\nc", "alt-shift-down"), "a\nc\nb‸");
    assert_eq!(pressed("a = 'b‸' +\n  'c';", "ctrl-shift-j"), "a = 'b‸c';");
}

/// E5: undo takes back a move with the carets, however many lines it moved; at the edge there is nothing to take back.
#[test]
fn e5_a_move_is_one_step_of_undo() {
    let (_project, mut rt) = with("a.ts", "a\n«b\nc»\nd", "");
    press_keys(&mut rt, "alt-shift-up");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "«b\nc»\na\nd");
    press_keys(&mut rt, "alt-shift-up");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "«b\nc»\na\nd");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a\n«b\nc»\nd");
}

/// ED-7, 0178: what an input method composes is left alone: no command changes the text around it.
#[test]
fn e5_a_composition_is_left_alone() {
    let (_project, mut rt) = with("a.ts", "a‸\nb", "");
    rt.ime(Ime::Preedit("に".into(), Some((3, 3)), Vec::new()));
    settle(&mut rt, 2);
    let before = rt.state.editor.front().unwrap().edit.text.clone();
    press_keys(&mut rt, "cmd-d");
    let after = rt.state.editor.front().unwrap().edit.text.clone();
    assert_eq!(after, before);
}

/// Presses keys with a clipboard in the memory: the text after them and what the clipboard has.
fn with_a_clipboard(marked: &str, settings: &str, keys: &[&str]) -> (String, String) {
    let clipboard = rune::clipboard::memory();
    let (_project, mut rt) = with("a.ts", marked, settings);
    rt.use_clipboard(&clipboard);
    for key in keys {
        press_keys(&mut rt, key);
        settle(&mut rt, 3);
    }
    let copied = clipboard.content().map(|content| content.text().to_owned());
    (shown(&rt), copied.unwrap_or_default())
}

/// E6: ⌘C without a selection takes the line and selects it, ⌘X takes it out; ⌘V puts it above the line of the caret, which
/// stays in its place.
#[test]
fn e6_the_whole_line_is_copied_and_pasted() {
    let (text, copied) = with_a_clipboard("a\n  b‸c\nd", "", &["cmd-c"]);
    assert_eq!((text.as_str(), copied.as_str()), ("a\n«  bc\n»d", "  bc\n"));
    let (text, copied) = with_a_clipboard("a\nb‸c\nde", "", &["cmd-x"]);
    assert_eq!((text.as_str(), copied.as_str()), ("a\nd‸e", "bc\n"));
    let (text, _) = with_a_clipboard("a\nb‸c\nde", "", &["cmd-x", "cmd-v"]);
    assert_eq!(text, "a\nbc\nd‸e");
    let (text, _) = with_a_clipboard("a\nb‸c\nde", "", &["cmd-x", "cmd-v", "cmd-z"]);
    assert_eq!(text, "a\nd‸e", "one step of undo");
}

/// E6: a selection is copied, cut and pasted as before, for every caret.
#[test]
fn e6_a_selection_is_copied_as_before() {
    let (text, copied) = with_a_clipboard("a«b»c", "", &["cmd-c"]);
    assert_eq!((text.as_str(), copied.as_str()), ("a«b»c", "b"));
    let (text, _) = with_a_clipboard("a«b»c", "", &["cmd-x", "cmd-v", "cmd-v"]);
    assert_eq!(text, "abb‸c");
    let (text, _) = with_a_clipboard("«a»1\n«b»2", "", &["cmd-x", "cmd-v"]);
    assert_eq!(text, "a‸1\nb‸2");
}

/// E6: the settings: nothing is copied without a selection, the line is not selected, it goes below or to the caret.
#[test]
fn e6_the_settings_of_a_copied_line() {
    let off = "[editor]\ncopy-line-without-selection = false\n";
    let (text, copied) = with_a_clipboard("a‸b\nc", off, &["cmd-c", "cmd-x"]);
    assert_eq!((text.as_str(), copied.as_str()), ("a‸b\nc", ""));
    let off = "[editor]\nselect-copied-line = false\n";
    let (text, _) = with_a_clipboard("a‸b\nc", off, &["cmd-c", "cmd-v"]);
    assert_eq!(text, "ab\na‸b\nc");
    let below = "[editor]\npaste-copied-line = \"below\"\n";
    let (text, _) = with_a_clipboard("a‸b\ncd", below, &["cmd-x", "cmd-v"]);
    assert_eq!(text, "c‸d\nab");
    let caret = "[editor]\npaste-copied-line = \"at-the-caret\"\n";
    let (text, _) = with_a_clipboard("a‸b\ncd", caret, &["cmd-x", "cmd-v"]);
    assert_eq!(text, "cab\n‸d");
}

/// E6: the commands Copy, Cut and Paste of the menu do the same as the keys.
#[test]
fn e6_the_commands_do_the_same() {
    let clipboard = rune::clipboard::memory();
    let (_project, mut rt) = with("a.ts", "a‸b\ncd", "");
    rt.use_clipboard(&clipboard);
    for command in [plugin::CUT, plugin::PASTE] {
        run_command(&mut rt, command);
    }
    assert_eq!(shown(&rt), "ab\nc‸d");
}

/// Types a text in a file with the settings, character by character.
fn typed_in(name: &str, marked: &str, settings: &str, text: &str) -> String {
    let (_project, mut rt) = with(name, marked, settings);
    type_text(&mut rt, text);
    settle(&mut rt, 2);
    shown(&rt)
}

/// E8: the closing bracket and quote come with the opening ones and are typed over; a selection goes between the two.
#[test]
fn e8_brackets_and_quotes_come_in_pairs() {
    assert_eq!(typed_in("a.ts", "‸", "", "f("), "f(‸)");
    assert_eq!(typed_in("a.ts", "‸", "", "f('a')"), "f('a')‸");
    assert_eq!(typed_in("a.ts", "f(«a»)", "", "["), "f([«a»])");
    assert_eq!(typed_in("a.ts", "a‸\nb‸", "", "("), "a(‸)\nb(‸)");
    assert_eq!(typed_in("a.json", "‸", "", "{\"a"), "{\"a‸\"}");
    assert_eq!(typed_in("a.txt", "‸", "", "("), "(‸");
}

/// E8: Backspace takes both marks of an empty pair, Tab goes past the closing one, and elsewhere they do what they did.
#[test]
fn e8_backspace_and_tab_know_the_pair() {
    assert_eq!(pressed("f(‸)", "backspace"), "f‸");
    assert_eq!(pressed("f(a‸)", "backspace"), "f(‸)");
    assert_eq!(pressed("f(a‸);", "tab"), "f(a)‸;");
    assert_eq!(pressed("‸)", "tab"), "    ‸)");
}

/// E8: each setting turns its own part off.
#[test]
fn e8_the_settings_of_the_smart_keys() {
    let off = "[editor]\npair-brackets = false\n";
    assert_eq!(typed_in("a.ts", "‸", off, "('"), "('‸'");
    let off = "[editor]\npair-quotes = false\n";
    assert_eq!(typed_in("a.ts", "‸", off, "('"), "('‸)");
    let off = "[editor]\nsurround-selection = false\n";
    assert_eq!(typed_in("a.ts", "«a»", off, "("), "(‸");
    let off = "[editor]\ntab-leaves-brackets = false\n";
    let (_project, mut rt) = with("a.ts", "f(a‸)", off);
    press_keys(&mut rt, "tab");
    settle(&mut rt, 2);
    assert_ne!(shown(&rt), "f(a)‸");
}

/// E8: what is typed inside of a pair is there after undo takes back only the last step.
#[test]
fn e8_the_pair_is_one_step_of_undo() {
    let (_project, mut rt) = with("a.ts", "f‸", "");
    type_text(&mut rt, "(");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "f(‸)");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "f‸");
}

/// E27: the keys of a new line below and above, of a line cut in two and of the case.
#[test]
fn e27_the_keys_of_new_lines_and_of_the_case() {
    assert_eq!(pressed("  a‸b\nc", "shift-enter"), "  ab\n  ‸\nc");
    assert_eq!(pressed("  a‸b\nc", "alt-cmd-enter"), "  ‸\n  ab\nc");
    assert_eq!(pressed("  a‸b\nc", "cmd-enter"), "  a‸\n  b\nc");
    assert_eq!(pressed("«ab» c", "cmd-shift-u"), "«AB» c");
}

/// E27: Sort Lines and Reverse Lines have no key, as in the reference: the palette and the menu have them.
#[test]
fn e27_lines_are_sorted_and_reversed() {
    let (_project, mut rt) = with("a.ts", "«c\na\nb»\n0", "");
    run_command(&mut rt, "editor.sort-lines");
    assert_eq!(front_text(&rt), "a\nb\nc\n0");
    run_command(&mut rt, "editor.reverse-lines");
    assert_eq!(front_text(&rt), "c\nb\na\n0");
}

/// E29: `/**` and Enter make the stub of the function below, Enter in it goes on with a star; the setting turns it off.
#[test]
fn e29_enter_makes_the_stub_of_the_documentation() {
    let (_project, mut rt) = with("a.ts", "‸\nfunction f(a) { return a; }", "");
    type_text(&mut rt, "/**");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    let stub = "/**\n * ‸\n * @param a\n * @returns\n */\nfunction f(a) { return a; }";
    assert_eq!(shown(&rt), stub);
    type_text(&mut rt, "b");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    let now = shown(&rt);
    assert!(now.starts_with("/**\n * b\n * ‸\n"), "{now}");

    let off = "[editor]\ncomment-continues = false\n";
    let (_project, mut rt) = with("a.ts", "a;\n/**‸\nf()", off);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "a;\n/**\n\nf()");
}

/// E29: Enter outside of a comment is the one of the field; Fix Doc Comment adds what the documentation lacks.
#[test]
fn e29_fix_doc_comment_adds_what_is_missing() {
    assert_eq!(pressed("a;‸", "enter"), "a;\n‸");
    let text = "/**\n * F.\n * @param a\n */\nfunction f(a, b‸) {}";
    let (_project, mut rt) = with("a.ts", text, "");
    run_command(&mut rt, "editor.fix-doc-comment");
    let fixed = "/**\n * F.\n * @param a\n * @param b\n */\nfunction f(a, b) {}";
    assert_eq!(front_text(&rt), fixed);
    run_command(&mut rt, "editor.fix-doc-comment");
    assert_eq!(front_text(&rt), fixed, "nothing is missing");
}

/// LG-025: Fix Doc Comment takes away the tag of a parameter that is gone, with its lines; the parts of a parameter stay, and
/// so do the names of one that is taken apart.
#[test]
fn l18_lg025_fix_doc_comment_takes_away_what_is_gone() {
    let fixed = |text: &str| {
        let (_project, mut rt) = with("a.ts", text, "");
        run_command(&mut rt, "editor.fix-doc-comment");
        front_text(&rt)
    };
    assert_eq!(
        fixed(
            "/**\n * @param old one\n *   more\n * @param a what\n * @param a.b in it\n */\nfunction f(a‸, c) {}"
        ),
        "/**\n * @param a what\n * @param c\n * @param a.b in it\n */\nfunction f(a, c) {}"
    );
    assert_eq!(
        fixed("/**\n * F.\n * @param old\n */\nfunction f(‸) {}"),
        "/**\n * F.\n */\nfunction f() {}"
    );
    let apart = "/**\n * @param options\n * @param a\n */\nfunction f({ a }‸) {}";
    assert_eq!(fixed(apart), apart.replace('‸', ""));
}

/// E30: `${` typed in a string makes a template of it, `$` puts the selection into the code of one; the settings.
#[test]
fn e30_a_string_becomes_a_template() {
    assert_eq!(typed_in("a.ts", "a = 'b‸';", "", "${c"), "a = `b${c‸}`;");
    assert_eq!(typed_in("a.ts", "a = `«b»`;", "", "$"), "a = `${«b»}`;");
    assert_eq!(
        typed_in("a.css", "a { b: '‸'; }", "", "${"),
        "a { b: '${‸'; }"
    );
    let off = "[editor]\nstring-becomes-template = false\n";
    assert_eq!(typed_in("a.ts", "a = 'b‸';", off, "${"), "a = 'b${‸';");
    let off = "[editor]\ndollar-surrounds-selection = false\n";
    assert_eq!(typed_in("a.ts", "a = `«b»`;", off, "$"), "a = `$‸`;");
}

/// Pastes a text of another program.
fn pasted(name: &str, marked: &str, settings: &str, content: &str) -> String {
    let clipboard = rune::clipboard::memory();
    let (_project, mut rt) = with(name, marked, settings);
    rt.use_clipboard(&clipboard);
    rt.update({
        let content = content.to_owned();
        move |_, tx| tx.copy(content)
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-v");
    settle(&mut rt, 3);
    shown(&rt)
}

/// E30: what is pasted suits its place: a string, a documentation, JSX; each setting turns its own part off.
#[test]
fn e30_what_is_pasted_suits_the_place() {
    let string = |settings: &str| pasted("a.ts", "a = '‸';", settings, "it's");
    assert_eq!(string(""), "a = 'it\\'s‸';");
    let off = "[editor]\npaste-escapes-in-strings = false\n";
    assert_eq!(string(off), "a = 'it's‸';");
    let comment = |settings: &str| pasted("a.ts", "c;\n/**\n * ‸\n */", settings, "a\nb");
    assert_eq!(comment(""), "c;\n/**\n * a\n * b‸\n */");
    let off = "[editor]\npaste-continues-comment = false\n";
    assert_eq!(comment(off), "c;\n/**\n * a\nb‸\n */");
    let jsx = |settings: &str| pasted("a.tsx", "a = <b>‸</b>;", settings, "<br>");
    assert_eq!(jsx(""), "a = <b><br />‸</b>;");
    let off = "[editor]\npaste-html-as-jsx = false\n";
    assert_eq!(jsx(off), "a = <b><br>‸</b>;");
}

/// E30: what was copied from a string has its backslashes already.
#[test]
fn e30_a_piece_of_a_string_is_pasted_as_it_is() {
    let text = "a = '«it\\'s»';";
    let (now, _) = with_a_clipboard(text, "", &["cmd-c", "cmd-v"]);
    assert_eq!(now, "a = 'it\\'s‸';");
}

/// E45: ⇧⌘↩ gives the line what it lacks, and the caret goes on; one step of undo takes it back.
#[test]
fn e45_the_key_completes_the_statement() {
    let ending = |marked: &str| pressed(marked, "cmd-shift-enter");
    assert_eq!(ending("  f(a‸"), "  f(a);\n  ‸");
    assert_eq!(ending("if (a‸"), "if (a) {\n    ‸\n}");
    assert_eq!(ending("a‸;"), "a;\n‸");
    let (_project, mut rt) = with("a.ts", "f(a‸", "");
    press_keys(&mut rt, "cmd-shift-enter");
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "f(a‸");
}

/// E31: ⇧⌘V shows the last copies, the newest first; what is typed looks for one, Enter pastes it, and it is the last copy.
#[test]
fn e31_a_past_copy_is_chosen_and_pasted() {
    let clipboard = rune::clipboard::memory();
    let (_project, mut rt) = with("a.ts", "«one»\ntwo\n", "");
    rt.use_clipboard(&clipboard);
    press_keys(&mut rt, "cmd-c");
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.set_selection(4, 7);
        s.editor.touched();
    });
    press_keys(&mut rt, "cmd-c");
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.set_caret(8);
        // Another program copies.
        s.editor.touched();
    });
    rt.update(|_, tx| tx.copy("three"));
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-shift-v");
    settle(&mut rt, 3);
    assert_eq!(listed(&rt), ["three", "two", "one"]);
    type_text(&mut rt, "O");
    settle(&mut rt, 2);
    assert_eq!(listed(&rt), ["two", "one"]);
    assert_eq!(chosen(&rt), [0]);
    press_keys(&mut rt, "down");
    settle(&mut rt, 2);
    assert_eq!(chosen(&rt), [1]);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 3);
    assert_eq!(shown(&rt), "one\ntwo\none‸");
    assert!(rt.find(chooser::CARD).is_none(), "it closes");
    let copied = clipboard.content().map(|content| content.text().to_owned());
    assert_eq!(copied.as_deref(), Some("one"));
    press_keys(&mut rt, "cmd-shift-v");
    settle(&mut rt, 3);
    assert_eq!(listed(&rt), ["one", "three", "two"]);
}

/// The rows of the list that is open.
fn listed(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements();
    let of = |key: &str| elements.iter().find(|it| it.key.as_deref() == Some(key));
    assert!(of(chooser::CARD).is_some(), "the list is open");
    let rows = (0..).map_while(|at| of(&chooser::row_key(at)));
    let texts = rows.map(|row| {
        let mut inside = elements.iter().filter(|it| it.path.starts_with(&row.path));
        inside.find_map(|it| it.text.clone()).unwrap_or_default()
    });
    texts.collect()
}

/// The rows of the list that say they are chosen.
fn chosen(rt: &Runtime<State>) -> Vec<usize> {
    let elements = rt.elements();
    let says = |at: &usize| {
        let row = Some(chooser::row_key(*at));
        let mut rows = elements.iter().filter(|it| it.key == row);
        rows.any(|it| it.item_selected || it.test_id.as_deref() == Some(SELECTED))
    };
    (0..elements.len()).filter(says).collect()
}

/// E31: the text gets the focus back from the list; without a list the focus stays where it is, in a field or a tool
/// window.
#[test]
fn e31_the_focus_comes_back_from_the_list() {
    let (_project, mut rt) = with("a.ts", "a‸", "");
    rt.update(|s, _| {
        let editor = &mut s.editor;
        let is_in_the_text = |editor: &Editor| editor.front().unwrap().edit.focused;
        editor.front_mut().unwrap().edit.focused = false;
        assert!(!chooser::close(editor));
        assert!(!is_in_the_text(editor));
        assert!(chooser::open(editor, chooser::Purpose::Copies, Vec::new()));
        assert!(!is_in_the_text(editor));
        assert!(chooser::close(editor));
        assert!(is_in_the_text(editor));
    });
}

/// E31: Escape closes the list and the text has the keys again; Delete forgets a copy; the keys of the edits typed over the
/// list leave the text behind it alone.
#[test]
fn e31_the_keys_of_the_list() {
    let clipboard = rune::clipboard::memory();
    let (_project, mut rt) = with("a.ts", "a‸b", "[editor]\nkept-copies = 2\n");
    rt.use_clipboard(&clipboard);
    for text in ["one", "two", "three"] {
        rt.update(|s, tx| {
            let copies = &mut s.editor.parts.typing.copies;
            copies.add(text, copies::Kind::Text, 2);
            tx.copy(text);
        });
    }
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-shift-v");
    settle(&mut rt, 3);
    assert_eq!(listed(&rt), ["three", "two"], "as many as the setting says");
    press_keys(&mut rt, "cmd-d");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "ab");
    assert_eq!(listed(&rt), ["three", "two"], "nor is it typed");
    press_keys(&mut rt, "delete");
    settle(&mut rt, 2);
    assert_eq!(listed(&rt), ["two"]);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.find(chooser::CARD).is_none());
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "ax‸b");
}

/// SEC-1: an agent that looks at the window does not see the copies.
#[test]
fn e31_the_list_is_private() {
    let (_project, mut rt) = with("a.ts", "«secret»", "");
    rt.use_clipboard(&rune::clipboard::memory());
    press_keys(&mut rt, "cmd-c");
    press_keys(&mut rt, "cmd-shift-v");
    settle(&mut rt, 3);
    let elements = rt.elements().into_iter();
    let mut cards = elements.filter(|element| element.key.as_deref() == Some(chooser::CARD));
    let card = cards.next().expect("the list is open");
    assert_eq!(card.test_id.as_deref(), Some(PRIVATE));
}

/// E7: ⇧⌘↓ moves the statement into the block below, ⌥⇧⌘→ the argument past the next one; each is one step of undo.
#[test]
fn e7_the_keys_of_moving() {
    let (_project, mut rt) = with("a.ts", "a‸();\nif (b) {\n}\n", "");
    press_keys(&mut rt, "cmd-shift-down");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "if (b) {\n    a‸();\n}\n");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a‸();\nif (b) {\n}\n");
    assert_eq!(pressed("a();\nb‸();", "cmd-shift-up"), "b‸();\na();");
    assert_eq!(pressed("f(a‸, b)", "alt-cmd-shift-right"), "f(b, a‸)");
    assert_eq!(pressed("f(a, b‸)", "alt-cmd-shift-left"), "f(b‸, a)");
}

/// E28: ⌥⌘T shows what goes around the statement; what is typed looks for one, Enter puts it there.
#[test]
fn e28_surround_with_asks_what_goes_around() {
    let (_project, mut rt) = with("a.ts", "a‸();", "");
    press_keys(&mut rt, "alt-cmd-t");
    settle(&mut rt, 3);
    assert_eq!(listed(&rt)[..3], ["if", "if / else", "while"]);
    type_text(&mut rt, "try catch");
    settle(&mut rt, 2);
    assert_eq!(listed(&rt), ["try / catch", "try / catch / finally"]);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 3);
    assert_eq!(shown(&rt), "try {\n    a();\n} catch (e) {\n    ‸\n}");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a‸();");
}

/// E28: ⇧⌘⌦ takes the only block around away without asking, and asks which one when there are more.
#[test]
fn e28_unwrap_asks_only_when_there_is_a_choice() {
    assert_eq!(
        pressed("if (a) {\n    b‸();\n}", "cmd-shift-delete"),
        "b‸();"
    );
    let (_project, mut rt) = with(
        "a.ts",
        "if (a) {\n    while (b) {\n        c‸();\n    }\n}",
        "",
    );
    press_keys(&mut rt, "cmd-shift-delete");
    settle(&mut rt, 3);
    assert_eq!(listed(&rt), ["Unwrap while", "Unwrap if"]);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 3);
    assert_eq!(shown(&rt), "while (b) {\n    c‸();\n}");
}

/// L20, LG-035, ED-49: the tags of a page and of JSX are typed in pairs, with the quotes of their attributes; each setting
/// turns its own part off.
#[test]
fn l20_lg035_ed49_tags_are_typed_in_pairs() {
    let page = |typed: &str| typed_in("a.html", "‸\n", "", typed);
    assert_eq!(page("<p class=a\">b"), "<p class=\"a\">b‸</p>\n");
    assert_eq!(page("<p>a</"), "<p>a</p>‸\n", "typed to its end");
    let (_project, mut rt) = with("a.html", "<p>‸</p>\n", "");
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "a");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "<p>\n    a‸\n</p>\n");
    assert_eq!(page("a <b"), "a <b‸\n");
    let jsx = |settings: &str, typed: &str| typed_in("a.tsx", "a = ‸;", settings, typed);
    assert_eq!(jsx("", "<A b={c>d"), "a = <A b={c>d‸};");
    assert_eq!(jsx("", "<><A />"), "a = <><A />‸</>;");
    let off = "[editor]\nclose-tags = false\nquote-attributes = false\n";
    assert_eq!(jsx(off, "<A b="), "a = <A b=‸;");
    assert_eq!(jsx(off, "<A>"), "a = <A>‸;");
    assert_eq!(typed_in("a.ts", "a = ‸;", "", "<A>"), "a = <A>‸;");
}

/// L20, LG-035: the name of a tag is changed in both, one step of undo for a key; a selection is the whole name.
#[test]
fn l20_lg035_a_name_is_changed_in_both_tags() {
    let (_project, mut rt) = with("a.html", "<div>\n<h1‸>a</h1>\n</div>\n", "");
    press_keys(&mut rt, "backspace");
    type_text(&mut rt, "2");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "<div>\n<h2‸>a</h2>\n</div>\n");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "<div>\n<h>a</h>\n</div>\n");
    assert_eq!(
        typed_in("a.jsx", "a = <«b»>c</b>;", "", "Menu.Item"),
        "a = <Menu.Item‸>c</Menu.Item>;"
    );
    let off = "[editor]\nrename-paired-tags = false\n";
    assert_eq!(typed_in("a.html", "<b‸>a</b>", off, "r"), "<br‸>a</b>");
}

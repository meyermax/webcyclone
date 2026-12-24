//! Several carets in the window of a project (E10, E11, E12, E32, E33, E42; docs/decisions/0179): the commands, the keys
//! and the text. Where the carets go is tested next to the functions that say it.

use rune::{Caret, Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::{
    languages::{Signature, SignatureHelp, SignatureParameter, SymbolKind},
    text::Span,
};

use super::{ALL_OCCURRENCES, CLONE_ABOVE, CLONE_BELOW, CLONES, COLUMN_MODE, MOST};
use crate::{
    editor::{
        edits, find,
        kinds::protection::FILE_ID,
        language,
        menu::view::item_key,
        plugin,
        tests::{done, front_text, id_of, open, press, window},
        view::{PAD_X, PAD_Y, text_key},
    },
    palettes::double_tap::Modifier,
    testing::{TestProject, click, press_keys, rect, select, settle, type_text, wait_until},
    window::{Done, State},
};

/// The anchor and the place of each caret of the tab in front, the main one first.
fn carets(rt: &Runtime<State>) -> Vec<(usize, usize)> {
    let tab = rt.state.editor.front().expect("a tab");
    let carets = tab.edit.carets().into_iter();
    carets.map(|caret| (caret.anchor, caret.focus)).collect()
}

/// E11, E42: the edits of a command leave as many carets as it says, or move the ones there are; what is typed then goes
/// to each of them, and the line of the window counts them.
#[test]
fn e11_the_edits_of_a_command_keep_every_caret() {
    let project = TestProject::new().file("a.ts", "one\ntwo\nsix\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    let count = |rt: &Runtime<State>| rt.state.editor.front().unwrap().status().carets;
    assert_eq!(count(&rt), 1);
    rt.update(move |s, _| {
        let edits = [(0..0, "- ".to_owned()), (4..4, "- ".to_owned())];
        let after = [Caret::caret(8), Caret::selection(2, 5)];
        assert!(edits::make_with_carets(&mut s.editor, id, &edits, &after));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "- one\n- two\nsix\n");
    assert_eq!(carets(&rt), [(8, 8), (2, 5)]);
    assert_eq!(count(&rt), 2);
    // Without a word about the carets each one stays with the text around it.
    rt.update(move |s, _| {
        let edits = [(6..8, String::new()), (0..0, "// ".to_owned())];
        assert!(edits::make(&mut s.editor, id, &edits, None));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - one\ntwo\nsix\n");
    assert_eq!(carets(&rt), [(9, 9), (5, 8)]);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - x\nxtwo\nsix\n");
}

/// Runs a command of the carets, as its keys do.
fn does(rt: &mut Runtime<State>, command: &'static str) {
    rt.update(move |s, tx| assert_eq!(super::run(s, command, tx), Some(true)));
    settle(rt, 1);
}

/// A project with one file, open.
fn opened(text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    (project, rt)
}

/// E11, ED-60: Ctrl+G selects the word at the caret, then the next one like it, with a caret at each; Ctrl+Shift+G takes
/// the last one back; what is typed goes to every one.
#[test]
#[cfg(target_os = "macos")]
fn e11_ed60_ctrl_g_adds_the_next_occurrence() {
    let (_project, mut rt) = opened("id idea id; id\n");
    select(&mut rt, 1..1);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2)]);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(8, 10), (0, 2)], "a whole word, not `idea`");
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(12, 14), (0, 2), (8, 10)]);
    press_keys(&mut rt, "ctrl-shift-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(8, 10), (0, 2)]);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(12, 14), (0, 2), (8, 10)], "still words");
    type_text(&mut rt, "key");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "key idea key; key\n");
    // One undo gives all of them back.
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.undo();
        s.editor.touched();
    });
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "id idea id; id\n");
}

/// E11: a selection that the person made has its occurrences inside of words too; Ctrl+Cmd+G selects all of them at once.
#[test]
#[cfg(target_os = "macos")]
fn e11_the_occurrences_of_a_selection_are_anywhere() {
    let (_project, mut rt) = opened("id idea id\n");
    select(&mut rt, 0..2);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(3, 5), (0, 2)]);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt).len(), 1, "Escape leaves the main one");
    select(&mut rt, 0..2);
    press_keys(&mut rt, "ctrl-cmd-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2), (3, 5), (8, 10)]);
    // From a caret only the whole words.
    select(&mut rt, 1..1);
    press_keys(&mut rt, "ctrl-cmd-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2), (8, 10)]);
}

/// E11: Copy with several carets takes the text of each, a line for each; Cut takes them out of the text.
#[test]
fn e11_copy_and_cut_take_every_selection() {
    let (_project, mut rt) = opened("one two three\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let copied = || clipboard.text().map(|text| text.to_string());
    let both = |s: &mut State| {
        let edit = &mut s.editor.front_mut().unwrap().edit;
        edit.set_carets(Caret::selection(8, 13), [Caret::selection(0, 3)]);
        s.editor.touched();
    };
    rt.update(move |s, _| both(s));
    settle(&mut rt, 1);
    press_keys(&mut rt, "cmd-c");
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("one\nthree"));
    assert_eq!(front_text(&rt), "one two three\n");
    clipboard.set_text("");
    press_keys(&mut rt, "cmd-x");
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("one\nthree"));
    assert_eq!(front_text(&rt), " two \n");
}

/// E11, E22: Cut with several carets asks about a file of a library, as every edit does, and is done after the answer.
#[test]
fn e11_e22_cut_at_several_carets_asks_first() {
    const LIBRARY: &str = "node_modules/lib/index.js";
    let project = TestProject::new().file(LIBRARY, "one two three\n");
    let mut rt = window(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    open(&mut rt, LIBRARY);
    rt.update(|s, _| {
        let edit = &mut s.editor.front_mut().unwrap().edit;
        edit.set_carets(Caret::selection(8, 13), [Caret::selection(0, 3)]);
        s.editor.touched();
    });
    done(&mut rt, plugin::CUT);
    assert_eq!(front_text(&rt), "one two three\n");
    // The card springs in.
    settle(&mut rt, 30);
    click(&mut rt, FILE_ID);
    settle(&mut rt, 3);
    assert_eq!(front_text(&rt), " two \n");
    assert_eq!(carets(&rt), [(5, 5), (0, 0)]);
}

/// The modifier of the clones pressed and released, or pressed only.
fn modifier(rt: &mut Runtime<State>, pressed: bool) -> Mods {
    let (key, mods) = match CLONES {
        Modifier::Alt => (rune::Modifier::AltLeft, Mods::ALT),
        _ => (
            rune::Modifier::ControlLeft,
            Mods {
                ctrl: true,
                cmd: true,
                ..Mods::NONE
            },
        ),
    };
    let held = if pressed { mods } else { Mods::NONE };
    rt.key(KeyEvent {
        key: Key::Modifier {
            modifier: key,
            pressed,
        },
        mods: held,
    });
    rt.frame(0.02);
    held
}

/// E12, ED-61: Alt tapped, then held: Down clones the caret below, again and again over a short line; Up takes the last
/// one back. After the release the arrows move the carets as ever.
#[test]
fn e12_ed61_a_double_alt_and_an_arrow_clone_the_caret() {
    let (_project, mut rt) = opened("one\nt\nsix\nten\n");
    select(&mut rt, 2..2);
    let places = |rt: &Runtime<State>| {
        let mut places: Vec<_> = carets(rt).iter().map(|(_, focus)| *focus).collect();
        places.sort_unstable();
        places
    };
    modifier(&mut rt, true);
    modifier(&mut rt, false);
    let held = modifier(&mut rt, true);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(places(&rt), [2, 5]);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(
        places(&rt),
        [2, 5, 8],
        "the column is kept over the short line"
    );
    press(&mut rt, Key::Up, held);
    settle(&mut rt, 1);
    assert_eq!(places(&rt), [2, 5]);
    modifier(&mut rt, false);
    type_text(&mut rt, "-");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "on-e\nt-\nsix\nten\n");
    // Without the first tap the arrow with the modifier clones nothing.
    rt.frame(2.);
    let held = modifier(&mut rt, true);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt).len(), 2);
}

/// E12, ED-61, ED-62: the commands do it without the gesture, and a caret goes to the end of each selected line.
#[test]
fn e12_ed62_the_commands_clone_and_go_to_the_ends_of_the_lines() {
    let (_project, mut rt) = opened("one\ntwo\nsix\n");
    select(&mut rt, 5..5);
    does(&mut rt, CLONE_ABOVE);
    assert_eq!(carets(&rt), [(1, 1), (5, 5)]);
    does(&mut rt, CLONE_BELOW);
    assert_eq!(carets(&rt), [(5, 5)], "back");
    select(&mut rt, 1..6);
    press_keys(&mut rt, "alt-shift-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(7, 7), (3, 3)]);
}

/// The point of the window over the start of a column of a line.
fn point(rt: &Runtime<State>, line: usize, column: usize) -> (f32, f32) {
    let style = rt.state.code_font.style();
    let [x, y, ..] = rect(rt, &text_key(id_of(rt, "a.ts")));
    let across = (column as f32 + 0.1) * rune::text::advance("0", style);
    let down = (line as f32 + 0.5) * style.line_px();
    (x + PAD_X + across, y + PAD_Y + down)
}

/// Drags the pointer from one place to the next ones, with these modifiers.
fn drag(rt: &mut Runtime<State>, mods: Mods, places: &[(usize, usize)]) {
    rt.physical_input(rune::PhysicalInput::Modifiers(mods));
    let (x, y) = point(rt, places[0].0, places[0].1);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1. / 60.);
    let mut last = (x, y);
    for (line, column) in &places[1..] {
        last = point(rt, *line, *column);
        rt.pointer_move(last.0, last.1);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(last.0, last.1);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
    // Past a double click.
    rt.frame(1.);
}

/// What is selected, a line for each caret in the order of the text.
fn selections(rt: &Runtime<State>) -> String {
    rt.state.editor.front().unwrap().edit.selected_all()
}

/// E33, ED-63: Alt and a drag select a rectangle, which follows the pointer back too; a click with Alt still adds a caret.
#[test]
fn e33_ed63_alt_and_a_drag_select_a_rectangle() {
    let (_project, mut rt) = opened("abcd\nefgh\nijkl\nmnop\n");
    drag(&mut rt, Mods::ALT, &[(0, 1), (1, 2), (2, 3)]);
    assert_eq!(selections(&rt), "bc\nfg\njk");
    assert_eq!(carets(&rt)[0], (11, 13), "the caret is at the pointer");
    drag(&mut rt, Mods::ALT, &[(3, 1), (0, 4), (2, 0)]);
    assert_eq!(selections(&rt), "i\nm");
    type_text(&mut rt, "+");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "abcd\nefgh\n+jkl\n+nop\n");
    select(&mut rt, 0..0);
    drag(&mut rt, Mods::ALT, &[(1, 2)]);
    assert_eq!(carets(&rt), [(7, 7), (0, 0)]);
    drag(&mut rt, Mods::ALT, &[(1, 2)]);
    assert_eq!(carets(&rt), [(0, 0)], "the caret that was there is gone");
    drag(&mut rt, Mods::ALT, &[(0, 0)]);
    assert_eq!(carets(&rt), [(0, 0)], "the only one stays");
    // The drag is over with the first key: Shift with an arrow is the field's again.
    drag(&mut rt, Mods::ALT, &[(0, 1), (0, 3)]);
    assert_eq!(selections(&rt), "bc");
    press(&mut rt, Key::Down, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(selections(&rt), "bcd\nefg");
    // What was selected before does not hold the pointer. Back at the place of the press there is nothing in between.
    drag(&mut rt, Mods::ALT, &[(0, 0), (1, 2)]);
    assert_eq!(selections(&rt), "ab\nef");
    drag(&mut rt, Mods::ALT, &[(0, 1), (1, 3), (0, 1)]);
    assert_eq!(carets(&rt), [(1, 1)]);
    // A drag without Alt selects the text as ever.
    drag(&mut rt, Mods::NONE, &[(0, 1), (1, 2)]);
    assert_eq!(selections(&rt), "bcd\nef");
}

/// E33, ED-63: Ctrl+Alt+Shift and a drag select one more rectangle.
#[test]
fn e33_ed63_one_more_rectangle() {
    let (_project, mut rt) = opened("abcd\nefgh\nijkl\nmnop\n");
    let one_more = Mods {
        ctrl: true,
        alt: true,
        shift: true,
        cmd: !cfg!(target_os = "macos"),
        ..Mods::NONE
    };
    drag(&mut rt, Mods::ALT, &[(0, 0), (1, 1)]);
    drag(&mut rt, one_more, &[(2, 2), (3, 4)]);
    assert_eq!(selections(&rt), "a\ne\nkl\nop");
}

/// E33, ED-63: the mode makes a rectangle of what is selected, of a drag and of Shift with the arrows, with the columns
/// that short lines do not have; without it the text between the corners is selected.
#[test]
fn e33_ed63_the_mode_selects_rectangles() {
    let (_project, mut rt) = opened("abcd\ne\nijkl\nmnop\n");
    select(&mut rt, 1..10);
    does(&mut rt, COLUMN_MODE);
    assert_eq!(selections(&rt), "bc\njk");
    press(&mut rt, Key::Down, Mods::SHIFT);
    press(&mut rt, Key::Right, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(selections(&rt), "bcd\njkl\nnop");
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(6, 6), (1, 4)], "a caret on the short line");
    press(&mut rt, Key::Down, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(selections(&rt), "bcd\njkl", "the column was kept");
    drag(&mut rt, Mods::NONE, &[(2, 0), (3, 2)]);
    assert_eq!(selections(&rt), "ij\nmn");
    does(&mut rt, COLUMN_MODE);
    assert_eq!(selections(&rt), "ijkl\nmn");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(
        selections(&rt),
        "ij",
        "the mode is off: the field moves the caret"
    );
}

/// E33, E19: the menu of the text turns the mode on, as in the reference.
#[test]
fn e33_e19_the_menu_of_the_text_has_the_mode() {
    let (_project, mut rt) = opened("abcd\ne\nijkl\nmnop\n");
    select(&mut rt, 1..10);
    let (x, y) = point(&rt, 0, 2);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    click(&mut rt, &item_key(COLUMN_MODE));
    settle(&mut rt, 2);
    assert_eq!(selections(&rt), "bc\njk");
}

const CODE: &str = "function f(a) {\n  if (a) {\n    call(oneWord);\n  }\n}\n";

/// What the main caret selects.
fn selected(rt: &Runtime<State>) -> String {
    rt.state.editor.front().unwrap().edit.selected().to_owned()
}

/// E10, ED-59: Alt+Up grows the selection by the structure of the code, Alt+Down goes back to the caret.
#[test]
#[cfg(target_os = "macos")]
fn e10_ed59_alt_and_the_arrows_grow_and_shrink_the_selection() {
    let (_project, mut rt) = opened(CODE);
    let caret = CODE.find("Word").unwrap() + 1;
    select(&mut rt, caret..caret);
    let mut steps = Vec::new();
    while steps.last().is_none_or(|last| last != CODE) {
        press_keys(&mut rt, "alt-up");
        settle(&mut rt, 1);
        steps.push(selected(&rt));
        assert!(steps.len() < 20, "{steps:?}");
    }
    assert_eq!(steps[0], "oneWord");
    assert!(steps.contains(&"call(oneWord);".to_owned()), "{steps:?}");
    for step in steps.iter().rev().skip(1) {
        press_keys(&mut rt, "alt-down");
        settle(&mut rt, 1);
        assert_eq!(selected(&rt), *step);
    }
    press_keys(&mut rt, "alt-down");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(caret, caret)]);
}

/// E32, ED-45: Home goes to the code of the line, then to its start, with every caret; with Shift it selects. Cmd+Left
/// does the same on macOS.
#[test]
fn e32_ed45_home_goes_to_the_code_first() {
    let (_project, mut rt) = opened("  one\n  two\n");
    rt.update(|s, _| {
        let edit = &mut s.editor.front_mut().unwrap().edit;
        edit.set_carets(Caret::caret(5), [Caret::caret(11)]);
    });
    press(&mut rt, Key::Home, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(2, 2), (8, 8)]);
    press(&mut rt, Key::Home, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 0), (6, 6)]);
    select(&mut rt, 5..5);
    press(&mut rt, Key::Home, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(5, 2)]);
    if cfg!(target_os = "macos") {
        select(&mut rt, 5..5);
        let cmd = Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        };
        press(&mut rt, Key::Left, cmd);
        settle(&mut rt, 1);
        assert_eq!(carets(&rt), [(2, 2)]);
    }
}

/// E32, ED-46: Backspace among the blanks of an indentation takes all that is too much at once, one step of undo; after
/// code it takes a sign as ever.
#[test]
fn e32_ed46_backspace_takes_the_indentation() {
    let (_project, mut rt) = opened("{\n        one\n}\n{\n  two\n}\n");
    select(&mut rt, 10..10);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt, 1);
    let front = rt.state.editor.front().unwrap();
    let level = front.indentation.size as usize;
    assert_eq!(level, 2, "as the text has it");
    let first = format!("{{\n{}one\n}}\n{{\n  two\n}}\n", " ".repeat(level));
    assert_eq!(front_text(&rt), first);
    assert_eq!(carets(&rt), [(2 + level, 2 + level)]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(
        front_text(&rt),
        "{ one\n}\n{\n  two\n}\n",
        "the line goes up"
    );
    select(&mut rt, 5..5);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "{ on\n}\n{\n  two\n}\n");
}

/// E32, ED-65, ED-66: the keys go to the matching brace and to the edges of the block; with Shift they select.
#[test]
#[cfg(target_os = "macos")]
fn e32_ed65_ed66_the_keys_go_to_the_braces() {
    let (_project, mut rt) = opened(CODE);
    let (open, close) = (
        CODE.find("{\n    call").unwrap(),
        CODE.find("}\n}").unwrap(),
    );
    let word = CODE.find("oneWord").unwrap();
    select(&mut rt, open..open);
    press_keys(&mut rt, "ctrl-m");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(close + 1, close + 1)]);
    press_keys(&mut rt, "ctrl-m");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(open, open)]);
    select(&mut rt, word..word);
    press_keys(&mut rt, "alt-cmd-[");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(open, open)]);
    select(&mut rt, word..word);
    press_keys(&mut rt, "alt-cmd-}");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(word, close + 1)]);
}

/// E32, ED-45: with the setting the keys of words stop at each part of a name and take a part; without it they do not.
#[test]
fn e32_ed45_camel_humps_are_a_setting() {
    let (_project, mut rt) = opened("oneTwoThree x\n");
    let words = match cfg!(target_os = "macos") {
        true => Mods::ALT,
        false => Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        },
    };
    select(&mut rt, 0..0);
    press(&mut rt, Key::Right, words);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(11, 11)], "a whole word");
    let project = TestProject::new()
        .settings("[editor]\ncamel-humps = true\n")
        .file("a.ts", "oneTwoThree x\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    select(&mut rt, 0..0);
    press(&mut rt, Key::Right, words);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(3, 3)]);
    let selecting = Mods {
        shift: true,
        ..words
    };
    press(&mut rt, Key::Right, selecting);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(3, 6)]);
    select(&mut rt, 11..11);
    press(&mut rt, Key::Left, words);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(6, 6)]);
    press(&mut rt, Key::Backspace, words);
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "oneThree x\n");
    press(&mut rt, Key::Delete, words);
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "one x\n");
}

/// E11, E33, E34: a word that is everywhere in a long text has so many carets and no more, whoever puts them.
#[test]
fn e11_there_are_so_many_carets_at_most() {
    let (_project, mut rt) = opened(&"word\n".repeat(MOST + 500));
    select(&mut rt, 1..1);
    does(&mut rt, ALL_OCCURRENCES);
    assert_eq!(carets(&rt).len(), MOST);
    select(&mut rt, 0..4);
    press_keys(&mut rt, "cmd-f");
    wait_until(&mut rt, "the search ended", |s| {
        let panel = s.editor.front().and_then(|tab| find::panel(tab));
        panel.is_some_and(|panel| !panel.session.is_searching())
    });
    settle(&mut rt, 2);
    click(&mut rt, find::view::SELECT_ALL);
    settle(&mut rt, 2);
    assert_eq!(carets(&rt).len(), MOST);
    does(&mut rt, COLUMN_MODE);
    let end = rt.state.editor.front().unwrap().edit.text.len();
    select(&mut rt, 0..end);
    press(&mut rt, Key::Left, Mods::SHIFT);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt).len(), MOST);
}

/// Puts the carets, the main one first, and asks for the list by its key.
fn asks_at(rt: &mut Runtime<State>, at: &[usize]) {
    let places: Vec<_> = at.iter().map(|at| Caret::caret(*at)).collect();
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        let edit = &mut s.editor.tab_mut(id).unwrap().edit;
        edit.set_carets(places[0], places[1..].iter().copied());
        s.editor.touched();
    });
    settle(rt, 2);
    complete(rt);
}

fn complete(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        let done = crate::editor::run(s, language::COMPLETE, Vec::new(), tx);
        assert!(matches!(done, Done::Did(Ok(()))));
    });
    language::tests::answered(rt);
}

/// E42, ED-123: the item that is chosen for the main caret goes in at each one, in one step of undo; what is typed at all
/// of them refines the list.
#[test]
fn e42_ed123_the_chosen_item_goes_in_at_every_caret() {
    use language::tests::{answered, labels, press, words};
    let (_project, mut rt, _) = language::tests::window("s\ns\nx.\n", words(&["size", "sum"]));
    asks_at(&mut rt, &[3, 1]);
    assert_eq!(labels(&rt), ["size", "sum"]);
    language::tests::typed(&mut rt, "u");
    answered(&mut rt);
    assert_eq!(front_text(&rt), "su\nsu\nx.\n");
    assert_eq!(labels(&rt), ["sum"], "the list follows both carets");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(front_text(&rt), "sum\nsum\nx.\n");
    assert_eq!(carets(&rt), [(7, 7), (3, 3)]);
    assert!(labels(&rt).is_empty());
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "su\nsu\nx.\n", "one step for both");

    // Something else stands before the other caret: the text goes in there whole.
    asks_at(&mut rt, &[2, 8]);
    assert_eq!(labels(&rt), ["sum"]);
    press(&mut rt, Key::Enter);
    assert_eq!(front_text(&rt), "sum\nsu\nx.sum\n");
    assert_eq!(carets(&rt), [(3, 3), (12, 12)]);

    // What is selected is not the start of a name.
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        let edit = &mut s.editor.tab_mut(id).unwrap().edit;
        edit.set_carets(Caret::selection(4, 6), [Caret::selection(0, 2)]);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    complete(&mut rt);
    assert!(labels(&rt).is_empty(), "no list over selections");
}

/// E42, E21: a function goes in with its parentheses at every caret, and the carets are between them; after them when
/// there is nothing to give.
#[test]
fn e42_a_call_goes_in_at_every_caret() {
    use language::tests::{answered, press};
    for (parameters, after) in [("name", [(9, 9), (3, 3)]), ("", [(10, 10), (4, 4)])] {
        let mut answers = language::tests::words(&["go"]);
        answers.completion[0].kind = SymbolKind::Function;
        answers.signatures = Some(takes(parameters));
        let (_project, mut rt, _) = language::tests::window("g\n\ng\n", answers);
        asks_at(&mut rt, &[4, 1]);
        press(&mut rt, Key::Enter);
        answered(&mut rt);
        assert_eq!(front_text(&rt), "go()\n\ngo()\n");
        assert_eq!(carets(&rt), after, "{parameters:?}");
    }
}

/// A signature with one parameter, or with none.
fn takes(parameter: &str) -> SignatureHelp {
    let end = parameter.len() as u32 + 1;
    let of_one = SignatureParameter {
        label: Span { start: 1, end },
        documentation: None,
    };
    let has_one = !parameter.is_empty();
    SignatureHelp {
        signatures: vec![Signature {
            label: format!("({parameter})"),
            parameters: has_one.then_some(of_one).into_iter().collect(),
            documentation: None,
        }],
        active_signature: 0,
        active_parameter: None,
    }
}

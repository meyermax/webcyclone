//! The soft wrap in the window (E40): the rows counted here are the ones the field draws, whatever the text is and
//! whatever a person does with it.

use std::{cell::Cell, rc::Rc};

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        code_view::{
            folding::view::placeholder_key,
            margin::LINE_NUMBERS,
            menu::item_key,
            place::cells,
            rows::Rows,
            settings::choice,
            whitespaces::blanks_key,
            wraps::{CONFIGURE, INDENT, MEASURED, TOGGLE, sign_key},
        },
        splits::{
            layout::Node,
            view::{edge_key, enter_tab},
        },
        tests::{open, window},
        view::{PAD_X, PAD_Y, scroll_key, text_key},
    },
    testing::{TestProject, click, press_keys, rect, select, settle, type_text},
    window::State,
};

/// Lines of every kind that a wrap may break another way: words, one word, letters of two bytes, wide ones, tabs, blanks
/// at the end, a sign that a line may be broken after.
fn text() -> String {
    let words = "the quick brown fox jumps over the lazy dog ".repeat(9);
    let lines = [
        "short".to_owned(),
        words.clone(),
        "x".repeat(700),
        "широкая электрификация южных губерний ".repeat(8),
        format!("\t\tindented\t{words}"),
        format!("{}{}", "y".repeat(140), " ".repeat(90)),
        "漢字かな交じり文".repeat(20),
        "a/b-c.d,e;f(g)h[i]{j}".repeat(20),
        String::new(),
        "the end".to_owned(),
    ];
    lines.join("\n")
}

fn started(name: &str, text: &str, settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file(name, text).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, name);
    settle(&mut rt, 3);
    (project, rt)
}

fn line_px(rt: &Runtime<State>) -> f32 {
    rt.state.code_font.style().line_px()
}

fn rows(rt: &Runtime<State>) -> Rows {
    rt.state.editor.front().unwrap().rows()
}

fn is_wrapped(rt: &Runtime<State>) -> bool {
    let tab = rt.state.editor.front().unwrap();
    tab.parts.code_view.wraps.is_on()
}

/// The field of rune-kit is not lower than so many rows.
const LEAST: usize = 8;

/// The field of each text in sight is as high as the rows that were counted and does not go past the viewport.
fn assert_as_drawn(rt: &Runtime<State>, what: &str) {
    for id in rt.state.editor.texts_in_sight() {
        let field = rect(rt, &text_key(id));
        let drawn = (field[3] - 2. * PAD_Y) / line_px(rt);
        let counted = rt.state.editor.tab(id).unwrap().rows().count();
        assert!(
            (drawn - counted.max(LEAST) as f32).abs() < 0.1,
            "{what}, the tab {id}: {drawn} drawn, {counted} counted"
        );
        let viewport = rect(rt, &scroll_key(id));
        assert!(
            field[0] + field[2] <= viewport[0] + viewport[2],
            "{what}, the tab {id}"
        );
    }
}

/// Where the row of an element is.
fn row_of(rt: &Runtime<State>, key: &str) -> usize {
    let id = rt.state.editor.front().unwrap().id;
    let top = rect(rt, &text_key(id))[1] + PAD_Y;
    let [_, y, _, height] = rect(rt, key);
    ((y + height / 2. - top) / line_px(rt)) as usize
}

/// E40, ED-114: a file of the masks wraps by itself, its number is before the first row of a line only; one of the code
/// does not, and none does when the setting is off or the list has another mask.
#[test]
fn e40_ed114_the_files_of_the_masks_wrap() {
    let text = text();
    let (_project, rt) = started("notes.txt", &text, "");
    assert!(is_wrapped(&rt));
    assert_as_drawn(&rt, "a file of the masks");
    let rows = rows(&rt);
    let of_one_row: Vec<_> = (0..10).filter(|line| rows.height_of(*line) == 1).collect();
    // The blanks at the end of the line 5 stay behind its letters, past the edge, as the field draws them.
    assert_eq!(of_one_row, [0, 5, 8, 9]);
    let id = rt.state.editor.front().unwrap().id;
    let gutter = rect(&rt, &format!("editor-gutter-{id}"));
    let is_before = |at: [f32; 4]| at[0] >= gutter[0] && at[0] + at[2] <= gutter[0] + gutter[2];
    let shown = rt.elements().into_iter().filter(|element| {
        is_before(element.rect) && element.opacity * element.layer_opacity > 0.01
    });
    let numbers = shown.filter_map(|element| {
        let number: usize = element.text?.parse().ok()?;
        let row = (element.rect[1] - gutter[1] - PAD_Y) / line_px(&rt);
        Some((number, row.round() as usize))
    });
    let numbers: Vec<_> = numbers.collect();
    assert!(numbers.len() > 5, "{numbers:?}");
    for (number, row) in numbers {
        assert_eq!(row, rows.of(number - 1), "the number {number}");
    }

    for (name, settings) in [
        ("notes.ts", ""),
        ("notes.md", "[editor]\nsoft-wrap = false\n"),
        ("notes.md", "[editor]\nsoft-wrap-files = [\"*.log\"]\n"),
    ] {
        let (_project, rt) = started(name, &text, settings);
        assert!(!is_wrapped(&rt), "{name} with {settings:?}");
        assert!(self::rows(&rt).are_the_lines());
    }
    let settings = "[editor]\nsoft-wrap-files = [\"*.log; *.TS\"]\n";
    assert!(
        is_wrapped(&started("notes.ts", &text, settings).1),
        "as the reference writes them"
    );
}

/// E40, ED-113: the command wraps the text in front and stops it, for its tab only; the menu of the margin says so.
#[test]
fn e40_ed113_the_command_and_the_menu_wrap_the_text() {
    let (_project, mut rt) = started("a.ts", &text(), "");
    let is_checked = |rt: &mut Runtime<State>| {
        let id = rt.state.editor.front().unwrap().id;
        let [x, y, width, _] = rect(rt, &format!("editor-gutter-{id}"));
        rt.secondary_down(x + width / 2., y + 40.);
        rt.secondary_up(x + width / 2., y + 40.);
        settle(rt, 2);
        let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
        let item = menu.items().find(|item| item.title == "Soft-Wrap");
        item.unwrap().is_checked
    };
    assert!(!is_wrapped(&rt));
    ran(&mut rt, TOGGLE, Vec::new());
    assert!(is_wrapped(&rt));
    assert_as_drawn(&rt, "after the command");
    assert!(is_checked(&mut rt));
    // The item is the command: the text stops. The items of the breakpoint of the line come before it (R8).
    let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
    let at = menu.items().position(|item| item.title == "Soft-Wrap");
    click(&mut rt, &item_key(at.unwrap()));
    crate::testing::wait_until(&mut rt, "the lines do not wrap", |s| {
        !s.editor.front().unwrap().parts.code_view.wraps.is_on()
    });
    settle(&mut rt, 40);
    assert!(rows(&rt).are_the_lines());
    assert!(!is_checked(&mut rt));
    press_keys(&mut rt, "escape");
    ran(&mut rt, CONFIGURE, Vec::new());
    let shown = rt.state.settings_window.shown();
    for key in [
        "editor.soft-wrap",
        "editor.soft-wrap-files",
        "editor.soft-wrap-longer-than",
    ] {
        assert!(shown.iter().any(|found| found == key), "{key}: {shown:?}");
    }
    let settings = &rt.state.editor.link.as_ref().unwrap().settings;
    assert_eq!(
        choice(settings, LINE_NUMBERS),
        "absolute",
        "nothing else changed"
    );
}

/// E40, ED-115: a text with a line longer than the setting says wraps whatever its name is, also when it gets so long
/// while it is typed; a person may stop it.
#[test]
fn e40_ed115_a_very_long_line_wraps_by_itself() {
    let settings = "[editor]\nsoft-wrap-longer-than = 1000\n";
    let (_project, mut rt) = started(
        "a.ts",
        &format!("a;\n{}\nb;\n", "ж".repeat(1_000)),
        settings,
    );
    assert!(!is_wrapped(&rt), "a thousand letters are not more");
    let end = rt.state.editor.front().unwrap().snapshot.len() - 4;
    select(&mut rt, end..end);
    type_text(&mut rt, "ж");
    settle(&mut rt, 3);
    assert!(is_wrapped(&rt));
    assert_as_drawn(&rt, "one letter more");
    ran(&mut rt, TOGGLE, Vec::new());
    assert!(!is_wrapped(&rt));
    let settings = "[editor]\nsoft-wrap-longer-than = 0\n";
    let (_project, rt) = started("a.ts", &"x".repeat(200_000), settings);
    assert!(!is_wrapped(&rt), "never");
}

/// E40: after each edit the rows are the ones of the text, though only the lines it touched are measured again.
#[test]
fn e40_the_rows_follow_the_edits() {
    let (_project, mut rt) = started("notes.txt", &text(), "");
    let place = |rt: &Runtime<State>, words: &str| {
        let text = &rt.state.editor.front().unwrap().snapshot;
        text.find(words).unwrap()
    };
    let steps: [(&str, usize, &str); 8] = [
        ("short", 5, "enter"),
        ("lazy", 0, "enter"),
        ("xxx", 300, "enter"),
        ("yyy", 0, "backspace"),
        ("the end", 0, "backspace"),
        ("indented", 0, "cmd-shift-right"),
        ("indented", 0, "delete"),
        ("end", 0, "cmd-z"),
    ];
    let mut before = rows(&rt).count();
    let mut changed = 0;
    for (words, after, keys) in steps {
        let at = place(&rt, words) + after;
        select(&mut rt, at..at);
        press_keys(&mut rt, keys);
        settle(&mut rt, 2);
        assert_as_drawn(&rt, &format!("{keys} at {words}"));
        let now = rows(&rt).count();
        changed += usize::from(now != before);
        before = now;
    }
    assert!(changed > 3, "the edits change the rows: {changed}");
    let at = place(&rt, "short");
    select(&mut rt, at..at);
    for _ in 0..40 {
        type_text(&mut rt, "word ");
    }
    settle(&mut rt, 1);
    assert_as_drawn(&rt, "a line that gets long");
    let all = rt.state.editor.front().unwrap().snapshot.len();
    select(&mut rt, 0..all);
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    assert_as_drawn(&rt, "all of it goes");
    assert!(rows(&rt).are_the_lines());
}

/// E40, ED-114: the signs of the wrap are after the rows of the line of the caret only, behind their last letters.
#[test]
fn e40_ed114_the_signs_are_on_the_line_of_the_caret() {
    let (_project, mut rt) = started("notes.md", &text(), "");
    let signs = |rt: &Runtime<State>| -> Vec<usize> {
        let count = rows(rt).count();
        let there = (0..count).filter(|row| rt.presented(&sign_key(*row)).is_some());
        there.collect()
    };
    assert!(signs(&rt).is_empty(), "the caret is on a line of one row");
    for line in [1, 4] {
        let at = rt.state.editor.front().unwrap().start_of(line) + 3;
        select(&mut rt, at..at);
        let rows = rows(&rt);
        let first = rows.of(line);
        let expected: Vec<_> = (first..first + rows.height_of(line) - 1).collect();
        assert!(!expected.is_empty());
        assert_eq!(signs(&rt), expected, "the line {line}");
        let id = rt.state.editor.front().unwrap().id;
        let field = rect(&rt, &text_key(id));
        for row in expected {
            let [x, y, ..] = rect(&rt, &sign_key(row));
            let is_near_the_edge =
                x > field[0] + field[2] * 0.7 && x <= field[0] + field[2] - PAD_X;
            assert!(is_near_the_edge, "{x} in {field:?}");
            assert!((y - field[1] - PAD_Y - row as f32 * line_px(&rt)).abs() < 0.6);
        }
        let band = rect(&rt, &format!("editor-caret-line-{id}"));
        assert_eq!(
            band[3],
            rows.height_of(line) as f32 * line_px(&rt),
            "all of the line"
        );
    }
}

/// E40, E35: a fold in a line that wraps: the rows are the ones that are drawn, what stands for it is in its row.
#[test]
fn e40_e35_a_fold_and_a_wrap_together() {
    let long = "aaaa bbbb cccc dddd ".repeat(12);
    let text = format!(
        "f(\"{long}\", () => {{\n  {long}\n  b();\n}}, \"{long}\");\n{}",
        "c();\n".repeat(10)
    );
    let (_project, mut rt) = started("a.ts", &text, "");
    ran(&mut rt, TOGGLE, Vec::new());
    assert_as_drawn(&rt, "before the fold");
    let before = rows(&rt).count();
    ran(&mut rt, "editor.fold-all", Vec::new());
    settle(&mut rt, 2);
    let folds = rt.state.editor.front_folding().folds().seen().to_vec();
    assert_eq!(folds.len(), 1, "{folds:?}");
    assert_as_drawn(&rt, "folded");
    let now = rows(&rt);
    assert!(
        now.count() < before && now.height_of(0) > 3,
        "{}",
        now.height_of(0)
    );
    assert_eq!(now.count(), now.height_of(0) + 11, "the lines after it");
    let hidden = folds[0].region.hidden.start;
    let placeholder = placeholder_key(hidden);
    assert!(row_of(&rt, &placeholder) > 0, "the line goes on in it");
    let id = rt.state.editor.front().unwrap().id;
    let (at, field) = (rect(&rt, &placeholder), rect(&rt, &text_key(id)));
    assert!(at[0] + at[2] <= field[0] + field[2], "{at:?} in {field:?}");
    // What the field has drawn there is the placeholder.
    let drawn = Rc::new(Cell::new(None));
    let found = drawn.clone();
    rt.update(move |_, tx| {
        let (x, y) = (at[0] + 2., at[1] + at[3] / 2.);
        tx.text_at_in(text_key(id), x, y, true, move |_: &mut State, hit, _| {
            found.set(hit.map(|hit| hit.offset()));
        });
    });
    settle(&mut rt, 2);
    assert_eq!(drawn.get(), Some(hidden));
    ran(&mut rt, "editor.unfold-all", Vec::new());
    settle(&mut rt, 2);
    assert_as_drawn(&rt, "unfolded");
    assert_eq!(rows(&rt).count(), before);
}

/// E40: another width of the window breaks the lines in other places, and what stood at the top stays there.
#[test]
fn e40_the_rows_follow_the_width_of_the_window() {
    let filler: String = (0..200)
        .map(|at| format!("{at} {}\n", "word ".repeat(40)))
        .collect();
    let (_project, mut rt) = started("notes.md", &filler, "");
    let wide = rows(&rt).count();
    let top = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        let row = (tab.scroll.get()[1] - PAD_Y) / line_px(rt);
        tab.rows().line_at((row + 0.5) as usize).0
    };
    let y = PAD_Y + rows(&rt).of(120) as f32 * line_px(&rt);
    rt.update(move |s, _| {
        s.editor.front().unwrap().scroll.set([0., y]);
        s.editor.seen = None;
        s.editor.touched();
    });
    settle(&mut rt, 3);
    assert_eq!(top(&rt), 120);
    let (width, height) = crate::window::SIZE;
    rt.set_viewport((width * 0.6, height), 2.);
    settle(&mut rt, 6);
    assert!(rows(&rt).count() > wide, "{} and {wide}", rows(&rt).count());
    assert_as_drawn(&rt, "a narrow window");
    assert_eq!(top(&rt), 120);
}

/// E40, E50: larger letters break the lines in other places; what stood at the top stays there, in a tab that was behind
/// too.
#[test]
fn e40_e50_the_rows_follow_the_size_of_the_letters() {
    // Of many lengths: some of them take a row more with each size.
    let filler: String = (0..200)
        .map(|at| format!("{at} {}\n", "word ".repeat(10 + at % 60)))
        .collect();
    let project = TestProject::new()
        .file("notes.md", &filler)
        .file("other.md", &filler);
    let mut rt = window(&project);
    open(&mut rt, "notes.md");
    settle(&mut rt, 3);
    let top = |rt: &Runtime<State>| {
        let id = rt.state.editor.front().unwrap().id;
        let scrolled = rect(rt, &scroll_key(id))[1] - rect(rt, &text_key(id))[1];
        let row = (scrolled - PAD_Y) / line_px(rt);
        rows(rt).line_at((row + 0.5) as usize)
    };
    let y = PAD_Y + rows(&rt).of(120) as f32 * line_px(&rt);
    rt.update(move |s, _| {
        s.editor.front().unwrap().scroll.set([0., y]);
        s.editor.seen = None;
        s.editor.touched();
    });
    settle(&mut rt, 3);
    assert_eq!(top(&rt), (120, 0));
    let before = rows(&rt).count();
    for _ in 0..3 {
        ran(&mut rt, "editor.increase-font-size", Vec::new());
        settle(&mut rt, 4);
        assert_as_drawn(&rt, "larger letters");
        assert_eq!(top(&rt), (120, 0));
    }
    assert!(rows(&rt).count() > before);
    open(&mut rt, "other.md");
    settle(&mut rt, 2);
    for _ in 0..3 {
        ran(&mut rt, "editor.decrease-font-size", Vec::new());
        settle(&mut rt, 2);
    }
    open(&mut rt, "notes.md");
    settle(&mut rt, 4);
    assert_as_drawn(&rt, "it was behind");
    assert_eq!(top(&rt), (120, 0));
    assert_eq!(rows(&rt).count(), before);
}

/// E40, E26: each split has its own width, and the rows of both are the ones that are drawn while a person types in one and
/// goes over to the other.
#[test]
fn e40_e26_each_split_wraps_at_its_width() {
    let (_project, mut rt) = started("notes.md", &text(), "");
    let whole = rows(&rt).count();
    ran(&mut rt, "editor.split-right", Vec::new());
    settle(&mut rt, 3);
    let [right, left] = rt.state.editor.texts_in_sight()[..] else {
        panic!("two texts");
    };
    assert_as_drawn(&rt, "two halves");
    assert!(rows(&rt).count() > whole, "a half is narrower");
    let Node::Division(division) = rt.state.editor.parts.splits.layout().root() else {
        panic!("a split");
    };
    let (x, y) = rt.find(&edge_key(division.id)).expect("the edge");
    rt.pointer_down(x, y);
    for by in [-80., -160.] {
        rt.pointer_move(x + by, y);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x - 160., y);
    settle(&mut rt, 6);
    assert_as_drawn(&rt, "the left one is narrow");
    let rows_of = |rt: &Runtime<State>, id: u64| {
        let tab = rt.state.editor.tab(id).unwrap();
        tab.rows().count()
    };
    assert!(rows_of(&rt, left) > rows_of(&rt, right));
    for id in [left, right, left] {
        rt.update(move |s, _| enter_tab(&mut s.editor, id));
        settle(&mut rt, 2);
        select(&mut rt, 5..5);
        type_text(&mut rt, " and a few more words that make the line long");
        settle(&mut rt, 3);
        assert_as_drawn(&rt, "typed in one of them");
    }
}

/// E40, E39: the blanks of a line that wraps have their signs in each of its rows.
#[test]
fn e40_e39_the_blanks_of_the_rows_have_their_signs() {
    let settings = "[editor]\nshow-whitespaces = true\n";
    let (_project, rt) = started("notes.md", &format!("a\n{}\n", "ab ".repeat(150)), settings);
    let rows = rows(&rt);
    assert!(rows.height_of(1) > 2);
    let mut signs = 0;
    for row in 1..=rows.height_of(1) {
        let of_the_row = rt.elements().into_iter().filter(|element| {
            let mut path = element.path.split('/');
            path.any(|key| key == blanks_key(row)) && element.text.is_some()
        });
        let texts: Vec<_> = of_the_row.filter_map(|element| element.text).collect();
        assert_eq!(texts.len(), 1, "the row {row}: {texts:?}");
        assert!(
            texts[0].starts_with("  ·"),
            "after the first two letters: {texts:?}"
        );
        signs += texts[0].matches('·').count();
    }
    assert_eq!(signs, 150);
}

/// E40, E39, RS-11: the signs of the rows after the first one stand where the rows begin, under the first letter of the line.
#[test]
fn e40_e39_the_signs_follow_the_indent_of_the_rows() {
    let settings = "[editor]\nshow-whitespaces = true\nsoft-wrap-indent = true\n";
    let text = format!("a\n        {}\n", "ab ".repeat(150));
    let (_project, rt) = started("notes.md", &text, settings);
    let rows = rows(&rt);
    let lefts: Vec<f32> = (1..=rows.height_of(1))
        .map(|row| {
            let elements = rt.elements().into_iter().filter(|element| {
                let mut path = element.path.split('/');
                path.any(|key| key == blanks_key(row)) && element.text.is_some()
            });
            let lefts = elements.map(|element| element.rect[0]);
            lefts.fold(f32::INFINITY, f32::min)
        })
        .collect();
    assert!(lefts.len() > 2, "{lefts:?}");
    let indent = 8. * rune::text::advance("0", rt.state.code_font.style());
    for left in &lefts[1..] {
        assert!((left - lefts[0] - indent).abs() < 0.5, "{lefts:?} {indent}");
    }
}

/// E40, NFR-1: a key lays out the line it is typed in, not the text; a line that fits is not laid out at all.
#[test]
fn e40_nfr1_a_key_measures_its_line_only() {
    let long = "word ".repeat(60);
    let (_project, mut rt) = started("notes.md", &format!("short\n{long}\n").repeat(1_000), "");
    let measured = MEASURED.get();
    assert!((1_000..1_100).contains(&measured), "{measured} at first");
    let at = rt.state.editor.front().unwrap().start_of(1_001) + 7;
    select(&mut rt, at..at);
    settle(&mut rt, 2);
    let before = MEASURED.get();
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    let measured = MEASURED.get() - before;
    assert!(measured < 20, "{measured} for a key");
    assert_as_drawn(&rt, "after the key");
}

/// E40, RS-11: the rows after the first one of a line begin under its first letter, or in the middle when that is further:
/// a press puts the caret at the letter that is counted there. Without the setting they begin at the left.
#[test]
fn e40_rs11_the_rows_of_a_line_begin_under_its_first_letter() {
    let words = "the quick brown fox jumps over the lazy dog ".repeat(6);
    let lines = [
        format!("    - {words}"),
        format!("{}{words}", " ".repeat(120)),
        format!("\t\t- {words}"),
        format!(
            "      {}",
            "широкая электрификация южных губерний ".repeat(6)
        ),
        format!("  {}", "x".repeat(400)),
        format!("- {words}"),
        "the end".to_owned(),
    ];
    for is_indented in [true, false] {
        let settings = format!("[editor]\nsoft-wrap-indent = {is_indented}\n");
        let (_project, mut rt) = started("notes.md", &lines.join("\n"), &settings);
        let what = format!("with {INDENT} = {is_indented}");
        assert_as_drawn(&rt, &what);
        let style = rt.state.code_font.style();
        let (cell, height) = (rune::text::advance("0", style), style.line_px());
        let id = rt.state.editor.front().unwrap().id;
        let (field, viewport) = (rect(&rt, &text_key(id)), rect(&rt, &scroll_key(id)));
        let half = (field[2] - 2. * PAD_X) / 2.;
        let mut pressed = 0;
        for (line, words) in lines.iter().enumerate() {
            // The letters that begin a row after the first one, with their places.
            let tab = rt.state.editor.front().unwrap();
            let start = tab.start_of(line);
            let mut top = tab.box_of(&(start..start + 1), style)[1];
            let mut firsts = Vec::new();
            for (at, letter) in words.char_indices() {
                let at = start + at;
                let there = tab.box_of(&(at..at + letter.len_utf8()), style);
                if there[1] > top {
                    top = there[1];
                    firsts.push((at, at + letter.len_utf8(), there));
                }
            }
            let shown = cells(words, tab.indentation.size as usize);
            let blanks = shown.len() - shown.trim_start().len();
            let expected = match is_indented {
                true => (blanks as f32 * cell).min(half),
                false => 0.,
            };
            for (at, next, [left, top, ..]) in firsts {
                let is_there = (left - PAD_X - expected).abs() < 0.5;
                assert!(is_there, "{what}, the line {line}: {left}, not {expected}");
                let y = field[1] + top + height / 2.;
                if y > viewport[1] + viewport[3] - height {
                    continue;
                }
                for (at, x) in [(at, left), (next, left + cell)] {
                    rt.pointer_down(field[0] + x + 1., y);
                    rt.pointer_up(field[0] + x + 1., y);
                    settle(&mut rt, 1);
                    let focus = rt.state.editor.front().unwrap().edit.focus;
                    assert_eq!(focus, at, "{what}, the line {line}");
                    pressed += 1;
                }
            }
        }
        assert!(pressed > 10, "{what}: {pressed} letters were in sight");
    }
}

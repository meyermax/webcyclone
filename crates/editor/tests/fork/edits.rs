//! Edits of several ranges as one change (`EditorState::apply_edits`): what "replace all", formatting,
//! renaming and a file changed on the disk are applied with.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui_kit::{
    EntityInputHandler as _, TestAppContext, Window,
    base::input::{HighlightStyleResolver, InputHighlighter},
    component::input::{EditorState, FoldRange, InputEdit, RangeDecoration, Rope},
};

use crate::harness::{Probe, nth, open};

type Edits = Vec<(Range<usize>, String)>;

/// Every one of two bytes or more in UTF-8, the emoji of one or more code points.
const SOURCE: &str = "const цена = 1; // 🚀\nconst имя = \"👩‍👩‍👧 семья\";\nlog(цена, имя, цена);\n";

fn apply(probe: &Probe, edits: Edits, cx: &mut TestAppContext) -> bool {
    let applied = probe.edit(cx, |editor, window, cx| {
        editor.apply_edits(edits, window, cx)
    });
    probe.draw(cx);
    applied
}

/// The edits that rename `цена` and wrap the string.
fn renaming() -> Edits {
    let quoted = nth(SOURCE, "\"👩‍👩‍👧 семья\"", 0);
    vec![
        (nth(SOURCE, "цена", 0), "стоимость".to_owned()),
        (quoted.start..quoted.start, "t(".to_owned()),
        (quoted.end..quoted.end, " /* 🎉 */)".to_owned()),
        (nth(SOURCE, "цена", 1), "стоимость".to_owned()),
        (nth(SOURCE, "цена", 2), "стоимость".to_owned()),
    ]
}

const RENAMED: &str = "const стоимость = 1; // 🚀\n\
     const имя = t(\"👩‍👩‍👧 семья\" /* 🎉 */);\n\
     log(стоимость, имя, стоимость);\n";

#[gpui_kit::test]
async fn ed3_edits_of_several_ranges_are_one_change_and_one_undo_step(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    probe.changes(cx);
    assert!(apply(&probe, renaming(), cx));
    assert_eq!(probe.text(cx), RENAMED);
    assert_eq!(probe.changes(cx), 1, "one event for all the edits");

    probe.press("cmd-z", cx);
    assert_eq!(probe.text(cx), SOURCE, "one step undoes all of them");
    assert_eq!(probe.changes(cx), 1, "undo is one change too");
    probe.press("cmd-shift-z", cx);
    assert_eq!(probe.text(cx), RENAMED, "and one step makes them again");
    assert_eq!(probe.changes(cx), 1);
}

/// Edits next to each other are where the order in which they are made, undone and made again matters.
#[gpui_kit::test]
async fn ed3_ed7_any_edits_are_made_undone_and_made_again(cx: &mut TestAppContext) {
    // The same numbers in every run: xorshift.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let probe = open("typescript", "", cx);
    for _ in 0..60 {
        let text: String = (0..random(40))
            .map(|_| ["я", "🚀", "a", "\n", "👩‍👩‍👧", "é"][random(6)])
            .collect();
        let offsets: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
        let offsets = [offsets, vec![text.len()]].concat();
        let mut edits: Edits = Vec::new();
        let mut at = 0;
        while at < offsets.len() {
            // The next one is right behind this one, or a few characters further.
            let end = (at + random(3)).min(offsets.len() - 1);
            let replacement = ["", "", "ж", "🎉🎉", "x\ny"][random(5)].to_owned();
            edits.push((offsets[at]..offsets[end], replacement));
            at = end + random(3).max(usize::from(end == offsets.len() - 1));
        }
        for swapped in (1..edits.len()).rev() {
            edits.swap(swapped, random(swapped + 1));
        }
        let mut sorted = edits.clone();
        sorted.sort_by_key(|(range, _)| (range.start, range.end));
        let mut expected = String::new();
        let mut copied = 0;
        for (range, replacement) in &sorted {
            expected.push_str(&text[copied..range.start]);
            expected.push_str(replacement);
            copied = range.end;
        }
        expected.push_str(&text[copied..]);

        probe.edit(cx, |editor, window, cx| {
            editor.set_value(text.clone(), window, cx)
        });
        let case = format!("{text:?} {edits:?}");
        assert!(apply(&probe, edits, cx), "{case}");
        assert_eq!(probe.text(cx), expected, "{case}");
        for expected in [&text, &expected, &text] {
            let key = match expected == &text {
                true => "cmd-z",
                false => "cmd-shift-z",
            };
            probe.press(key, cx);
            assert_eq!(&probe.text(cx), expected, "{key} {case}");
        }
    }
}

/// LSP allows any order; `apply_lsp_edits` makes `A bbb ccC` of the last line here.
#[gpui_kit::test]
async fn ed6_the_order_in_which_edits_are_given_does_not_matter(cx: &mut TestAppContext) {
    let orders: [fn(&mut Edits); 4] = [
        |_| {},
        |edits| edits.reverse(),
        |edits| edits.swap(0, 3),
        |edits| edits.rotate_left(2),
    ];
    for order in orders {
        let probe = open("typescript", SOURCE, cx);
        let mut edits = renaming();
        order(&mut edits);
        assert!(apply(&probe, edits.clone(), cx));
        assert_eq!(probe.text(cx), RENAMED, "{edits:?}");
    }

    let probe = open("typescript", "aaa bbb ccc\n", cx);
    let edits = vec![(0..3, "A".to_owned()), (8..11, "C".to_owned())];
    assert!(apply(&probe, edits, cx));
    assert_eq!(probe.text(cx), "A bbb C\n");
}

/// The rule of LSP for edits that start at one place.
#[gpui_kit::test]
async fn ed6_insertions_at_one_place_keep_their_order_and_come_before_a_replacement_there(
    cx: &mut TestAppContext,
) {
    let probe = open("typescript", "да нет\n", cx);
    let no = nth("да нет\n", "нет", 0);
    let edits = vec![
        (no.start..no.start, "1".to_owned()),
        (no.clone(), "🎉".to_owned()),
        (no.start..no.start, "2".to_owned()),
        (no.end..no.end, "3".to_owned()),
        (no.end..no.end, "4".to_owned()),
    ];
    assert!(apply(&probe, edits, cx));
    assert_eq!(probe.text(cx), "да 12🎉34\n");
    probe.press("cmd-z", cx);
    assert_eq!(probe.text(cx), "да нет\n");
}

/// Every selection as the text it selects, or as the text after it for a cursor; `<` if the caret is first.
fn selections(probe: &Probe, cx: &TestAppContext) -> Vec<String> {
    let text = probe.text(cx);
    let ranges = probe.read(cx, EditorState::selected_ranges);
    ranges
        .into_iter()
        .map(|(range, reversed)| {
            let direction = if reversed { "<" } else { "" };
            match &text[range.clone()] {
                "" => {
                    let rest: String = text[range.start..].chars().take(3).collect();
                    format!("|{rest}")
                }
                selected => format!("{direction}{selected}"),
            }
        })
        .collect()
}

#[gpui_kit::test]
async fn ed2_ed6_cursors_and_selections_stay_on_their_text(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    let family = nth(SOURCE, "👩‍👩‍👧", 0);
    let log = nth(SOURCE, "log", 0);
    let end = SOURCE.len() - ");\n".len();
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range_with_direction(family.clone(), true, cx);
        editor.add_selection(log.clone(), cx);
        editor.add_selection(end..end, cx);
    });
    let before = ["<👩‍👩‍👧", "log", "|);\n"];
    assert_eq!(selections(&probe, cx), before);

    assert!(apply(&probe, renaming(), cx));
    assert_eq!(selections(&probe, cx), before);
    probe.press("cmd-z", cx);
    assert_eq!(selections(&probe, cx), before, "undo");
    probe.press("cmd-shift-z", cx);
    assert_eq!(selections(&probe, cx), before, "redo");

    // And they still are cursors: typing replaces the selections.
    probe.type_text("ё", cx);
    let typed = RENAMED
        .replace("👩‍👩‍👧", "ё")
        .replace("log", "ё")
        .replace("стоимость);", "стоимостьё);");
    assert_eq!(probe.text(cx), typed);
}

/// The edges of selections, cursors at the edges of edits, and what is inside a replaced range.
#[gpui_kit::test]
async fn ed2_ed6_a_selection_does_not_grow_and_a_cursor_in_replaced_text_stays_in_it(
    cx: &mut TestAppContext,
) {
    let text = "раз два три\n";
    let two = nth(text, "два", 0);
    let middle = two.start + "д".len();
    for (selected, edit, replacement, expected) in [
        // Text inserted at the edges of a selection is not selected.
        (two.clone(), two.start..two.start, "🎉", "два"),
        (two.clone(), two.end..two.end, "🎉", "два"),
        // A cursor stays before text inserted at it.
        (middle..middle, middle..middle, "🎉", "|🎉ва"),
        // A cursor and a selection in replaced text keep their distance from its start, and do not split
        // characters or leave it.
        (middle..middle, two.clone(), "кот", "|от "),
        (middle..middle, two.clone(), "🎉🎉", "|🎉🎉 "),
        (middle..middle, two.clone(), "a", "| тр"),
        (middle..middle, two.clone(), "", "| тр"),
        (middle..two.end - 2, two.clone(), "котик", "о"),
        // The end of replaced text is an edge of it too.
        (middle..two.end, two.clone(), "котик", "отик"),
        // The replaced text is a part of the selection.
        (0..text.len() - 1, two.clone(), "🎉", "раз 🎉 три"),
        // At the edges of replaced text.
        (two.start..two.start, two.clone(), "кот", "|кот"),
        (two.end..two.end, two.clone(), "кот", "| тр"),
    ] {
        let probe = open("typescript", text, cx);
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(selected.clone(), cx)
        });
        let edits = vec![(edit.clone(), replacement.to_owned())];
        assert!(apply(&probe, edits, cx));
        assert_eq!(
            selections(&probe, cx),
            [expected],
            "{selected:?}, {edit:?} -> {replacement:?}"
        );
    }

    // Cursors that come together are one.
    let probe = open("typescript", text, cx);
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(two.start..two.start, cx);
        editor.add_selection(two.end..two.end, cx);
    });
    assert!(apply(&probe, vec![(two.clone(), String::new())], cx));
    assert_eq!(selections(&probe, cx), ["| тр"]);

    // CR LF is one character for a cursor.
    for (selected, expected) in [(2..2, "|\r\nd"), (2..4, "\r\nd")] {
        let probe = open("typescript", "abcd", cx);
        probe.edit(cx, |editor, _, cx| editor.set_selected_range(selected, cx));
        assert!(apply(&probe, vec![(0..3, "!\r\n".to_owned())], cx));
        assert_eq!(selections(&probe, cx), [expected]);
    }
}

#[gpui_kit::test]
async fn ed2_ed6_the_arrow_down_goes_from_where_the_cursors_are_now(cx: &mut TestAppContext) {
    let text = "абвгд\nабвгд\nабвгд\nабвгд\n";
    let line = "абвгд\n".len();
    let letter = "а".len();
    let probe = open("typescript", text, cx);
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(letter..letter, cx);
        editor.add_selection(2 * line + letter..2 * line + letter, cx);
    });
    probe.draw(cx);
    // Both cursors are two letters further to the right.
    let edits = [0, 2].map(|n| (n * line..n * line, "ёё".to_owned()));
    assert!(apply(&probe, edits.to_vec(), cx));
    probe.press("down", cx);
    probe.type_text("|", cx);
    assert_eq!(probe.text(cx), "ёёабвгд\nабв|гд\nёёабвгд\nабв|гд\n");
}

fn lines(count: usize) -> String {
    (0..count)
        .map(|line| format!("const цена{line} = {line};\n"))
        .collect()
}

/// The edits that put a line before each of `lines`.
fn new_lines(text: &str, lines: &[usize]) -> Edits {
    lines
        .iter()
        .map(|line| {
            let start = nth(text, &format!("const цена{line} "), 0).start;
            (start..start, "// 🚀\n".to_owned())
        })
        .collect()
}

#[gpui_kit::test]
async fn ed6_the_view_stays_on_its_text_whatever_is_edited_around_it(cx: &mut TestAppContext) {
    let text = lines(300);
    for (edited, shift) in [
        // Below the view, inside it, above it, at its first line, everywhere.
        (&[290][..], 0.),
        (&[105], 0.),
        (&[2, 50], 2.),
        (&[100], 1.),
        (&[2, 50, 100, 105, 290], 3.),
    ] {
        let probe = open("typescript", &text, cx);
        // The cursor is where nobody looks, and nobody is taken there.
        let cursor = nth(&text, "цена200", 0).start;
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(cursor..cursor, cx)
        });
        probe.draw(cx);
        probe.scroll_to_line(100.5, cx);
        assert_eq!(probe.first_visible_line(cx), 100.5);

        assert!(apply(&probe, new_lines(&text, edited), cx));
        assert_eq!(
            probe.first_visible_line(cx),
            100.5 + shift,
            "lines before {edited:?}"
        );
        assert_eq!(selections(&probe, cx), ["|цен"]);
        probe.settle(cx);
        assert_eq!(probe.first_visible_line(cx), 100.5 + shift, "later too");
    }
}

#[gpui_kit::test]
async fn ed6_the_view_at_the_start_of_the_text_stays_there(cx: &mut TestAppContext) {
    let text = lines(300);
    let probe = open("typescript", &text, cx);
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(text.len()..text.len(), cx)
    });
    probe.draw(cx);
    probe.scroll_to_line(0., cx);
    assert!(apply(&probe, new_lines(&text, &[0, 1, 299]), cx));
    assert_eq!(probe.first_visible_line(cx), 0.);
}

#[gpui_kit::test]
async fn ed6_the_view_counts_the_lines_that_are_shown_not_those_of_the_text(
    cx: &mut TestAppContext,
) {
    // A function of ten lines, folded, is one line of three that are shown.
    let function = format!("function да() {{\n{}}}\n", lines(8));
    let text = format!("{function}{}", lines(300));
    let probe = open("typescript", &text, cx);
    assert!(probe.edit(cx, |editor, _, cx| editor.set_folded(0, true, cx)));
    probe.draw(cx);
    probe.scroll_to_line(50., cx);
    let first_line = |cx: &TestAppContext| {
        probe.read(cx, |editor| {
            editor
                .visible_row_range()
                .expect("the editor is laid out")
                .start
        })
    };
    let before = first_line(cx);
    assert!(before > 50, "the folded lines are counted: {before}");

    let call = nth(&text, "const цена20 ", 0).start;
    let edits = vec![(call..call, "// 1\n// 2\n// 3\n".to_owned())];
    assert!(apply(&probe, edits, cx));
    assert_eq!(probe.first_visible_line(cx), 53.);
    assert_eq!(first_line(cx), before + 3, "the same line of the text");
}

/// What an editor told its highlighter, the ranges of each batch of edits, and asked it for.
#[derive(Debug, PartialEq)]
enum Told {
    Edits(Vec<Range<usize>>),
    Folds,
}

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<Told>>>);

impl Log {
    fn push(&self, told: Told) {
        self.0.borrow_mut().push(told);
    }

    fn take(&self) -> Vec<Told> {
        self.0.take()
    }
}

struct Recorder(Log);

impl InputHighlighter for Recorder {
    fn language(&self) -> gpui_kit::SharedString {
        "typescript".into()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        _: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut gpui_kit::Context<EditorState>,
    ) {
        let edit = edit.map(|edit| edit.start_byte..edit.old_end_byte);
        self.0.push(Told::Edits(edit.into_iter().collect()));
    }

    fn update_batch(
        &mut self,
        edits: &[(InputEdit, Rope)],
        _: bool,
        _: &mut Window,
        _: &mut gpui_kit::Context<EditorState>,
    ) {
        let edits = edits.iter();
        let ranges = edits.map(|(edit, _)| edit.start_byte..edit.old_end_byte);
        self.0.push(Told::Edits(ranges.collect()));
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, gpui_kit::HighlightStyle)> {
        vec![(range.clone(), gpui_kit::HighlightStyle::default())]
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.0.push(Told::Folds);
        Vec::new()
    }
}

#[gpui_kit::test]
async fn ed1_ed6_the_highlighter_reparses_once_and_only_the_edited_ranges(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    let log = Log::default();
    let recorder = log.clone();
    probe.edit(cx, |editor, _, cx| {
        let factory = move |_: &str| Some(Box::new(Recorder(recorder.clone())) as Box<_>);
        editor.set_highlighter_factory(Rc::new(factory), cx);
    });
    probe.settle(cx);
    log.take();

    let ranges = |text: &str, parts: &[(&str, usize)]| {
        // From the last to the first, so the offsets are those of the text before the edits.
        let ranges = parts.iter().rev().map(|(part, n)| nth(text, part, *n));
        vec![Told::Edits(ranges.collect()), Told::Folds]
    };
    assert!(apply(&probe, renaming(), cx));
    let mut renamed: Vec<_> = renaming().into_iter().map(|(range, _)| range).collect();
    renamed.reverse();
    assert_eq!(log.take(), [Told::Edits(renamed.clone()), Told::Folds]);

    // Undo and redo tell it the same.
    probe.press("cmd-z", cx);
    let undone = ranges(
        RENAMED,
        &[
            ("стоимость", 0),
            ("t(", 0),
            (" /* 🎉 */)", 0),
            ("стоимость", 1),
            ("стоимость", 2),
        ],
    );
    assert_eq!(log.take(), undone);
    probe.press("cmd-shift-z", cx);
    assert_eq!(log.take(), [Told::Edits(renamed), Told::Folds]);
}

#[gpui_kit::test]
async fn ed3_ed6_decorations_outside_of_the_edits_only_move(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    let decorated = ["🚀", "имя", "👩‍👩‍👧", "log"];
    let ranges = decorated.map(|part| nth(SOURCE, part, 0));
    let decorations = ranges.map(RangeDecoration::new);
    let collection = probe.edit(cx, |editor, _, cx| {
        editor.create_range_decorations_collection(decorations.to_vec(), cx)
    });

    assert!(apply(&probe, renaming(), cx));
    for (text, key) in [
        (RENAMED, "cmd-z"),
        (SOURCE, "cmd-shift-z"),
        (RENAMED, "cmd-z"),
    ] {
        assert_eq!(probe.text(cx), text);
        let expected = decorated.map(|part| nth(text, part, 0));
        assert_eq!(
            cx.read(|cx| collection.get_ranges(cx)),
            expected,
            "before {key}"
        );
        probe.press(key, cx);
    }
}

#[gpui_kit::test]
async fn ed4_ed6_folds_outside_of_the_edits_stay_folded(cx: &mut TestAppContext) {
    let function = |name| format!("function {name}() {{\n  1;\n  2;\n}}\n");
    let text = ["а", "б", "в"].map(function).concat();
    let probe = open("typescript", &text, cx);
    assert!(probe.edit(cx, |editor, _, cx| editor.set_folded(4, true, cx)));
    let edits = vec![
        (nth(&text, "1", 0), "'🎉';\n  1".to_owned()),
        (nth(&text, "2", 2), "два".to_owned()),
    ];
    assert!(apply(&probe, edits, cx));
    // What can be folded is what can be folded in the same text opened anew.
    let candidates = |probe: &Probe, cx: &TestAppContext| {
        probe.read(cx, |editor| {
            let folds = editor.fold_candidates().iter();
            folds
                .map(|fold| fold.start_line..fold.end_line)
                .collect::<Vec<_>>()
        })
    };
    let found = candidates(&probe, cx);
    assert_eq!(found, [0..4, 5..8, 9..12]);
    let opened_anew = open("typescript", &probe.text(cx), cx);
    assert_eq!(found, candidates(&opened_anew, cx));

    let position = gpui_kit::component::input::Position::new(6, 0);
    let unfolded = probe.edit(cx, |editor, _, cx| editor.unfold_at(position, cx));
    assert!(
        unfolded,
        "the function between the edits is folded, a line lower"
    );
}

#[gpui_kit::test]
async fn ed3_ed7_edits_that_cannot_be_made_change_nothing(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    probe.changes(cx);
    let price = nth(SOURCE, "цена", 0);
    let rocket = nth(SOURCE, "🚀", 0);
    let good = || (nth(SOURCE, "log", 0), "print".to_owned());
    let end = SOURCE.len();
    let range = |start, end| vec![Range { start, end }];
    let with_price = |range: Range<usize>| vec![price.clone(), range];
    for (what, ranges) in [
        ("overlap", with_price(price.start + 2..price.end + 1)),
        ("one range twice", with_price(price.clone())),
        (
            "one inside another",
            with_price(price.start + 2..price.start + 4),
        ),
        (
            "an insertion inside a replacement",
            with_price(price.start + 2..price.start + 2),
        ),
        ("the end before the start", range(5, 2)),
        ("behind the end", range(end, end + 1)),
        ("far behind the end", range(end + 10, end + 11)),
        (
            "the start inside a letter",
            range(price.start + 1, price.end),
        ),
        ("the end inside a letter", range(price.start, price.end - 1)),
        ("inside an emoji", range(rocket.start + 1, rocket.start + 1)),
    ] {
        let mut edits: Edits = vec![good()];
        edits.extend(ranges.into_iter().map(|range| (range, "x".to_owned())));
        assert!(!apply(&probe, edits, cx), "{what}");
        assert_eq!(probe.text(cx), SOURCE, "{what}");
        assert_eq!(probe.changes(cx), 0, "{what}");
    }
    probe.press("cmd-z", cx);
    assert_eq!(probe.text(cx), SOURCE, "there is nothing to undo");

    // Ranges that touch do not overlap.
    let (left, right) = (price.start..price.start + 4, price.start + 4..price.end);
    let edits = vec![(right, "R".to_owned()), (left, "L".to_owned()), good()];
    assert!(apply(&probe, edits, cx));
    assert_eq!(
        probe.text(cx),
        SOURCE.replacen("цена", "LR", 1).replace("log", "print")
    );
}

#[gpui_kit::test]
async fn ed3_edits_that_change_nothing_are_not_a_change(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    probe.changes(cx);
    let price = nth(SOURCE, "цена", 0);
    assert!(apply(&probe, Vec::new(), cx));
    let same = vec![(price.clone(), "цена".to_owned()), (0..0, String::new())];
    assert!(apply(&probe, same.clone(), cx));
    assert_eq!(probe.changes(cx), 0);
    probe.press("cmd-z", cx);
    assert_eq!((probe.text(cx).as_str(), probe.changes(cx)), (SOURCE, 0));

    let mut edits = same;
    edits.push((nth(SOURCE, "log", 0), "print".to_owned()));
    assert!(apply(&probe, edits, cx));
    assert_eq!(probe.changes(cx), 1);
}

#[gpui_kit::test]
async fn ed3_typing_before_and_after_the_edits_is_undone_apart_from_them(cx: &mut TestAppContext) {
    let probe = open("typescript", "", cx);
    probe.type_text("да", cx);
    assert!(apply(
        &probe,
        vec![(0..0, "🎉".to_owned()), (4..4, "!".to_owned())],
        cx
    ));
    assert_eq!(probe.text(cx), "🎉да!");
    probe.type_text("нет", cx);
    assert_eq!(
        probe.text(cx),
        "🎉данет!",
        "the cursor stayed before the inserted text"
    );

    let mut steps = Vec::new();
    for _ in 0..3 {
        probe.press("cmd-z", cx);
        steps.push(probe.text(cx));
    }
    assert_eq!(steps, ["🎉да!", "да", ""]);

    // One edit is a step too, though a single insertion looks like typing.
    let probe = open("typescript", "", cx);
    probe.type_text("да", cx);
    assert!(apply(&probe, vec![(4..4, "!".to_owned())], cx));
    probe.press("cmd-z", cx);
    assert_eq!(probe.text(cx), "да");
}

#[gpui_kit::test]
async fn ed6_a_read_only_editor_takes_edits_from_code(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    let applied = probe.edit(cx, |editor, window, cx| {
        // Until the next frame: the element of the editor sets it too.
        editor.set_readonly(true, cx);
        editor.apply_edits(renaming(), window, cx)
    });
    assert!(applied);
    assert_eq!(probe.text(cx), RENAMED);
}

#[gpui_kit::test]
async fn ed7_text_that_an_input_method_composes_is_not_edited(cx: &mut TestAppContext) {
    let probe = open("typescript", "x👋", cx);
    let end = "x👋".len();
    probe.edit(cx, |editor, window, cx| {
        editor.set_selected_range(end..end, cx);
        editor.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
    });
    assert!(!apply(&probe, vec![(0..1, "y".to_owned())], cx));
    assert_eq!(probe.text(cx), "x👋に");

    probe.edit(cx, |editor, window, cx| {
        editor.replace_text_in_range(None, "日本", window, cx)
    });
    assert!(apply(&probe, vec![(0..1, "y".to_owned())], cx));
    assert_eq!(probe.text(cx), "y👋日本");
    probe.press("cmd-z", cx);
    assert_eq!(probe.text(cx), "x👋日本");
}

/// A batch of edits that adds lines to a document with folded regions. The folds were projected again
/// after every edit of the batch: the work grew with the number of folds times the number of edits, 4.5 s
/// against 0.14 s without folds (docs/plans/stage-2/report-step-13-fixes-3.md).
///
/// The batch is compared with the same edits made one by one, each of which projects the folds, as the
/// batch did then: taken in rounds, one right after the other, the fastest of each. A busy machine slows
/// both alike; the time of the batch with folds against the batch without them was not a measure there,
/// one of them may be ten times the other (docs/plans/stage-2a/report-step-1-flaky-tests.md).
#[gpui_kit::test]
async fn ed4_ed6_a_batch_of_edits_projects_the_folds_once(cx: &mut TestAppContext) {
    let block = "function f() {\n  a();\n  b();\n}\n";
    let source = block.repeat(1_000);
    // A line more in every function.
    let edits: Edits = source
        .match_indices("a();")
        .map(|(at, _)| (at..at + 4, "a();\n  c();".to_owned()))
        .collect();
    let time = |one_by_one: bool, cx: &mut TestAppContext| {
        let probe = open("typescript", &source, cx);
        probe.edit(cx, |editor, _, cx| editor.fold_all(cx));
        let folded = probe.read(cx, |editor| editor.display_map().folded_ranges().len());
        assert_eq!(folded, 1_000);
        let began = std::time::Instant::now();
        let applied = probe.edit(cx, |editor, window, cx| match one_by_one {
            // From the end: the places before an edit stay where they are.
            true => edits
                .iter()
                .rev()
                .all(|edit| editor.apply_edits(vec![edit.clone()], window, cx)),
            false => editor.apply_edits(edits.clone(), window, cx),
        });
        let time = began.elapsed();
        assert!(applied);
        assert_eq!(probe.text(cx), source.replace("a();", "a();\n  c();"));
        time
    };
    let rounds: Vec<_> = (0..3).map(|_| (time(false, cx), time(true, cx))).collect();
    let batch = rounds.iter().map(|&(batch, _)| batch).min().unwrap();
    let one_by_one = rounds
        .iter()
        .map(|&(_, one_by_one)| one_by_one)
        .min()
        .unwrap();
    assert!(
        batch * 4 < one_by_one,
        "the batch took {batch:?}, the edits one by one {one_by_one:?}: the fastest of {rounds:?}"
    );
}

/// The rows of every line after a batch of edits are the ones of the same text opened anew, wrapped and
/// not: edits on neighbouring lines, which are wrapped again together, and far apart, which are not; lines
/// that come and go, that grow past the width and shrink.
#[gpui_kit::test]
async fn ed3_ed6_the_rows_after_a_batch_of_edits_are_those_of_its_text(cx: &mut TestAppContext) {
    let long = "🚀 широкая строка ".repeat(12);
    let source: String = (0..60)
        .map(|n| match n % 7 {
            3 => format!("let long{n} = \"{long}\";\n"),
            _ => format!("let v{n} = {n};\n"),
        })
        .collect();
    let line = |n: usize| {
        let start: usize = source.split_inclusive('\n').take(n).map(str::len).sum();
        let end = start + source[start..].find('\n').unwrap();
        start..end
    };
    let mut edits: Edits = (1..6)
        .map(|n| {
            (
                line(n).start + 4..line(n).start + 5,
                "переименовано".to_owned(),
            )
        })
        .collect();
    let tenth = line(10);
    edits.push((tenth.end..tenth.end, format!(" // {long}")));
    edits.push((line(17), "let short = 17;".to_owned()));
    let twentieth = line(20).end;
    edits.push((
        twentieth..twentieth,
        "\nlet added = 1;\nlet another = 2;".to_owned(),
    ));
    let thirtieth = line(30).end;
    edits.push((thirtieth..thirtieth + 1, " ".to_owned()));
    edits.push((line(40).start..line(42).end + 1, String::new()));
    edits.push((line(55).start + 4..line(55).start + 7, "далеко".to_owned()));
    let rows = |probe: &Probe, cx: &TestAppContext| {
        probe.read(cx, |editor| {
            let map = editor.display_map();
            let lines = map.buffer_line_count();
            let rows: Vec<_> = (0..lines)
                .map(|line| map.visible_wrap_row_count_for_buffer_line(line))
                .collect();
            (map.text().to_string(), map.display_row_count(), rows)
        })
    };
    for wrap in [false, true] {
        let wrapped = |probe: &Probe, cx: &mut TestAppContext| {
            probe.edit(cx, |editor, window, cx| {
                editor.set_soft_wrap(wrap, window, cx)
            });
            probe.draw(cx);
        };
        let probe = open("typescript", &source, cx);
        wrapped(&probe, cx);
        assert!(apply(&probe, edits.clone(), cx));
        let text = probe.text(cx);
        let anew = open("typescript", &text, cx);
        wrapped(&anew, cx);
        let (after, expected) = (rows(&probe, cx), rows(&anew, cx));
        assert_eq!(after.0, text, "wrap {wrap}: the text of the rows");
        if wrap {
            assert!(expected.1 > expected.2.len(), "some lines are wrapped");
        }
        assert_eq!(after, expected, "wrap {wrap}");
    }
}

//! Typing does not wait for a parser: the text is parsed in the background, meanwhile the colours move with
//! the text they belong to.

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Mutex};

use gpui_kit::{
    HighlightStyle, TestAppContext,
    base::input::HighlightStyleResolver,
    component::{
        highlighter::{SyntaxHighlighter, read_syntax_highlighter},
        input::Rope,
    },
    hsla,
};

use crate::harness::{Probe, nth, open};

/// Larger than this is parsed in the background from the first time on.
const LARGE: usize = 256 * 1024;

const SOURCE: &str = "\
// сосед сверху 🚀
import { log } from \"./журнал\";

export function total(цена: number, count = 2): string {
  const sum = цена * count + 1; // сумма
  return `итого ${sum} 👩‍👩‍👧`;
}

/* блок
   из двух строк */
const pattern = /[a-z]+/u;
class Товар extends Base {
  name = \"сыр\";
}
// сосед снизу 🚀
";

/// Every name of the highlighter has a colour of its own.
#[derive(Default)]
struct Names(Mutex<Vec<String>>);

const MANY: f32 = 1000.;

impl HighlightStyleResolver for Names {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let mut names = self.0.lock().expect("nothing panics");
        let known = names.iter().position(|known| known == name);
        let index = known.unwrap_or_else(|| {
            names.push(name.to_owned());
            names.len() - 1
        });
        Some(HighlightStyle {
            color: Some(hsla((index + 1) as f32 / MANY, 1., 0.5, 1.)),
            ..Default::default()
        })
    }
}

/// The name behind the colour of every character, empty if it has none.
type Colours = Vec<(char, String)>;

fn colours_of(highlighter: &SyntaxHighlighter) -> Colours {
    let text = highlighter.text().to_string();
    let names = Names::default();
    let styles = highlighter.styles(&(0..text.len()), &names);
    let names = names.0.into_inner().expect("nothing panics");
    // The runs are in order and cover the text.
    let mut runs = styles.iter().peekable();
    let mut name_at = |offset: usize| {
        while runs.next_if(|(range, _)| range.end <= offset).is_some() {}
        let run = runs.peek().filter(|(range, _)| range.contains(&offset));
        let colour = run.and_then(|(_, style)| style.color);
        let index = colour.map(|colour| (colour.h * MANY).round() as usize);
        index.map_or(String::new(), |index| names[index - 1].clone())
    };
    let characters = text.char_indices();
    characters.map(|(at, it)| (it, name_at(at))).collect()
}

fn colours(probe: &Probe, cx: &TestAppContext) -> Colours {
    let colours = probe.read(cx, |editor| read_syntax_highlighter(editor, colours_of));
    colours.expect("the language has a parser")
}

/// What a parse from scratch gives.
fn colours_from_scratch(language: &str, text: &str) -> Colours {
    let mut highlighter = SyntaxHighlighter::new(language);
    assert!(highlighter.update(None, &Rope::from(text), None));
    colours_of(&highlighter)
}

fn name_of(colours: &Colours, word: &str) -> String {
    let text: String = colours.iter().map(|(it, _)| it).collect();
    let at = text
        .find(word)
        .unwrap_or_else(|| panic!("no {word} in {text}"));
    let index = text[..at].chars().count();
    colours[index].1.clone()
}

/// Whether the tree is behind the text.
fn waits(probe: &Probe, cx: &TestAppContext) -> bool {
    let waits = probe.read(cx, |editor| {
        read_syntax_highlighter(editor, |highlighter| {
            assert_eq!(*highlighter.text(), *editor.text());
            let tree = highlighter.tree();
            tree.is_none_or(|tree| tree.root_node().has_changes())
        })
    });
    waits.expect("the language has a parser")
}

/// Replaces a range, without the brackets the editor would close.
fn replace(probe: &Probe, range: Range<usize>, text: &str, cx: &mut TestAppContext) {
    let edits = vec![(range, text.to_owned())];
    let applied = probe.edit(cx, |editor, window, cx| {
        editor.apply_edits(edits, window, cx)
    });
    assert!(applied);
}

/// The last character boundary in the first half.
fn half(text: &str) -> usize {
    let half = (0..=text.len() / 2)
        .rev()
        .find(|&at| text.is_char_boundary(at));
    half.expect("0 is a boundary")
}

/// The edit and the words that touch it, in characters of the text before: the edit may colour them anew
/// before anything is parsed.
fn touched(before: &Colours, edit: Range<usize>) -> Range<usize> {
    let same =
        |one: usize, other: usize| !before[one].1.is_empty() && before[one].1 == before[other].1;
    let mut start = edit.start;
    if start > 0 {
        start -= 1;
        while start > 0 && same(start - 1, start) {
            start -= 1;
        }
    }
    let mut end = edit.end;
    if end < before.len() {
        end += 1;
        while end < before.len() && same(end - 1, end) {
            end += 1;
        }
    }
    start..end
}

/// Makes the edit and compares the colours before anything is parsed with the ones before the edit. Both are
/// in characters.
fn check_edit(probe: &Probe, edit: Range<usize>, typed: &str, cx: &mut TestAppContext) {
    let text = probe.text(cx);
    let offset = |index: usize| {
        let mut offsets = text.char_indices().map(|(at, _)| at);
        offsets.nth(index).unwrap_or(text.len())
    };
    let before = colours(probe, cx);
    replace(probe, offset(edit.start)..offset(edit.end), typed, cx);
    assert!(waits(probe, cx), "typing parsed the text: {typed:?}");

    let after = colours(probe, cx);
    let grown = typed.chars().count();
    let expected = before.len() - edit.len() + grown;
    assert_eq!(after.len(), expected, "only {typed:?} is inserted");
    let touched = touched(&before, edit.clone());
    for (index, colour) in before.iter().enumerate() {
        if touched.contains(&index) {
            continue;
        }
        let is_behind = index >= edit.end;
        let moved = if is_behind {
            index + grown - edit.len()
        } else {
            index
        };
        assert_eq!(after[moved], *colour, "{index} after {typed:?} at {edit:?}");
    }
}

#[gpui_kit::test]
async fn ed1_colours_do_not_move_to_other_text_before_the_text_is_parsed(cx: &mut TestAppContext) {
    let at = |word: &str, n: usize| {
        let range = nth(SOURCE, word, n);
        let start = SOURCE[..range.start].chars().count();
        start..start + word.chars().count()
    };
    let before = |word: &str| at(word, 0).start..at(word, 0).start;
    let inside = |word: &str| at(word, 0).start + 1..at(word, 0).start + 1;
    let after = |word: &str| at(word, 0).end..at(word, 0).end;
    for (edit, typed) in [
        // At the edges of a word and inside of it.
        (before("total"), "x"),
        (inside("total"), "я"),
        (after("total"), "🚀"),
        (after("const"), "ant"),
        (before("return"), "x"),
        // In a string, a template, a comment, a regular expression and behind them.
        (inside("журнал"), "é"),
        (after("\"./журнал\""), ";"),
        (after("итого"), "👩‍👩‍👧"),
        (after("${sum}"), "!"),
        (after("// сумма"), " цен"),
        (after("из двух строк"), "\nи ещё"),
        (after("*/"), "x"),
        (inside("[a-z]+"), "0-9"),
        // What opens a string or a comment changes everything behind it, when it is parsed.
        (before("const sum"), "/*"),
        (before("const sum"), "\""),
        (after("{"), "`"),
        // White space and lines.
        (after("цена * count"), " "),
        (after("count = 2"), "\n"),
        (0..0, "\n\n"),
        (SOURCE.chars().count()..SOURCE.chars().count(), "конец"),
        (before("export"), "// a\nconst сыр = \"🧀\";\n\n"),
        // Deletions and replacements.
        (at("function", 0), ""),
        (at("=", 0), ""),
        (at("class Товар extends Base {\n", 0), ""),
        (at("цена * count", 0), "f(🚀)"),
        (0..at("import", 0).end, "x"),
    ] {
        let probe = open("typescript", SOURCE, cx);
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("typescript", SOURCE)
        );
        check_edit(&probe, edit, typed, cx);
        cx.run_until_parked();
        assert!(!waits(&probe, cx));
        let text = probe.text(cx);
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("typescript", &text)
        );
    }
}

/// The same numbers in every run: xorshift.
fn random() -> impl FnMut(usize) -> usize {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    move |below| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    }
}

#[gpui_kit::test]
async fn ed1_ed7_colours_stay_on_their_text_whatever_is_edited(cx: &mut TestAppContext) {
    let mut random = random();
    let probe = open("typescript", SOURCE, cx);
    for _ in 0..120 {
        let characters = probe.text(cx).chars().count();
        let start = random(characters + 1);
        let end = (start + [0, 0, 0, 1, 7][random(5)]).min(characters);
        let parts = [
            "я",
            "🚀",
            "a",
            "\n",
            "👩‍👩‍👧",
            "é",
            " ",
            "\"",
            "{",
            "}",
            "//",
            "*/",
            "`",
        ];
        let typed: String = (0..random(4)).map(|_| parts[random(parts.len())]).collect();
        if start == end && typed.is_empty() {
            continue;
        }
        check_edit(&probe, start..end, &typed, cx);
        cx.run_until_parked();
        let text = probe.text(cx);
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("typescript", &text)
        );
    }
}

/// Nobody waits for the parser to type the next character. Whatever is ready meanwhile, the lines around
/// keep their colours, and in the end they are right.
#[gpui_kit::test(iterations = 5)]
async fn ed1_typing_goes_on_while_the_text_is_parsed(cx: &mut TestAppContext) {
    for pace in 0..8 {
        let probe = open("typescript", SOURCE, cx);
        let line = nth(SOURCE, "\nexport", 0).start;
        replace(&probe, line..line, "\n\n", cx);
        probe.settle(cx);
        let between = line + 1;
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(between..between, cx);
        });
        let around = |colours: Colours| {
            let lines: Vec<_> = colours.split(|(it, _)| *it == '\n').collect();
            let comments = [lines[0], lines[lines.len() - 2]];
            comments.map(<[_]>::to_vec)
        };
        let expected = around(colours(&probe, cx));
        for (index, typed) in "const итог = total(12, \"🚀\"); // всё".chars().enumerate()
        {
            probe.type_text(&typed.to_string(), cx);
            for _ in 0..(index * pace) % 5 {
                cx.executor().tick();
            }
            assert_eq!(
                around(colours(&probe, cx)),
                expected,
                "{typed}, pace {pace}"
            );
        }
        cx.run_until_parked();
        let text = probe.text(cx);
        assert!(
            text.contains("\nconst итог = total(12, \"🚀\"); // всё\n"),
            "{text}"
        );
        assert!(!waits(&probe, cx));
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("typescript", &text)
        );
    }
}

/// Somebody who types faster than the text is parsed sees the colours of what was typed before: no parse is
/// in vain.
#[gpui_kit::test(iterations = 5)]
async fn ed1_the_colours_follow_somebody_who_never_stops_typing(cx: &mut TestAppContext) {
    let probe = open("typescript", "\n", cx);
    for typed in "const total = 1; // сумма всех цен за эту неделю и за ту".chars()
    {
        let end = probe.text(cx).len() - 1;
        replace(&probe, end..end, &typed.to_string(), cx);
        // Not enough for the parse to end before the next character comes.
        cx.executor().tick();
        assert!(waits(&probe, cx));
    }
    let colours = colours(&probe, cx);
    assert_eq!(name_of(&colours, "const"), "keyword");
    assert_eq!(name_of(&colours, "сумма"), "comment");
}

/// What is typed is parsed at once, not after a pause: it is shown in its colours with the next frame or the
/// one after that. Also in a large text.
#[gpui_kit::test]
async fn ed1_the_text_is_parsed_without_a_pause(cx: &mut TestAppContext) {
    for lines in [1, 100, 2 * LARGE / SOURCE.len()] {
        let source = SOURCE.repeat(lines);
        let probe = open("typescript", &source, cx);
        let middle = source[..half(&source)].rfind("\nexport").unwrap() + 1;
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(middle..middle, cx)
        });
        probe.type_text("const сыр = 1;", cx);
        assert!(waits(&probe, cx));
        // The clock stands still.
        cx.run_until_parked();
        assert!(!waits(&probe, cx), "{lines}");
        let text = probe.text(cx);
        let expected = colours_from_scratch("typescript", &text);
        assert_eq!(colours(&probe, cx), expected, "{lines}");
    }
}

/// A text takes no colours from the one it replaces, however long its parse takes.
#[gpui_kit::test]
async fn ed1_a_new_text_has_no_colours_of_the_old_one(cx: &mut TestAppContext) {
    let comments = "// комментарий\n".repeat(2 * LARGE / 20);
    let code = "const сыр = 1;\n".repeat(2 * LARGE / 15);
    let probe = open("typescript", &comments, cx);
    probe.edit(cx, |editor, window, cx| {
        editor.set_value(code.clone(), window, cx);
    });
    probe.draw(cx);
    let names: Vec<_> = colours(&probe, cx)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert!(names.iter().all(String::is_empty), "{:?}", names[0]);
    cx.run_until_parked();
    assert_eq!(name_of(&colours(&probe, cx), "const"), "keyword");

    // A small one is shown with its colours at once; the parse that still ran does not come back.
    probe.edit(cx, |editor, window, cx| {
        editor.set_value(comments.clone(), window, cx);
    });
    cx.executor().tick();
    probe.edit(cx, |editor, window, cx| {
        editor.set_value("const сыр = 1;", window, cx);
    });
    probe.draw(cx);
    let expected = colours_from_scratch("typescript", "const сыр = 1;");
    assert_eq!(colours(&probe, cx), expected);
    probe.settle(cx);
    assert_eq!(colours(&probe, cx), expected);
}

/// The first parse of a large text may take a while, its result is moved by what was typed meanwhile.
#[gpui_kit::test]
async fn ed1_a_large_text_is_edited_before_it_is_parsed_for_the_first_time(
    cx: &mut TestAppContext,
) {
    let source = SOURCE.repeat(2 * LARGE / SOURCE.len());
    let probe = open("typescript", "", cx);
    probe.edit(cx, |editor, window, cx| {
        editor.set_value(source.clone(), window, cx);
    });
    probe.draw(cx);
    for typed in ["// первая 🚀\n", "const сыр = 1;\n"] {
        replace(&probe, 0..0, typed, cx);
        cx.executor().tick();
    }
    // Most of it goes, what is left is small and has not been parsed either.
    let text = probe.text(cx);
    let left = text[..text.len() / 4].rfind('\n').expect("there are lines") + 1;
    replace(&probe, left..text.len() - 1, "", cx);
    assert!(probe.text(cx).len() < LARGE);
    probe.settle(cx);
    let text = probe.text(cx);
    assert_eq!(
        colours(&probe, cx),
        colours_from_scratch("typescript", &text)
    );
}

/// A frame costs, too: it is only drawn again when the colours may be others than in the frame that showed
/// the character.
#[gpui_kit::test]
async fn ed1_a_parse_that_changes_no_colours_draws_no_frame(cx: &mut TestAppContext) {
    let notified = Rc::new(RefCell::new(0));
    for (at, typed, expected) in [
        // In a name, a comment, a string: the node has grown, its colour is the same.
        (nth(SOURCE, "count", 0).end, "er", 0),
        (nth(SOURCE, "сумма", 0).end, " цен", 0),
        (nth(SOURCE, "журнал", 0).end, "ы", 0),
        // A number where nothing was.
        (nth(SOURCE, "const sum", 0).start, "1;", 1),
    ] {
        let probe = open("typescript", SOURCE, cx);
        probe.edit(cx, |editor, _, cx| editor.set_selected_range(at..at, cx));
        probe.type_text(typed, cx);
        let observed = notified.clone();
        let subscription =
            cx.update(|cx| cx.observe(&probe.editor, move |_, _| *observed.borrow_mut() += 1));
        // The caret does not blink: the clock stands still.
        cx.run_until_parked();
        assert_eq!(notified.take(), expected, "{typed:?}");
        drop(subscription);
    }
}

#[gpui_kit::test]
async fn ed1_embedded_languages_follow_the_text(cx: &mut TestAppContext) {
    const PAGE: &str = "<p>привет 🚀</p>\n<script>\n  log(\"цена\");\n</script>\n";
    for copies in [1, 2 * LARGE / PAGE.len()] {
        let page = PAGE.repeat(copies);
        let probe = open("html", &page, cx);
        assert_eq!(name_of(&colours(&probe, cx), "\"цена"), "string");
        // Above it and inside of it, before anything is parsed.
        replace(&probe, 3..3, "и ещё раз 🎉 ", cx);
        let script = nth(&probe.text(cx), "log", 0);
        replace(&probe, script.start..script.start, "a+", cx);
        assert_eq!(name_of(&colours(&probe, cx), "\"цена"), "string");
        assert_eq!(
            name_of(&colours(&probe, cx), "(\"цена"),
            "punctuation.bracket"
        );

        let script = nth(&probe.text(cx), "a+", 0);
        replace(&probe, script, "const x = 1; ", cx);
        cx.run_until_parked();
        if copies > 1 {
            // Looking for them takes a while, so in a large text there is a pause before that.
            assert_ne!(name_of(&colours(&probe, cx), "const x"), "keyword");
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(150));
            cx.run_until_parked();
        }
        assert_eq!(name_of(&colours(&probe, cx), "const x"), "keyword");
        let text = probe.text(cx);
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("html", &text),
            "{copies}"
        );
    }
}

/// Typing a quote asks where it is. The answer is in the tree there is: the text is not parsed for it, so
/// its size does not matter.
#[gpui_kit::test]
async fn ed2_quotes_are_closed_in_code_and_not_in_comments_of_a_text_of_any_size(
    cx: &mut TestAppContext,
) {
    for copies in [1, 16 * LARGE / SOURCE.len()] {
        let source = SOURCE.repeat(copies);
        let probe = open("typescript", &source, cx);
        let type_at = |at: usize, cx: &mut TestAppContext| {
            probe.edit(cx, |editor, _, cx| editor.set_selected_range(at..at, cx));
            probe.type_text("'", cx);
            let text = probe.text(cx);
            probe.press("cmd-z", cx);
            probe.settle(cx);
            text
        };
        // A quote is closed before white space, not behind a letter.
        let middle = copies / 2;
        let comment = nth(&source, "// сумма", middle).start + 2;
        let text = type_at(comment, cx);
        assert_eq!(text.len(), source.len() + 1, "in a comment, {copies}");
        let code = nth(&source, "/u;", middle).end;
        let text = type_at(code, cx);
        assert_eq!(text.len(), source.len() + 2, "in code, {copies}");
    }
}

/// It is gone while its text is parsed, or it got another language.
#[gpui_kit::test(iterations = 5)]
async fn ed1_a_parse_outlives_its_editor(cx: &mut TestAppContext) {
    for ticks in 0..6 {
        let probe = open("typescript", SOURCE, cx);
        probe.type_text("const сыр = 1;", cx);
        for _ in 0..ticks {
            cx.executor().tick();
        }
        probe.edit(cx, |editor, _, cx| editor.set_highlighter("javascript", cx));
        probe.type_text("\n", cx);
        probe.settle(cx);
        let text = probe.text(cx);
        assert_eq!(
            colours(&probe, cx),
            colours_from_scratch("javascript", &text)
        );

        probe.type_text("const сыр = 1;", cx);
        for _ in 0..ticks {
            cx.executor().tick();
        }
        drop(probe);
        cx.run_until_parked();
    }
}

//! The code around a mark of the stripe at the right edge (E57, ED-111, docs/decisions/0177): the pointer over a mark whose
//! line is out of sight shows the lines around it under what the mark says, with their numbers and their colors. A mark
//! whose line is in sight needs none: the line is there. The stripe (`code_view::stripe`) asks for the piece.

use std::ops::Range;

use rune::{El, col, row, text};
use webcyclone_view_api::CodeKinds;

use super::{level, settings};
use crate::{
    editor::{Tab, code, code_view::place::cells, view::PAD_Y},
    window::State,
};

/// The key of the piece in the popup of the stripe.
pub const LENS: &str = "editor-lens";

/// How many lines before a mark and after it are shown, and how many at most.
const AROUND: usize = 3;
const MOST: usize = 12;
/// How many bytes of a line are read: more do not fit in the popup.
const READ: usize = 400;
/// How much of the color of the text lies over the ground of the lines of the mark, and the room after the numbers.
const SHARE: f32 = 0.08;
const GAP: f32 = 10.;

/// A line of the piece.
#[derive(Debug, PartialEq)]
struct Line {
    /// From zero.
    number: usize,
    text: String,
    kinds: CodeKinds,
    is_marked: bool,
}

/// The lines that are shown for a mark in a text of `lines` lines. A mark without lines is of ones that were taken out
/// before its first one.
fn around(mark: &Range<usize>, lines: usize) -> Range<usize> {
    let from = mark.start.min(lines).saturating_sub(AROUND);
    let to = mark.end.max(mark.start) + AROUND;
    from..to.min(lines).min(from + MOST)
}

/// The piece of a text around a mark, with the colors of `language`.
fn piece(tab: &Tab, mark: &Range<usize>, language: &str) -> Vec<Line> {
    let shown = around(mark, tab.lines);
    let tab_size = tab.indentation.size.max(1) as usize;
    let texts = tab.snapshot[tab.start_of(shown.start)..].split('\n');
    let texts = texts.take(shown.len()).map(|line| {
        let line = line.trim_end();
        cells(&line[..line.floor_char_boundary(READ)], tab_size)
    });
    let texts: Vec<String> = texts.collect();
    // Of the whole piece: a comment goes on in the next line.
    let kinds = code::kinds_of(language, &texts.join("\n"));
    let mut next = 0;
    let lines = shown.zip(texts).map(|(number, text)| {
        let of = next..next + text.len();
        next = of.end + 1;
        let kinds = kinds.iter().filter(|(at, _)| of.contains(&at.start));
        let kinds =
            kinds.map(|(at, kind)| (at.start - of.start..at.end.min(of.end) - of.start, *kind));
        Line {
            number,
            kinds: kinds.collect(),
            text,
            is_marked: mark.contains(&number),
        }
    });
    lines.collect()
}

/// Whether the whole line is in the viewport of its text.
fn is_in_sight(s: &State, tab: &Tab, line: usize) -> bool {
    let height = s.code_font.style().line_px();
    let line = line.min(tab.lines.saturating_sub(1));
    let top = PAD_Y + tab.rows().of(line) as f32 * height;
    let from = tab.scroll.get()[1];
    from <= top && top + height <= from + s.editor.height.points_of(tab.id)
}

/// The piece for the lines of a mark; `None`: they are in sight, or the person does not want it.
pub(in crate::editor) fn lens(s: &State, tab: &Tab, mark: &Range<usize>) -> Option<El> {
    if !settings::is_on(&s.editor, settings::CODE_LENS) || is_in_sight(s, tab, mark.start) {
        return None;
    }
    let language = match level::has_colors(&s.editor, &tab.name) {
        true => tab.language.as_str(),
        false => "",
    };
    let lines = piece(tab, mark, language);
    let (look, style) = (&s.look, s.code_font.style());
    let last = lines.last().map_or(0, |line| line.number) + 1;
    let numbers = rune::text::advance(&last.to_string(), style);
    let ground = look.popup().mix(look.text(), SHARE);
    let lines = lines.into_iter().map(|line| {
        let number = text((line.number + 1).to_string());
        let number = number.font(style).color(look.muted());
        let words = code::line(line.text, &line.kinds, look).font(style);
        let shown = row()
            .w_full()
            .h(style.line_px())
            .gap(GAP)
            .child(row().w(numbers).justify_end().child(number))
            .child(words.truncate().shrink());
        match line.is_marked {
            true => shown.fill(ground),
            false => shown,
        }
    });
    Some(col().key(LENS).children(lines))
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::{
        editor::{
            changes_view::mark_at_the_edge,
            code_view::stripe::{SAID, STRIPE},
            kinds::level::{Level, set},
            tests::{open, window},
        },
        testing::{TestProject, element_text, rect, settle},
    };

    /// The lines of the notes: one in sight at first, one far below.
    const NEAR: usize = 2;
    const FAR: usize = 90;

    #[test]
    fn e57_ed111_the_lines_around_a_mark() {
        assert_eq!(around(&(50..51), 120), 47..54);
        assert_eq!(around(&(0..1), 120), 0..4, "from the first line");
        assert_eq!(around(&(119..120), 120), 116..120, "to the last one");
        assert_eq!(around(&(10..60), 120), 7..19, "not the whole change");
        assert_eq!(around(&(50..50), 120), 47..53, "lines that are gone");
        assert_eq!(around(&(120..120), 120), 117..120, "gone at the end");
    }

    fn started(settings: &str) -> (TestProject, Runtime<State>) {
        let lines = (0..120).map(|line| match line {
            NEAR | FAR => "// TODO: later\n".to_owned(),
            line => format!("line{line};\n"),
        });
        let text: String = lines.collect();
        let settings = format!("[editor]\nhighlight-usages = false\n{settings}");
        let project = TestProject::new().file("a.ts", &text).settings(&settings);
        let mut rt = window(&project);
        open(&mut rt, "a.ts");
        settle(&mut rt, 3);
        (project, rt)
    }

    /// Puts the pointer over the mark of a line; whether the popup is there, and the text of the piece in it.
    fn over(rt: &mut Runtime<State>, line: usize) -> (bool, Option<String>) {
        let [x, y, _, edge] = rect(rt, STRIPE);
        let height = rt.state.code_font.style().line_px();
        let rows = rt.state.editor.front().unwrap().rows().count();
        let content = 2. * PAD_Y + rows as f32 * height;
        let (top, mark) = mark_at_the_edge(&(line..line + 1), height, content, edge, 4.);
        rt.pointer_move(x + 3., y + top + mark / 2.);
        // The popup before it goes out.
        settle(rt, 30);
        (rt.find(SAID).is_some(), element_text(rt, LENS))
    }

    #[test]
    fn e57_ed111_a_mark_out_of_sight_shows_the_code_around_it() {
        let (_project, mut rt) = started("");
        assert_eq!(over(&mut rt, NEAR), (true, None), "its line is in sight");
        let (_, shown) = over(&mut rt, FAR);
        let shown = shown.expect("the code");
        for there in ["line87;", "line89;", "// TODO: later", "line93;", "\"91\""] {
            assert!(shown.contains(there), "{there} in {shown}");
        }
        for not_there in ["line86;", "line94;"] {
            assert!(!shown.contains(not_there), "{not_there} in {shown}");
        }
        // Scrolled there, the other one is out of sight.
        let front = rt.state.editor.front().unwrap().id;
        let key = crate::editor::view::scroll_key(front);
        rt.update(move |_, tx| tx.scroll_to_instant(key, 0., 1e6));
        settle(&mut rt, 3);
        assert_eq!(over(&mut rt, FAR), (true, None));
        let (_, shown) = over(&mut rt, NEAR);
        assert!(shown.is_some_and(|shown| shown.contains("line5;")));
    }

    #[test]
    fn e57_ed111_the_person_may_not_want_the_code() {
        let (_project, mut rt) = started("code-lens = false\n");
        assert_eq!(over(&mut rt, FAR), (true, None));
    }

    /// The colors are the ones of the text: a comment that goes on is one in each of its lines, and a file whose level is
    /// None has none.
    #[test]
    fn e57_ed111_the_code_has_the_colors_of_the_text() {
        let project = TestProject::new().file("a.ts", "/* one\n\ttwo */\nlet a;\n");
        let mut rt = window(&project);
        open(&mut rt, "a.ts");
        let tab = rt.state.editor.front().unwrap();
        let lines = piece(tab, &(1..2), &tab.language);
        let shown: Vec<_> = lines
            .iter()
            .map(|line| (line.number, &*line.text))
            .collect();
        assert_eq!(
            shown,
            [(0, "/* one"), (1, "    two */"), (2, "let a;"), (3, "")]
        );
        let marked: Vec<bool> = lines.iter().map(|line| line.is_marked).collect();
        assert_eq!(marked, [false, true, false, false]);
        let kind = |line: &Line, at: usize| {
            let mut kinds = line.kinds.iter();
            kinds
                .find(|(of, _)| of.contains(&at))
                .map(|(_, kind)| *kind)
        };
        let comment = kind(&lines[0], 0);
        assert!(comment.is_some());
        assert_eq!(kind(&lines[1], 5), comment);
        assert_ne!(kind(&lines[2], 0), comment);
        assert!(level::has_colors(&rt.state.editor, "a.ts"));
        set(&mut rt.state.editor, Level::None);
        assert!(!level::has_colors(&rt.state.editor, "a.ts"));
    }
}

//! The highlighter of a language of a plugin on answers made by hand: what it shows before and after an answer.

use std::cell::Cell;

use gpui_kit::{Hsla, component::input::Point};

use super::*;

/// A session that answers nothing: the tests give the answers to the highlighter themselves.
struct Silent(Rc<Cell<usize>>);

impl GrammarSession for Silent {
    fn colour(&self, _: Vec<TextChange>, _: String) -> ColoursFuture {
        self.0.set(self.0.get() + 1);
        Box::pin(std::future::pending())
    }
}

fn highlighter() -> PluginHighlighter {
    PluginHighlighter::new("plugin-data".into(), Box::new(Silent(Rc::default())))
}

/// A theme of two names; the others have no colour.
struct Theme(f32);

impl HighlightStyleResolver for Theme {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let hue = match name {
            "keyword" => 0.1,
            "number" => 0.2,
            _ => return None,
        };
        Some(HighlightStyle {
            color: Some(Hsla {
                h: hue,
                s: self.0,
                l: 0.5,
                a: 1.,
            }),
            ..HighlightStyle::default()
        })
    }
}

fn captures() -> Arc<[String]> {
    Arc::from(vec![
        "keyword".to_owned(),
        "number".to_owned(),
        "unknown".to_owned(),
    ])
}

/// The colours of `let x = 1;` coloured whole: `let` a keyword, `1` a number.
fn whole(text: &str) -> Colours {
    let at = |needle: &str| text.find(needle).unwrap();
    Colours {
        captures: captures(),
        regions: std::iter::once(0..text.len()).collect(),
        lists: vec![vec![0], vec![1]],
        runs: vec![(at("let"), at("let") + 3, 0), (at("1"), at("1") + 1, 1)],
        folds: None,
    }
}

fn insertion(text: &str, at: usize, inserted: &str) -> InputEdit {
    let rope = Rope::from(text);
    let start = rope.offset_to_point(at);
    let lines = inserted.matches('\n').count();
    let end = match inserted.rfind('\n') {
        Some(line) => Point::new(start.row + lines, inserted.len() - line - 1),
        None => Point::new(start.row, start.column + inserted.len()),
    };
    InputEdit {
        start_byte: at,
        old_end_byte: at,
        new_end_byte: at + inserted.len(),
        start_position: start,
        old_end_position: start,
        new_end_position: end,
    }
}

/// The colour of every byte of the text: `None` for none.
fn colours_of(highlighter: &PluginHighlighter, length: usize, theme: &Theme) -> Vec<Option<f32>> {
    let styles = highlighter.styles(&(0..length), theme);
    let mut at = 0;
    let mut colours = Vec::new();
    for (range, style) in styles {
        assert_eq!(range.start, at, "the styles cover the range in order");
        colours.extend(range.clone().map(|_| style.color.map(|color| color.h)));
        at = range.end;
    }
    assert_eq!(at, length);
    colours
}

fn start(highlighter: &PluginHighlighter, text: &str) {
    let mut colouring = highlighter.colouring.borrow_mut();
    colouring.edited(None, &Rope::from(text));
    let (edits, _) = colouring.request().expect("a request");
    assert!(edits.is_empty(), "a new text is sent whole");
    colouring.answered(Ok(whole(text)));
}

/// PL-11, UI-5: the names of the captures are coloured by the theme; one the theme does not know has none, and
/// another theme gives other colours.
#[test]
fn pl11_ui5_the_theme_colours_the_captures_and_an_unknown_one_has_none() {
    let highlighter = highlighter();
    let text = "let x = 1;";
    start(&highlighter, text);
    let light = colours_of(&highlighter, text.len(), &Theme(0.5));
    assert_eq!(&light[0..3], [Some(0.1); 3]);
    assert_eq!(light[3], None);
    assert_eq!(light[8], Some(0.2));
    let styles = highlighter.styles(&(0..3), &Theme(0.9));
    assert_eq!(
        styles[0].1.color.map(|color| color.s),
        Some(0.9),
        "another theme"
    );

    // A capture the theme does not know, alone and under a known one.
    highlighter.colouring.borrow_mut().out = Some(Vec::new());
    highlighter.colouring.borrow_mut().answered(Ok(Colours {
        captures: captures(),
        regions: std::iter::once(0..text.len()).collect(),
        lists: vec![vec![2], vec![1, 2]],
        runs: vec![(0, 3, 0), (8, 9, 1)],
        folds: None,
    }));
    let colours = colours_of(&highlighter, text.len(), &Theme(0.5));
    assert_eq!(&colours[0..3], [None; 3]);
    assert_eq!(
        colours[8],
        Some(0.2),
        "the unknown one over the number takes nothing away"
    );

    // Two known ones: the later one wins.
    highlighter.colouring.borrow_mut().out = Some(Vec::new());
    highlighter.colouring.borrow_mut().answered(Ok(Colours {
        captures: captures(),
        regions: std::iter::once(0..text.len()).collect(),
        lists: vec![vec![0, 1], vec![1, 0]],
        runs: vec![(0, 3, 0), (8, 9, 1)],
        folds: None,
    }));
    let colours = colours_of(&highlighter, text.len(), &Theme(0.5));
    assert_eq!(
        &colours[0..3],
        [Some(0.2); 3],
        "the number over the keyword"
    );
    assert_eq!(colours[8], Some(0.1), "the keyword over the number");
}

/// PL-11, AR-4: before the grammar answers, the text shows the colours it had, moved by the edit; the edits go
/// with the next request.
#[test]
fn pl11_ar4_the_colours_move_with_the_edits_until_the_grammar_answers() {
    let highlighter = highlighter();
    let text = "let x = 1;";
    start(&highlighter, text);
    let edit = insertion(text, 0, "// a\n");
    let new = format!("// a\n{text}");
    highlighter
        .colouring
        .borrow_mut()
        .edited(Some(edit), &Rope::from(new.as_str()));
    let colours = colours_of(&highlighter, new.len(), &Theme(0.5));
    assert_eq!(&colours[0..5], [None; 5]);
    assert_eq!(&colours[5..8], [Some(0.1); 3], "`let` moved by five bytes");
    assert_eq!(colours[13], Some(0.2));
    let (edits, sent) = highlighter
        .colouring
        .borrow_mut()
        .request()
        .expect("a request");
    assert_eq!(edits, [TextChange::from(edit)]);
    assert_eq!(sent.to_string(), new);
}

/// PL-11, AR-4: an answer comes for the text of its request; the edits made meanwhile move it before it is
/// shown, and they go with the next request.
#[test]
fn pl11_ar4_an_answer_is_moved_by_the_edits_made_after_its_request() {
    let highlighter = highlighter();
    let text = "let x = 1;";
    start(&highlighter, text);
    let typed = format!("{text}\nlet y = 22;");
    let first = insertion(text, text.len(), "\nlet y = 22;");
    highlighter
        .colouring
        .borrow_mut()
        .edited(Some(first), &Rope::from(typed.as_str()));
    let (edits, _) = highlighter
        .colouring
        .borrow_mut()
        .request()
        .expect("a request");
    assert_eq!(edits.len(), 1);
    // Typed while the grammar works: a line at the start.
    let after = format!("//\n{typed}");
    let second = insertion(&typed, 0, "//\n");
    highlighter
        .colouring
        .borrow_mut()
        .edited(Some(second), &Rope::from(after.as_str()));
    assert!(
        highlighter.colouring.borrow_mut().request().is_none(),
        "one request at a time"
    );
    // The answer: the second line coloured, in the text of the request.
    let line = typed.find("let y").unwrap();
    highlighter.colouring.borrow_mut().answered(Ok(Colours {
        captures: captures(),
        regions: std::iter::once(line..typed.len()).collect(),
        lists: vec![vec![0], vec![1]],
        runs: vec![(line, line + 3, 0), (line + 8, line + 10, 1)],
        folds: None,
    }));
    let colours = colours_of(&highlighter, after.len(), &Theme(0.5));
    let moved = line + 3;
    assert_eq!(
        &colours[moved..moved + 3],
        [Some(0.1); 3],
        "the answer moved by the line typed meanwhile"
    );
    assert_eq!(&colours[moved + 8..moved + 10], [Some(0.2); 2]);
    assert_eq!(
        &colours[3..6],
        [Some(0.1); 3],
        "the first line kept its colours"
    );
    let (edits, _) = highlighter
        .colouring
        .borrow_mut()
        .request()
        .expect("the next request");
    assert_eq!(edits, [TextChange::from(second)]);
}

/// PL-11, REL-1: a grammar that failed leaves the text without colours and is not asked again.
#[test]
fn pl11_rel1_a_grammar_that_failed_leaves_the_text_without_colours() {
    let asked = Rc::new(Cell::new(0));
    let highlighter = PluginHighlighter::new("plugin-data".into(), Box::new(Silent(asked.clone())));
    let text = "let x = 1;";
    start(&highlighter, text);
    let edit = insertion(text, 0, " ");
    let new = format!(" {text}");
    highlighter
        .colouring
        .borrow_mut()
        .edited(Some(edit), &Rope::from(new.as_str()));
    highlighter
        .colouring
        .borrow_mut()
        .request()
        .expect("a request");
    let error = ApiError::new("grammar.too-slow", "plugin acme.data", "stopped", "", "");
    let folds = highlighter.colouring.borrow_mut().answered(Err(error));
    assert_eq!(folds, Some(Vec::new()), "no folds either");
    assert_eq!(
        colours_of(&highlighter, new.len(), &Theme(0.5)),
        vec![None; new.len()]
    );
    highlighter.colouring.borrow_mut().edited(
        Some(insertion(&new, 0, " ")),
        &Rope::from(format!(" {new}").as_str()),
    );
    assert!(
        highlighter.colouring.borrow_mut().request().is_none(),
        "not asked again"
    );
}

/// PL-11: the runs of an answer replace the old ones in its regions only; an old run that goes past a region
/// keeps its colour there.
#[test]
fn pl11_an_answer_replaces_the_runs_of_its_regions_only() {
    let run = |start, end, list| Run { start, end, list };
    let old = vec![run(0, 10, 0), run(12, 30, 1), run(40, 45, 0)];
    let new = vec![run(15, 18, 2)];
    assert_eq!(
        replaced(old, &[14..20, 41..43], new),
        [
            run(0, 10, 0),
            run(12, 14, 1),
            run(15, 18, 2),
            run(20, 30, 1),
            run(40, 41, 0),
            run(43, 45, 0)
        ]
    );
}

/// PL-11: the folds of the grammar move by lines with the edits.
#[test]
fn pl11_the_folds_move_with_the_edits() {
    let highlighter = highlighter();
    let text = "{\n  a\n  b\n}\n";
    {
        let mut colouring = highlighter.colouring.borrow_mut();
        colouring.edited(None, &Rope::from(text));
        colouring.request().expect("a request");
        let mut colours = whole("let 1");
        colours.runs.clear();
        colours.regions = std::iter::once(0..text.len()).collect();
        colours.folds = Some(vec![(0, 3)]);
        assert_eq!(
            colouring.answered(Ok(colours)),
            Some(vec![FoldRange::new(0, 3)])
        );
    }
    let new = format!("\n\n{text}");
    highlighter
        .colouring
        .borrow_mut()
        .edited(Some(insertion(text, 0, "\n\n")), &Rope::from(new.as_str()));
    assert_eq!(
        highlighter.fold_ranges(&Rope::from(new.as_str())),
        [FoldRange::new(2, 5)]
    );
}

/// PL-11: the folds of an answer replace the ones that start on the lines of its regions; the others stay.
#[test]
fn pl11_the_folds_of_an_answer_replace_the_ones_of_its_regions() {
    let highlighter = highlighter();
    let text = "{\n a\n b\n}\n{\n c\n d\n}\n";
    let answer =
        |colouring: &mut Colouring, regions: Vec<Range<usize>>, folds: Vec<(usize, usize)>| {
            colouring.request();
            colouring.out = Some(Vec::new());
            colouring.answered(Ok(Colours {
                captures: captures(),
                regions,
                lists: Vec::new(),
                runs: Vec::new(),
                folds: Some(folds),
            }))
        };
    let mut colouring = highlighter.colouring.borrow_mut();
    colouring.edited(None, &Rope::from(text));
    let all = std::iter::once(0..text.len()).collect();
    answer(&mut colouring, all, vec![(0, 3), (4, 7)]);
    let second = text.find("}\n{").unwrap() + 2;
    let folds = answer(
        &mut colouring,
        std::iter::once(second..text.len()).collect(),
        vec![(4, 6)],
    );
    assert_eq!(
        folds,
        Some(vec![FoldRange::new(0, 3), FoldRange::new(4, 6)])
    );
    let folds = answer(&mut colouring, std::iter::once(0..2).collect(), Vec::new());
    assert_eq!(
        folds,
        Some(vec![FoldRange::new(4, 6)]),
        "the first one is gone"
    );
}

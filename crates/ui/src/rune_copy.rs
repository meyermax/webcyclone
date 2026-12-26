//! The tests of the patches of our copy of Rune (RS-11, stage S, docs/decisions/0166): each fails without its patch,
//! which names it in its header (`third_party/patches`). They look at the editor of the window as a person sees it: at
//! the colors Rune paints, not at the insides of rune-kit.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, Mods, PaintCommand, Runtime};

use crate::{
    editor::{sample::typescript, view},
    testing::{TestProject, headless, open_file, rect, settle, wait_until},
    window::State,
};

/// Many times the lines that the lexer of rune-kit colors in one frame (4096): the rest comes in the background.
const LINES: usize = 60_000;

/// The lines in sight by their text: the parts of each and their colors.
type Painted = BTreeMap<String, Vec<(String, String)>>;

/// A window with one file of the project in front, in its first frames: the lexer has not come to its end.
fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    open_file(&mut rt, "src/large.ts");
    rt
}

fn text(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().expect("a tab").edit.text
}

/// Scrolls the tab in front down by points, with the pointer over its text.
fn scroll(rt: &mut Runtime<State>, points: f32) {
    let id = rt.state.editor.front().expect("a tab").id;
    let [x, y, width, height] = rect(rt, &view::scroll_key(id));
    rt.wheel(x + width / 2., y + height / 2., -points);
    settle(rt, 1);
}

/// Puts the caret of the tab in front, which is at its start, at the start of a line, from 0, and shows the line: a
/// place the person came to.
fn go_to(rt: &mut Runtime<State>, line: usize) {
    let (id, byte) = (
        rt.state.editor.front().expect("a tab").id,
        line_start(rt, line),
    );
    rt.state
        .editor
        .tab_mut(id)
        .expect("the tab")
        .edit
        .set_caret(byte);
    let line_height = rt.state.code_font.style().line_px();
    scroll(rt, line.saturating_sub(5) as f32 * line_height);
}

/// The start of a line of the tab in front, from 0.
fn line_start(rt: &Runtime<State>, line: usize) -> usize {
    let breaks = text(rt).match_indices('\n');
    breaks.map(|(at, _)| at + 1).nth(line - 1).expect("a line")
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(character.to_string()),
            mods: Mods::default(),
        });
        rt.frame(1. / 60.);
    }
}

/// The painted lines of the code with the colors of their parts.
fn painted(rt: &mut Runtime<State>) -> Painted {
    let snapshot = rt.frame_snapshot(1. / 60.).snapshot;
    let mut lines = Painted::new();
    for command in &snapshot.commands {
        // The lines of `typescript` are long; the numbers of the gutter and the names around the editor are not.
        if let PaintCommand::Text(run) = command
            && run.display.len() > 20
        {
            let part = run.display[run.bytes.clone()].to_owned();
            let colors = lines.entry(run.display.to_string()).or_default();
            colors.push((part, format!("{:?}", run.color)));
        }
    }
    lines
}

/// The declarations in sight are painted in more than one color each: a keyword, a name.
fn is_colored(lines: &Painted) -> bool {
    let several =
        |parts: &Vec<(String, String)>| parts.iter().any(|(_, color)| *color != parts[0].1);
    let mut declarations = lines
        .iter()
        .filter(|(line, _)| line.starts_with("export "))
        .peekable();
    declarations.peek().is_some() && declarations.all(|(_, parts)| several(parts))
}

/// The painted lines when the lexer is done: it makes one step of 4096 lines in a frame.
fn colored(rt: &mut Runtime<State>) -> Painted {
    settle(rt, 2 * LINES / 4096);
    let lines = painted(rt);
    assert!(is_colored(&lines), "{lines:#?}");
    lines
}

/// ED-1, RS-11: a file larger than a few steps of the lexer is colored to its end while the person does nothing, at its
/// start or at another place: Rune makes a limited number of commits in a row that only the layout asked for, and the
/// next step of the lexer was one.
#[test]
fn ed1_rs11_a_large_file_is_colored_while_nothing_else_happens() {
    let project = TestProject::new().file("src/large.ts", &typescript(LINES));
    let mut rt = window(&project);
    settle(&mut rt, 2 * LINES / 4096);
    scroll(&mut rt, 1_000_000.);
    let lines = painted(&mut rt);
    assert!(is_colored(&lines), "at the start: {lines:#?}");

    let mut rt = window(&project);
    scroll(&mut rt, 1_000_000.);
    assert!(!is_colored(&painted(&mut rt)), "it takes several frames");
    colored(&mut rt);
}

/// ED-1, RS-11: what is typed after the part the lexer has come to does not shift the colors of the lines, neither
/// before nor after it comes there: they are the ones of the same text opened anew.
#[test]
fn ed1_rs11_typing_after_the_colored_part_keeps_the_colors() {
    let project = TestProject::new().file("src/large.ts", &typescript(LINES));
    let mut rt = window(&project);
    go_to(&mut rt, LINES - 1_000);
    typed(&mut rt, "const before = `a` + 1; ");
    let after_typing = colored(&mut rt);

    let anew = TestProject::new().file("src/large.ts", text(&rt));
    let mut other = window(&anew);
    go_to(&mut other, LINES - 1_000);
    let opened = colored(&mut other);
    let both: Vec<_> = opened
        .iter()
        .filter(|(line, _)| after_typing.contains_key(*line))
        .collect();
    assert!(both.len() > 5, "the same lines are in sight");
    for (line, colors) in both {
        assert_eq!(&after_typing[line], colors, "{line}");
    }
}

/// Whether the lexer has more lines to go over: rune-kit has an element that asks for the next step then.
fn is_pending(rt: &Runtime<State>) -> bool {
    let mut keys = rt.elements().into_iter().filter_map(|element| element.key);
    keys.any(|key| key.starts_with("syntax-tick-"))
}

/// AR-4, RS-11: the next step of the lexer shares the build of the view with the key that is pressed meanwhile, so a key
/// typed while the lexer works is not two frames of work. The window has other news too: the tree of the project comes
/// once, in a second or so after the project is open, and builds the view between two keys. So the keys are typed in rows,
/// and one row that costs a build for each key is enough: a step that asks for a build of its own spoils every row.
#[test]
fn ar4_rs11_a_key_while_the_lexer_works_builds_the_view_once() {
    let project = TestProject::new().file("src/large.ts", &typescript(3 * LINES));
    let mut rt = window(&project);
    settle(&mut rt, 1);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let before = rt.present_view_commits();
        typed(&mut rt, "abcdef");
        assert!(is_pending(&rt), "the lexer still works");
        match rt.present_view_commits() - before {
            6 => return,
            other => seen.push(other),
        }
    }
    panic!("the builds of the view for each row of six keys: {seen:?}");
}

/// The quickest of a number of keys, each with its frame: what the key costs, not what the machine was busy with.
fn quickest(rt: &mut Runtime<State>, keys: usize) -> Duration {
    let one = |_| {
        let began = Instant::now();
        typed(rt, "x");
        began.elapsed()
    };
    (0..keys).map(one).min().expect("a key")
}

/// AR-4, RS-11: a key typed after the part the lexer has come to costs what it costs when the lexer is done: it does not
/// read every line from there to the end of the file. The lines are short, so that the lines, not the bytes, count.
/// Without the patch a key costs two and a half times as much in every attempt; one good attempt is enough, for the
/// machine may become slower between the two halves of it.
#[test]
fn ar4_rs11_typing_after_the_colored_part_does_not_read_every_line() {
    let lines = 600_000;
    let project = TestProject::new().file("src/large.ts", &"a;\n".repeat(lines));
    let mut seen = Vec::new();
    for _ in 0..3 {
        let mut rt = window(&project);
        go_to(&mut rt, lines - 10);
        let pending = quickest(&mut rt, 20);
        assert!(is_pending(&rt), "the lexer still works");
        settle(&mut rt, 2 * lines / 4096);
        let done = quickest(&mut rt, 20);
        assert!(!is_pending(&rt), "the lexer is done");
        if pending < done * 2 {
            return;
        }
        seen.push((pending, done));
    }
    panic!("a key while the lexer works, and after it: {seen:?}");
}

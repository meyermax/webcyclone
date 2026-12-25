//! G18 (docs/decisions/0198): the old version beside a text, with a base that the test gives.

use std::sync::Arc;

use rune::{Mods, PhysicalInput, Runtime};
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        errors::ApiError,
        vcs::{Annotation, FileBase, VcsEvent},
        vcs_handler::VcsHandler,
    },
};

use super::{
    view::{CLOSE, NEXT, arrow_key, line_key, scroll_key_of_the_old, side_key},
    *,
};
use crate::{
    editor::{plugin::UNDO, tests::answer_of},
    testing::{
        TestProject, click, element, headless, open_file, press_keys, settle, type_text,
        until_open, wait_until,
    },
};

/// A provider that has one text for every file.
struct Sample(String);

impl VcsHandler for Sample {
    fn base(&self, _: String, _: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        let base = FileBase {
            content: self.0.clone().into(),
            revision: "1a2b3c4".into(),
        };
        Box::pin(async { Ok(Some(base)) })
    }

    fn annotations(
        &self,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn event(&self, _: String, _: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

/// A window with `a.ts` in front, whose old text is `old`.
fn window(old: &str, new: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", new).file("b.ts", new);
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let provider = webcyclone_core::testing::vcs_provider("samplevcs.repository");
    let plugin = Plugin {
        handlers: Handlers {
            vcs_handler: Some(Arc::new(Sample(old.to_owned()))),
            ..Handlers::default()
        },
        ..webcyclone_core::testing::plugin("samplevcs", vec![provider.into()])
    };
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    open_file(&mut rt, "a.ts");
    until_compared(&mut rt);
    (project, rt)
}

fn until_compared(rt: &mut Runtime<State>) {
    wait_until(rt, "the changes", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| !tab.changes.groups().is_empty())
    });
    settle(rt, 2);
}

fn run(rt: &mut Runtime<State>, command: &'static str) {
    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let call = calls.run_command(command, Vec::new()).unwrap();
    answer_of(rt, call).unwrap();
    settle(rt, 3);
}

fn front(rt: &Runtime<State>) -> u64 {
    rt.state.editor.front.unwrap()
}

fn has_the_focus(rt: &Runtime<State>) -> bool {
    rt.state.editor.front().unwrap().edit.focused
}

fn text_of(rt: &Runtime<State>) -> String {
    rt.state.editor.front().unwrap().snapshot.to_string()
}

fn is_there(rt: &Runtime<State>, key: &str) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

const OLD: &str = "one\nlet total = 1;\nthree\nfour\n";
const NEW: &str = "one\nlet sum = 1;\nthree\nadded\nfour\n";

/// GT-136: the command puts the old version beside the text, which keeps its focus and its undo; an arrow takes a change
/// back in one step.
#[test]
fn g18_gt136_the_text_is_edited_beside_its_old_version() {
    let (_project, mut rt) = window(OLD, NEW);
    let id = front(&rt);
    let key = crate::editor::view::text_key(id);
    assert!(has_the_focus(&rt));
    run(&mut rt, COMPARE);
    assert!(has_the_focus(&rt));
    let (old, new) = (element(&rt, &side_key(id)).rect, element(&rt, &key).rect);
    assert!(old[0] + old[2] <= new[0], "{old:?} {new:?}");
    let shown = |rt: &Runtime<State>, line: usize| {
        let own = format!("{}/", element(rt, &line_key(line)).path);
        let elements = rt.elements().into_iter();
        let inside = elements.filter(|element| element.path.starts_with(&own));
        let texts = inside.filter_map(|element| element.text);
        texts.collect::<Vec<_>>()
    };
    assert_eq!(shown(&rt, 1), ["2", "let total = 1;"]);
    assert!(is_there(&rt, &arrow_key(0)) && is_there(&rt, &arrow_key(1)));

    type_text(&mut rt, "// ");
    settle(&mut rt, 2);
    assert!(text_of(&rt).starts_with("// one\n"), "{}", text_of(&rt));
    run(&mut rt, UNDO);
    assert_eq!(text_of(&rt), NEW);
    until_compared(&mut rt);

    click(&mut rt, &arrow_key(0));
    settle(&mut rt, 2);
    assert_eq!(text_of(&rt), NEW.replace("sum", "total"));
    assert!(has_the_focus(&rt));
    run(&mut rt, UNDO);
    assert_eq!(text_of(&rt), NEW);

    run(&mut rt, COMPARE);
    assert!(!is_there(&rt, &side_key(id)));
    assert!(has_the_focus(&rt));
}

/// GT-136, Append: with Cmd held the old lines come after the new ones, also after a last line without a line break.
#[test]
fn g18_gt136_with_cmd_the_old_lines_come_after_the_new_ones() {
    let (_project, mut rt) = window("one\ntwo\n", "one\n2");
    run(&mut rt, COMPARE);
    let held = |is_held| {
        PhysicalInput::Modifiers(Mods {
            cmd: is_held,
            ..Mods::default()
        })
    };
    rt.physical_input(held(true));
    click(&mut rt, &arrow_key(0));
    rt.physical_input(held(false));
    settle(&mut rt, 2);
    assert_eq!(text_of(&rt), "one\n2\ntwo");
}

/// GT-136: the bar goes from change to change and says how many there are; its button closes the old version.
#[test]
fn g18_gt136_the_bar_of_the_comparison() {
    let (_project, mut rt) = window(OLD, NEW);
    run(&mut rt, COMPARE);
    let says = |rt: &Runtime<State>, words: &str| {
        let mut elements = rt.elements().into_iter();
        elements.any(|element| element.text.as_deref() == Some(words))
    };
    assert!(says(&rt, "Revision 1a2b3c4, read-only"));
    assert!(says(&rt, "2 differences"));
    let caret = |rt: &Runtime<State>| rt.state.editor.front().unwrap().caret_line;
    for line in [1, 3, 1] {
        click(&mut rt, NEXT);
        settle(&mut rt, 2);
        assert_eq!(caret(&rt), line);
    }
    click(&mut rt, CLOSE);
    settle(&mut rt, 2);
    assert!(!rt.state.editor.front().unwrap().parts.beside.is_open);
}

/// GT-136: the two texts scroll together, whichever the person scrolls: a line that both have is beside itself, and the
/// ends are seen together.
#[test]
fn g18_gt136_the_texts_scroll_together() {
    let lines = |count: usize| -> String { (0..count).map(|at| format!("line {at}\n")).collect() };
    let old = lines(400);
    // Fifty lines came after the first ten, and the last twenty are gone.
    let came: String = (0..50).map(|at| format!("came {at}\n")).collect();
    let new = old.replacen("line 10\n", &format!("{came}line 10\n"), 1);
    let new = new[..new.find("line 380\n").unwrap()].to_owned();
    let (_project, mut rt) = window(&old, &new);
    run(&mut rt, COMPARE);
    let id = front(&rt);
    let line = rt.state.code_font.style().line_px();
    // How much higher a line of the text is than the same line of the old one.
    let apart = |rt: &Runtime<State>| {
        let top = |key: &str| {
            let element = element(rt, key);
            element.rect[1]
        };
        let text = top(&crate::editor::view::text_key(id)) + PAD_Y;
        let mut elements = rt.elements().into_iter();
        let (at, rect) = elements
            .find_map(|element| {
                let at: usize = element.key?.strip_prefix("beside-line-")?.parse().ok()?;
                (at > 12 && at < 370).then_some((at, element.rect))
            })
            .expect("a line in sight");
        (text + (at + 50) as f32 * line - rect[1]).abs()
    };
    let to = 200. * line;
    let new_side = scroll_key(id);
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(new_side, 0., to));
    settle(&mut rt, 4);
    assert!(apart(&rt) < 2., "{}", apart(&rt));

    let (x, y) = rt.find(&scroll_key_of_the_old(id)).unwrap();
    rt.wheel(x, y, -40. * line);
    settle(&mut rt, 40);
    let now = rt.state.editor.front().unwrap().scroll.get()[1];
    assert!((now - to).abs() > 5. * line, "the text went too: {now}");
    assert!(apart(&rt) < 2., "{}", apart(&rt));

    let new_side = scroll_key(id);
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(new_side, 0., f32::MAX));
    settle(&mut rt, 4);
    assert!(is_there(&rt, &line_key(399)), "the end of the old one");
}

/// GT-136: Edit of a difference opens a file with its old version at a line; a file that is opened another way comes
/// without it.
#[test]
fn g18_gt136_a_file_opens_with_its_old_version() {
    let (_project, mut rt) = window(OLD, NEW);
    rt.update(|s, tx| {
        let args = vec![Argument::new("path", "b.ts"), Argument::new("line", 3_i64)];
        crate::window::run_command(s, EDIT, args, tx).unwrap();
    });
    wait_until(&mut rt, "the file with its old version", |s| {
        let front = s.editor.front().filter(|tab| tab.name == "b.ts");
        front.is_some_and(|tab| tab.parts.beside.is_open)
    });
    assert_eq!(rt.state.editor.front().unwrap().caret_line, 3);
    open_file(&mut rt, "a.ts");
    assert!(!rt.state.editor.front().unwrap().parts.beside.is_open);
    press_keys(&mut rt, "escape");
}

//! The preview of a Markdown text in the window (L5, docs/decisions/0208), on `rune::Runtime` without a screen.

use std::fs;

use rune::Runtime;

use super::{
    view::{block_path, button_key, edge_key, scroll_key},
    *,
};
use crate::{
    editor::{
        beside,
        tests::{done, front_text, window},
        view::{scroll_key as text_scroll_key, text_key},
    },
    shell,
    testing::{
        TestProject, click, element, focused, open_file, press_keys, rect, settle, type_text,
        wait_until,
    },
};

const PAGE: &str = "README.md";

fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    open_file(&mut rt, PAGE);
    settle(&mut rt, 3);
    rt
}

fn front(rt: &Runtime<State>) -> u64 {
    rt.state.editor.front.expect("a tab in front")
}

fn is_there(rt: &Runtime<State>, key: &str) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// The texts of the preview from its top.
fn shown(rt: &Runtime<State>) -> Vec<String> {
    let place = format!("{}/", element(rt, &scroll_key(front(rt))).path);
    let elements = rt.elements().into_iter();
    let inside = elements.filter(|element| element.path.starts_with(&place));
    let texts = inside.filter_map(|element| element.text);
    texts.map(|text| crate::seen::said(&text)).collect()
}

/// What is in sight: the text, the preview.
fn sides(rt: &Runtime<State>) -> (bool, bool) {
    let id = front(rt);
    (is_there(rt, &text_key(id)), is_there(rt, &scroll_key(id)))
}

fn scroll_of_the_text(rt: &Runtime<State>) -> f32 {
    rt.state.editor.front().unwrap().scroll.get()[1]
}

fn scroll_of_the_preview(rt: &Runtime<State>) -> f32 {
    let front = rt.state.editor.front().unwrap();
    front.parts.markdown.scrolls.now.get()
}

/// L5, LG-077, ED-143: a Markdown file opens with its preview at the right; the buttons leave one of them, and the text
/// keeps its focus when the preview comes and goes.
#[test]
fn l5_lg077_ed143_the_buttons_say_what_is_in_sight() {
    let project = TestProject::new()
        .file(PAGE, "# Title\n\nSome *words*.\n")
        .file("a.ts", "let a = 1;\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    assert_eq!(sides(&rt), (true, true));
    assert_eq!(shown(&rt), ["Title", "Some words."]);
    let (text, preview) = (rect(&rt, &text_scroll_key(id)), rect(&rt, &scroll_key(id)));
    assert!(text[0] + text[2] <= preview[0], "{text:?} {preview:?}");
    assert!(
        (text[2] - preview[2]).abs() < 8.,
        "halves: {text:?} {preview:?}"
    );
    let has_the_focus = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.focused;
    assert!(has_the_focus(&rt));

    click(&mut rt, &button_key(Layout::Text, id));
    settle(&mut rt, 3);
    assert_eq!(sides(&rt), (true, false));
    assert!(has_the_focus(&rt));
    done(&mut rt, BOTH);
    assert_eq!(sides(&rt), (true, true));
    assert!(has_the_focus(&rt));
    click(&mut rt, &button_key(Layout::Preview, id));
    settle(&mut rt, 3);
    assert_eq!(sides(&rt), (false, true));
    assert_eq!(focused(&mut rt), Some(scroll_key(id)));

    // The choice is the one of the tab; another file has no buttons at all.
    open_file(&mut rt, "a.ts");
    assert!(!is_there(&rt, &button_key(Layout::Text, front(&rt))));
    assert!(has_the_focus(&rt));
    open_file(&mut rt, PAGE);
    settle(&mut rt, 2);
    assert_eq!(sides(&rt), (false, true));
    assert_eq!(focused(&mut rt), Some(scroll_key(id)));
}

/// L5: a key and a command of the editor do nothing to a text that is behind its preview; the buttons work there.
#[test]
fn l5_a_text_out_of_sight_is_not_changed() {
    let project = TestProject::new().file(PAGE, "# Title\n\nwords\n");
    let mut rt = opened(&project);
    done(&mut rt, PREVIEW);
    let keys = shell::context_keys(&rt.state);
    assert!(!keys.contains(key_contexts::EDITOR));
    type_text(&mut rt, "x");
    press_keys(&mut rt, "backspace");
    press_keys(&mut rt, "cmd-d");
    settle(&mut rt, 5);
    assert_eq!(front_text(&rt), "# Title\n\nwords\n");
    shell::run_command(&rt.state, TEXT);
    wait_until(&mut rt, "the text", |s| !hides_the_text(&s.editor));
    settle(&mut rt, 2);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "x# Title\n\nwords\n");
}

/// L5: the preview is the text of now: what is typed, undone, or comes with another edit.
#[test]
fn l5_the_preview_follows_the_text() {
    let project = TestProject::new().file(PAGE, "one\n");
    let mut rt = opened(&project);
    type_text(&mut rt, "# ");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "# one\n");
    let id = front(&rt);
    let heading = rect(&rt, &block_path(id, 1, 0));
    assert!(heading[3] > 20., "a heading: {heading:?}");
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "one", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.text == "one\n")
    });
    settle(&mut rt, 2);
    let words = rect(&rt, &block_path(id, 1, 0));
    assert!(words[3] < heading[3], "{words:?}");
}

/// A page of `count` sections, some with more than one line for a line of the text.
fn sections(count: usize) -> String {
    let section = |at: usize| {
        let words = "many words in one line ".repeat(at % 7);
        format!("## Section {at}\n\n- a\n- b\n\n{words}end of {at}\n\n")
    };
    (0..count).map(section).collect()
}

/// How far from the top of its place a section is: in the text and in the preview. `None`: it is not drawn.
fn tops(rt: &Runtime<State>, section: usize) -> Option<(f32, f32)> {
    let id = front(rt);
    let tab = rt.state.editor.front().unwrap();
    let line = tab.snapshot[..tab.snapshot.find(&format!("## Section {section}\n"))?].matches('\n');
    let row = tab.rows().of(line.count()) as f32;
    let of_the_text = PAD_Y + row * rt.state.code_font.style().line_px() - scroll_of_the_text(rt);
    let count = tab.parts.markdown.shown.as_ref()?.pieces.count();
    let ([_, y, _, _], _) = rt.presented(&block_path(id, count, 3 * section))?;
    Some((of_the_text, y - rect(rt, &scroll_key(id))[1]))
}

/// The first section in sight of the text.
fn first_section(rt: &Runtime<State>) -> usize {
    let mut sections = 0..200;
    let is_in_sight = |at: &usize| tops(rt, *at).is_some_and(|(top, _)| top >= 0.);
    sections.find(is_in_sight).expect("a section in sight")
}

/// L5, LG-077: the preview goes after the text and the text after the preview; both begin and end together.
#[test]
fn l5_lg077_the_text_and_its_preview_are_scrolled_together() {
    let project = TestProject::new().file(PAGE, &sections(200));
    let mut rt = opened(&project);
    let id = front(&rt);
    let line = rt.state.code_font.style().line_px();
    assert_eq!(
        (scroll_of_the_text(&rt), scroll_of_the_preview(&rt)),
        (0., 0.)
    );

    let to = 600. * line;
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(text_scroll_key(id), 0., to));
    settle(&mut rt, 12);
    assert_eq!(
        scroll_of_the_text(&rt),
        to,
        "the text stays where the person left it"
    );
    let section = first_section(&rt);
    let (text, preview) = tops(&rt, section).unwrap();
    let height = rect(&rt, &scroll_key(id))[3];
    // The middle of a text is beside itself in the middle of its place.
    assert!(
        (text - preview).abs() < height / 2.,
        "{section}: {text} {preview}"
    );

    let (x, y) = rt.find(&scroll_key(id)).unwrap();
    let before = scroll_of_the_text(&rt);
    rt.wheel(x, y, -3000.);
    settle(&mut rt, 60);
    let after = scroll_of_the_text(&rt);
    assert!(
        after > before + 20. * line,
        "the text went too: {before} {after}"
    );
    let at = scroll_of_the_preview(&rt);
    settle(&mut rt, 10);
    assert_eq!(
        scroll_of_the_preview(&rt),
        at,
        "nobody sends the preview back"
    );
    let (text, preview) = tops(&rt, first_section(&rt)).unwrap();
    assert!((text - preview).abs() < height / 2., "{text} {preview}");

    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(text_scroll_key(id), 0., f32::MAX));
    settle(&mut rt, 12);
    assert!(shown(&rt).iter().any(|text| text.ends_with("end of 199")));
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(text_scroll_key(id), 0., 0.));
    settle(&mut rt, 12);
    assert_eq!(scroll_of_the_preview(&rt), 0.);
}

/// L5: the preview that is alone keeps its place while another tab is in front, and the text comes back where the preview
/// was read to.
#[test]
fn l5_the_place_of_a_page_is_kept() {
    let project = TestProject::new()
        .file(PAGE, &sections(200))
        .file("a.ts", "let a = 1;\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    done(&mut rt, PREVIEW);
    let (x, y) = rt.find(&scroll_key(id)).unwrap();
    rt.wheel(x, y, -9000.);
    settle(&mut rt, 60);
    let at = scroll_of_the_preview(&rt);
    assert!(at > 1000., "{at}");
    open_file(&mut rt, "a.ts");
    open_file(&mut rt, PAGE);
    settle(&mut rt, 4);
    let now = scroll_of_the_preview(&rt);
    assert!((now - at).abs() < 200., "{at} {now}");
    done(&mut rt, BOTH);
    settle(&mut rt, 6);
    assert!(scroll_of_the_text(&rt) > 0.);
    let (text, preview) = tops(&rt, first_section(&rt)).unwrap();
    let height = rect(&rt, &scroll_key(id))[3];
    assert!((text - preview).abs() < height / 2., "{text} {preview}");
}

/// L5: the setting that scrolls them together is off: each one goes by itself.
#[test]
fn l5_the_sides_may_be_scrolled_apart() {
    let project = TestProject::new()
        .file(PAGE, &sections(100))
        .settings("[editor]\nmarkdown-scroll-together = false\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(text_scroll_key(id), 0., 2000.));
    settle(&mut rt, 10);
    assert_eq!(scroll_of_the_preview(&rt), 0.);
}

/// L5: a box of a list of tasks is a press in the text, in one step of undo, wherever the caret is.
#[test]
fn l5_a_box_of_a_task_is_checked_in_the_text() {
    let text = "---\ntitle: Tasks\n---\n\n- [ ] one\n- [x] two\n";
    let project = TestProject::new().file(PAGE, text);
    let mut rt = opened(&project);
    let boxes = |rt: &Runtime<State>| -> Vec<(f32, f32)> {
        let elements = rt.elements().into_iter();
        let boxes = elements.filter(|element| element.role == "checkbox");
        let middle = boxes.map(|element| {
            let [x, y, width, height] = element.rect;
            (x + width / 2., y + height / 2.)
        });
        middle.collect()
    };
    let press = |rt: &mut Runtime<State>, at: usize| {
        let (x, y) = boxes(rt)[at];
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt, 3);
    };
    assert_eq!(boxes(&rt).len(), 2);
    assert_eq!(
        shown(&rt),
        ["one", "two"],
        "the settings of the page are not shown"
    );
    press(&mut rt, 0);
    let first = text.replace("[ ] one", "[x] one");
    assert_eq!(front_text(&rt), first);
    press(&mut rt, 1);
    assert_eq!(front_text(&rt), first.replace("[x] two", "[ ] two"));
    done(&mut rt, crate::editor::plugin::UNDO);
    assert_eq!(front_text(&rt), first);
}

/// L5, LG-077: a link to a heading, to a file of the project and to a page; one that leads nowhere is said.
#[test]
fn l5_the_links_of_a_page() {
    let text =
        "[down](#the-end) [code](src/a.ts#L2) [page](https://example.com/a) [out](../../x.md)\n\n";
    let text = format!("{text}{}\n## The End\n", sections(60));
    let project = TestProject::new()
        .file(PAGE, &text)
        .file("src/a.ts", "let a = 1;\nlet b = 2;\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    let link = |rt: &mut Runtime<State>, words: &str| {
        let elements = rt.elements().into_iter();
        let found = elements
            .filter(|element| element.role == "link")
            .find(|element| {
                element.label.as_deref() == Some(words) || element.text.as_deref() == Some(words)
            });
        let [x, y, width, height] = found.unwrap_or_else(|| panic!("no link {words}")).rect;
        rt.pointer_down(x + width / 2., y + height / 2.);
        rt.pointer_up(x + width / 2., y + height / 2.);
        settle(rt, 6);
    };
    link(&mut rt, "page");
    assert_eq!(rt.take_url_requests(), ["https://example.com/a"]);
    link(&mut rt, "out");
    assert!(
        rt.state.editor.language.tools.note().is_some(),
        "it is said"
    );
    link(&mut rt, "down");
    assert!(scroll_of_the_preview(&rt) > 1000.);
    assert!(shown(&rt).iter().any(|text| text == "The End"));
    assert!(scroll_of_the_text(&rt) > 100., "the text went too");
    rt.update(move |_, tx: &mut Tx| tx.scroll_to_instant(text_scroll_key(id), 0., 0.));
    settle(&mut rt, 8);
    link(&mut rt, "code");
    wait_until(&mut rt, "the file", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/a.ts")
    });
    assert_eq!(rt.state.editor.front().unwrap().caret_line, 1);
}

/// A picture of one color, 40 by 20.
fn picture() -> Vec<u8> {
    let mut bytes = b"BM".to_vec();
    for number in [54 + 120 * 20, 0, 54, 40, 40_u32, 20] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    for number in [0, 120 * 20, 2835, 2835, 0, 0_u32] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.resize(54 + 120 * 20, 0x40);
    bytes
}

/// L5, SEC-1: a picture of the project is shown in its own size, and again when its file is another one; one of the
/// network and one out of the project are only their words.
#[test]
fn l5_sec1_the_pictures_of_the_project() {
    let text = "![mine](img/a.bmp)\n\n![far](https://example.com/b.png)\n\n![out](../../c.png)\n";
    let project = TestProject::new().file(PAGE, text).file("img/b.txt", "");
    let file = project.root().join("img/a.bmp");
    fs::write(&file, picture()).unwrap();
    let mut rt = opened(&project);
    let drawn = |rt: &Runtime<State>, name: &str| {
        let mut elements = rt.elements().into_iter();
        let found = elements
            .find(|element| element.role == "image" && element.label.as_deref() == Some(name));
        found.map(|element| element.rect)
    };
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while drawn(&rt, "mine").is_none_or(|[_, _, width, _]| width != 40.) {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            drawn(&rt, "mine")
        );
        settle(&mut rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(drawn(&rt, "mine").unwrap()[3], 20.);
    let texts = shown(&rt);
    for words in ["far", "out"] {
        assert!(texts.iter().any(|text| text.contains(words)), "{texts:?}");
    }
    assert!(rt.take_url_requests().is_empty());
}

/// L5, LG-077: a file opens as the setting says, with the preview under the text when it is wanted there; the command
/// turns it back.
#[test]
fn l5_lg077_the_settings_of_the_preview() {
    let project = TestProject::new()
        .file(PAGE, "# One\n")
        .settings("[editor]\nmarkdown-layout = \"text\"\nmarkdown-below = true\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    assert_eq!(sides(&rt), (true, false));
    done(&mut rt, BOTH);
    let places = |rt: &Runtime<State>| {
        let (text, preview) = (text_scroll_key(id), scroll_key(id));
        (rect(rt, &text), rect(rt, &preview))
    };
    let (text, preview) = places(&rt);
    assert!(text[1] + text[3] <= preview[1], "{text:?} {preview:?}");
    done(&mut rt, TURN);
    settle(&mut rt, 30);
    let (text, preview) = places(&rt);
    assert!(text[0] + text[2] <= preview[0], "{text:?} {preview:?}");
}

/// L5: the edge gives more to one half, and leaves something to the other.
#[test]
fn l5_the_edge_between_the_text_and_the_preview() {
    let project = TestProject::new().file(PAGE, "# One\n");
    let mut rt = opened(&project);
    let id = front(&rt);
    let width = |rt: &Runtime<State>| rect(rt, &scroll_key(id))[2];
    let before = width(&rt);
    let drag = |rt: &mut Runtime<State>, by: f32| {
        let (x, y) = rt.find(&edge_key(id)).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + by / 2., y);
        rt.pointer_move(x + by, y);
        settle(rt, 1);
        rt.pointer_up(x + by, y);
        settle(rt, 2);
    };
    drag(&mut rt, 100.);
    let after = width(&rt);
    assert!((before - after - 100.).abs() < 3., "{before} {after}");
    drag(&mut rt, 4000.);
    assert!(width(&rt) > 20., "{}", width(&rt));
}

/// L5, NFR-1: a text without an end has no preview and says so; its text is there.
#[test]
fn l5_nfr1_a_text_that_is_too_long_has_no_preview() {
    let project = TestProject::new().file(PAGE, &"words\n\n".repeat(200_000));
    let mut rt = opened(&project);
    let mut elements = rt.elements().into_iter();
    let said = elements.any(|element| {
        let text = element.text.unwrap_or_default();
        text.starts_with("The text is too long for a preview")
    });
    assert!(said);
    assert!(!is_there(&rt, &scroll_key(front(&rt))));
    done(&mut rt, TEXT);
    assert_eq!(sides(&rt), (true, false));
}

/// L5, G18: beside its old version a text has no preview; the buttons bring it back.
#[test]
fn l5_the_old_version_takes_the_place_of_the_preview() {
    let project = TestProject::new().file(PAGE, "# One\n");
    let mut rt = opened(&project);
    done(&mut rt, beside::COMPARE);
    assert_eq!(sides(&rt), (true, false));
    done(&mut rt, BOTH);
    assert_eq!(sides(&rt), (true, true));
    assert!(!rt.state.editor.front().unwrap().parts.beside.is_open);
}

/// The drawings of the preview, by what a reader of the screen calls them.
fn drawings(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements().into_iter();
    let figures = elements.filter(|it| it.role == "figure" && !it.exiting);
    figures.filter_map(|it| it.label).collect()
}

/// L26, LG-081: all of a diagram is seen, however wide it is and however narrow the preview: it is drawn smaller.
#[test]
fn l26_lg081_a_wide_diagram_is_drawn_smaller() {
    for direction in ["LR", "TD"] {
        let nodes = ["Order", "Payment", "Parcel", "Courier", "Buyer", "Review"];
        let mut text = format!("```mermaid\nflowchart {direction}\n  R[Root]\n");
        for (at, node) in nodes.iter().enumerate() {
            // A chain across, and everything beside each other under the root.
            let from = match (direction, at) {
                ("TD", _) | (_, 0) => "R".to_owned(),
                (_, at) => nodes[at - 1].to_owned(),
            };
            text += &format!("  {from} --> {node}[The {node} of the shop]\n");
        }
        let project = TestProject::new().file(PAGE, &format!("{text}```\n"));
        let mut rt = opened(&project);
        settle(&mut rt, 10);
        let elements = rt.elements();
        let card = elements.iter().find(|it| it.role == "figure");
        let [left, _, width, _] = card.expect("a diagram").rect;
        assert!(width < 700., "{width}");
        for node in nodes {
            let words = format!("The {node} of the shop");
            let mut labels = elements
                .iter()
                .filter(|it| it.text.as_deref() == Some(&*words));
            let [x, _, wide, _] = labels.next().expect("a node").rect;
            assert!(
                x > left && x + wide < left + width,
                "{direction} {node}: {x} {wide} in {left} {width}"
            );
        }
    }
}

/// L26, LG-081: a diagram is drawn in the preview and follows the text; what is not drawn says why, over its text.
#[test]
fn l26_lg081_a_diagram_in_the_preview() {
    let text = "# A\n\n```mermaid\nflowchart LR\n  A[One] --> B[Two]\n```\n\nend\n";
    let project = TestProject::new().file(PAGE, text);
    let mut rt = opened(&project);
    assert_eq!(drawings(&rt), ["Flowchart"]);
    assert!(!is_there(&rt, diagrams::NOTE));

    let write = |rt: &mut Runtime<State>, from: &str, to: &str| {
        let new = front_text(rt).replace(from, to);
        rt.update(move |s, _| {
            let tab = s.editor.front_mut().unwrap();
            tab.edit.text = new;
            s.editor.touched();
        });
        settle(rt, 3);
    };
    write(&mut rt, "flowchart LR", "kanban");
    assert_eq!(drawings(&rt), <[String; 0]>::default());
    assert!(is_there(&rt, diagrams::NOTE));
    let shown = shown(&rt).join("\n");
    assert!(
        shown.contains("Diagrams of the kind kanban are not drawn"),
        "{shown}"
    );
    assert!(shown.contains("A[One] --> B[Two]"), "{shown}");
    write(&mut rt, "kanban", "flowchart LR");
    assert_eq!(drawings(&rt), ["Flowchart"]);
}

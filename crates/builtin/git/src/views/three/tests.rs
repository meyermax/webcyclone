//! The tab of three texts on Rune (U19, UI-164), with a source of the test.

use std::sync::Mutex;

use rune::Runtime;
use webcyclone_plugin_api::BoxFuture;

use super::*;
use crate::{
    diff::{Changes, Side, three},
    views::testing::{
        FakeHost, LINE, SIZE, Stage, a_while, click, element, found, is_off, label, press, run,
        settle, stage_of, wait_until,
    },
};

struct Fake {
    changes: Arc<Changes>,
    texts: Mutex<Result<[String; 3], Problem>>,
    pasted: Mutex<Vec<usize>>,
    closed: Mutex<Vec<ThreeKey>>,
}

impl Fake {
    fn new(texts: [&str; 3]) -> Arc<Self> {
        Arc::new(Self {
            changes: Changes::new(),
            texts: Mutex::new(Ok(texts.map(str::to_owned))),
            pasted: Mutex::default(),
            closed: Mutex::default(),
        })
    }

    fn set(&self, texts: Result<[&str; 3], Problem>, changed: &str) {
        *self.texts.lock().unwrap() = texts.map(|texts| texts.map(str::to_owned));
        self.changes.file(changed);
    }
}

impl ThreeSource for Fake {
    fn read(&self, _: &ThreeKey) -> BoxFuture<'static, Result<[three::Shown; 3], Problem>> {
        let texts = self.texts.lock().unwrap().clone();
        let mut names = SIDES.into_iter();
        let sides = texts.map(|texts| {
            texts.map(|text| {
                let name = names.next().unwrap_or_default();
                three::Shown {
                    side: Side::bytes(
                        format!("src/{name}.ts"),
                        Message::new("diff.side.file").with("name", name),
                        text.as_bytes(),
                    ),
                    language: "typescript".into(),
                }
            })
        });
        Box::pin(std::future::ready(sides))
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    fn paste(&self, _: &ThreeKey, side: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        self.pasted.lock().unwrap().push(side);
        Box::pin(std::future::ready(Ok(())))
    }

    fn closed(&self, key: &ThreeKey) {
        self.closed.lock().unwrap().push(key.clone());
    }
}

fn files() -> ThreeKey {
    ThreeKey::Files(["src/left.ts", "src/middle.ts", "src/right.ts"].map(str::to_owned))
}

fn open(source: &Arc<Fake>, key: ThreeKey) -> (Runtime<Stage>, Rc<FakeHost>) {
    let view = Rc::new(ThreeView::new(key, source.clone()));
    let (mut rt, host) = stage_of(view, SIZE, false);
    wait_until(&mut rt, "the sides are read", |rt| {
        found(rt, "three-headers").is_some() || said(rt).is_some_and(|said| said != "Comparing…")
    });
    (rt, host)
}

fn said(rt: &Runtime<Stage>) -> Option<String> {
    label(rt, "three-message")
}

/// The lines of a side in sight, with how far each is from the top of the first row.
fn code(rt: &Runtime<Stage>, side: usize) -> Vec<(usize, String)> {
    let top = element(rt, BODY).rect[1];
    let own = format!("{}/", code_key(side));
    let elements = rt.elements().into_iter();
    let mut lines: Vec<_> = elements
        .filter(|element| element.path.contains(&own) && !element.exiting)
        .filter_map(|element| {
            let row = ((element.rect[1] - top) / LINE).round();
            Some((row as usize, element.text?))
        })
        .collect();
    lines.sort();
    lines
}

fn at(lines: &[(usize, &str)]) -> Vec<(usize, String)> {
    let lines = lines.iter();
    lines
        .map(|(row, text)| (*row, (*text).to_owned()))
        .collect()
}

/// UI-164: three texts beside each other; a line that a side has not leaves its place empty, so the same lines are at the
/// same height; the bar says at how many places they differ and each header what the side is.
#[test]
fn u19_ui164_three_texts_are_beside_each_other() {
    let source = Fake::new(["a\nnew\nb\nc\n", "a\nb\nc\n", "a\nb\nC\n"]);
    let (rt, _) = open(&source, files());
    assert_eq!(
        code(&rt, 0),
        at(&[(0, "a"), (1, "new"), (2, "b"), (3, "c")])
    );
    assert_eq!(code(&rt, 1), at(&[(0, "a"), (2, "b"), (3, "c")]));
    assert_eq!(code(&rt, 2), at(&[(0, "a"), (2, "b"), (3, "C")]));
    assert_eq!(
        label(&rt, "three-differences").as_deref(),
        Some("2 differences")
    );
    let headers = [0, 1, 2].map(|side| label(&rt, &header_key(side)).unwrap());
    assert_eq!(
        headers,
        [
            "left, src/left.ts",
            "middle, src/middle.ts",
            "right, src/right.ts"
        ]
    );
    assert_eq!(rt.state.view.title(), "left.ts vs middle.ts vs right.ts");
    let edges = [0, 1, 2].map(|side| element(&rt, &header_key(side)).rect);
    assert!(edges[0][0] + edges[0][2] <= edges[1][0] + 1.);
    assert!(edges[1][0] + edges[1][2] <= edges[2][0] + 1.);
    assert!(found(&rt, PASTE).is_none(), "nothing is pasted into files");
}

/// UI-164: the ground of a line says who differs: the side and the middle one, never the side that is as the middle one;
/// where each differs in its own way the color is another one.
#[test]
fn u19_ui164_the_grounds_say_who_differs() {
    let source = Fake::new(["a\nL\nc\nx\n", "a\nb\nc\nd\n", "a\nb\nc\ny\n"]);
    let (rt, _) = open(&source, files());
    let look = Look::standard(false);
    let ground = |side: usize, row: usize| {
        let own = format!("{}/line-{row}", code_key(side));
        let elements = rt.elements().into_iter();
        let mut rows = elements.filter(|element| element.path.ends_with(&own));
        rows.next().expect("the row").fill
    };
    let tint = |role| look.color(role).alpha(LINE_TINT);
    let (one, each) = (tint(ColorRole::Info), tint(ColorRole::Error));
    assert_eq!([ground(0, 1), ground(1, 1)], [one, one]);
    assert_eq!(
        ground(2, 1),
        ground(2, 0),
        "the right one is as the middle one"
    );
    assert_eq!([0, 1, 2].map(|side| ground(side, 3)), [each; 3]);
}

/// UI-164: Next and Previous Difference go round the places and show each one; the arrows scroll.
#[test]
fn u19_ui164_the_commands_go_from_place_to_place() {
    let lines = |changed: &[usize]| {
        let lines = (0..300).map(|line| match changed.contains(&line) {
            true => format!("changed {line}\n"),
            false => format!("line {line}\n"),
        });
        lines.collect::<String>()
    };
    let (left, middle, right) = (lines(&[100]), lines(&[]), lines(&[200]));
    let source = Fake::new([&left, &middle, &right]);
    let (mut rt, host) = open(&source, files());
    let sees = |rt: &Runtime<Stage>, side: usize, text: &str| {
        code(rt, side).iter().any(|(_, line)| line == text)
    };
    assert!(!sees(&rt, 0, "changed 100"));
    click(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(*host.ran.borrow(), [NEXT_DIFFERENCE], "by the registry");
    run(&mut rt, NEXT_DIFFERENCE);
    settle(&mut rt, 3);
    assert!(sees(&rt, 0, "changed 100"));
    run(&mut rt, NEXT_DIFFERENCE);
    settle(&mut rt, 3);
    assert!(sees(&rt, 2, "changed 200"));
    run(&mut rt, NEXT_DIFFERENCE);
    settle(&mut rt, 3);
    assert!(sees(&rt, 0, "changed 100"), "round");
    run(&mut rt, PREVIOUS_DIFFERENCE);
    settle(&mut rt, 3);
    assert!(sees(&rt, 2, "changed 200"));
    rt.update(|_, tx| tx.focus(ROOT, false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Home);
    settle(&mut rt, 3);
    assert!(sees(&rt, 0, "line 0"));
}

/// UI-164: the tab follows its files; what cannot be compared is said, and so is that nothing differs.
#[test]
fn u19_ui164_the_tab_follows_its_files() {
    let source = Fake::new(["a\n", "a\n", "a\n"]);
    let (mut rt, _) = open(&source, files());
    assert_eq!(said(&rt).as_deref(), Some("No differences."));
    assert!(is_off(&rt, NEXT_DIFFERENCE));
    for (side, name) in ["src/left.ts", "src/middle.ts", "src/right.ts"]
        .iter()
        .enumerate()
    {
        let mut texts = ["a\n"; 3];
        texts[side] = "b\n";
        source.set(Ok(texts), name);
        wait_until(&mut rt, name, |rt| {
            found(rt, BODY).is_some() && code(rt, side) == at(&[(0, "b")])
        });
    }
    source.set(Ok(["a\n", "\0\n", "a\n"]), "src/left.ts");
    let binary = "A binary file: its contents are not compared.";
    wait_until(&mut rt, "binary", |rt| said(rt).as_deref() == Some(binary));
    source.set(Err(Problem::Unreadable("gone".into())), "src/left.ts");
    let gone = "The file cannot be compared: gone";
    wait_until(&mut rt, "gone", |rt| said(rt).as_deref() == Some(gone));
}

/// UI-164: a pasted text goes to the first side that has none, or to the one whose header the person pressed; the texts go
/// with the tab.
#[test]
fn u19_ui164_the_texts_are_pasted_side_by_side() {
    let key = ThreeKey::Pasted(1);
    let source = Fake::new(["a\n", "", "c\n"]);
    let (mut rt, _) = open(&source, key.clone());
    assert_eq!(rt.state.view.title(), "Blank Diff");
    let next = "the next pasted text goes here";
    let headers = |rt: &Runtime<Stage>| {
        [0, 1, 2].map(|side| label(rt, &header_key(side)).is_some_and(|label| label.contains(next)))
    };
    assert_eq!(headers(&rt), [false, true, false]);
    run(&mut rt, PASTE);
    wait_until(&mut rt, "it is asked for", |_| {
        *source.pasted.lock().unwrap() == [1]
    });
    source.set(Ok(["a\n", "b\n", "c\n"]), &key.encode());
    wait_until(&mut rt, "it is there", |rt| {
        found(rt, BODY).is_some() && code(rt, 1) == at(&[(0, "b")])
    });
    assert_eq!(headers(&rt), [true, false, false]);
    click(&mut rt, &header_key(2));
    assert_eq!(headers(&rt), [false, false, true]);
    run(&mut rt, PASTE);
    wait_until(&mut rt, "the chosen side", |_| {
        *source.pasted.lock().unwrap() == [1, 2]
    });
    a_while(&mut rt);
    assert_eq!(headers(&rt), [true, false, false], "for one text");
    drop(rt);
    assert_eq!(*source.closed.lock().unwrap(), [key]);
}

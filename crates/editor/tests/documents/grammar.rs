//! The colours of a language of a plugin in the editor (PL-11, AR-4, REL-1, docs/decisions/0080): the grammar
//! here is a stand-in that answers when the test says so — the host of plugins with real grammars is in the tests
//! of the application. Typing never waits for it; its answer is applied when it comes, moved by what was typed
//! meanwhile; a grammar that fails leaves the text without colours; a plugin registered again gives the document
//! a new session of its grammar, one that goes takes it away.

use std::sync::{Arc, Mutex};

use gpui_kit::{
    HighlightStyle, TestAppContext, base::input::HighlightStyleResolver,
    component::input::InputHighlighter, hsla,
};
use webcyclone_core::{
    ContributionId, TrustLevel,
    api::{
        errors::ApiError,
        languages::{Grammar, Language},
    },
    testing,
};
use webcyclone_editor::{Colours, ColoursFuture, GrammarSession, Grammars, TextChange};

use crate::desk::{self, Desk};

const FILE: &str = "a.data";

/// A text asked: the edits, the text, where its colours go.
type AskedText = (
    Vec<TextChange>,
    String,
    async_channel::Sender<Result<Colours, ApiError>>,
);

/// What the stand-in was asked, and how many sessions it has.
#[derive(Default)]
struct Asked {
    opened: usize,
    live: usize,
    texts: Vec<AskedText>,
}

#[derive(Clone, Default)]
struct StandIn(Arc<Mutex<Asked>>);

impl Grammars for StandIn {
    fn open(
        &self,
        _: &str,
        _: ContributionId,
        language: &Language,
    ) -> Option<Box<dyn GrammarSession>> {
        language.grammar.as_ref()?;
        let mut asked = self.0.lock().unwrap();
        asked.opened += 1;
        asked.live += 1;
        Some(Box::new(Session(self.0.clone())))
    }
}

struct Session(Arc<Mutex<Asked>>);

impl GrammarSession for Session {
    fn colour(&self, edits: Vec<TextChange>, text: String) -> ColoursFuture {
        let (reply, answer) = async_channel::bounded(1);
        self.0.lock().unwrap().texts.push((edits, text, reply));
        Box::pin(async move {
            let answer = answer.recv().await;
            answer.unwrap_or_else(|_| Err(ApiError::new("grammar.failed", "test", "gone", "", "")))
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.0.lock().unwrap().live -= 1;
    }
}

impl StandIn {
    fn asked(&self) -> Vec<(Vec<TextChange>, String)> {
        let asked = self.0.lock().unwrap();
        let texts = asked.texts.iter();
        texts
            .map(|(edits, text, _)| (edits.clone(), text.clone()))
            .collect()
    }

    /// Answers every text asked with its colours, whole: words are `keyword`, numbers `number`.
    fn answer(&self, desk: &Desk, cx: &mut TestAppContext) {
        let texts = std::mem::take(&mut self.0.lock().unwrap().texts);
        for (_, text, reply) in texts {
            let _ = reply.try_send(Ok(colours_of(&text)));
        }
        desk.settle(cx);
    }

    fn fail(&self, desk: &Desk, cx: &mut TestAppContext) {
        let texts = std::mem::take(&mut self.0.lock().unwrap().texts);
        for (_, _, reply) in texts {
            let error = ApiError::new(
                "grammar.too-slow",
                "plugin acme.data, language data",
                "stopped",
                "",
                "",
            );
            let _ = reply.try_send(Err(error));
        }
        desk.settle(cx);
    }

    fn counts(&self) -> (usize, usize) {
        let asked = self.0.lock().unwrap();
        (asked.opened, asked.live)
    }
}

/// Words and numbers of a text, each one run.
fn colours_of(text: &str) -> Colours {
    let mut runs = Vec::new();
    let mut start = None;
    let bytes = text.as_bytes();
    for (at, byte) in bytes.iter().enumerate().chain([(bytes.len(), &b' ')]) {
        let kind = match byte {
            b'a'..=b'z' => Some(0),
            b'0'..=b'9' => Some(1),
            _ => None,
        };
        match (start, kind) {
            (Some((from, was)), Some(now)) if was == now => start = Some((from, was)),
            (Some((from, was)), _) => {
                runs.push((from, at, was));
                start = kind.map(|kind| (at, kind));
            }
            (None, _) => start = kind.map(|kind| (at, kind)),
        }
    }
    Colours {
        captures: Arc::from(vec!["keyword".to_owned(), "number".to_owned()]),
        regions: std::iter::once(0..text.len()).collect(),
        lists: vec![vec![0], vec![1]],
        runs,
        folds: None,
    }
}

/// The language of the plugin, with a grammar.
fn language() -> Language {
    Language {
        extensions: vec!["data".into()],
        grammar: Some(Grammar {
            module: "grammar.wasm".into(),
            highlights: "highlights.scm".into(),
            folds: None,
        }),
        ..testing::language("data")
    }
}

fn register(desk: &Desk, cx: &mut TestAppContext) {
    let plugin = testing::plugin("acme.data", vec![language().into()]);
    desk.calls
        .registry()
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
    desk.settle(cx);
}

/// Every name has a colour of its own; the name behind the colour of every character, `.` for none.
struct Names;

impl HighlightStyleResolver for Names {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let hue = match name {
            "keyword" => 0.1,
            "number" => 0.2,
            _ => return None,
        };
        Some(HighlightStyle {
            color: Some(hsla(hue, 1., 0.5, 1.)),
            ..HighlightStyle::default()
        })
    }
}

fn painted(desk: &Desk, cx: &TestAppContext) -> String {
    let editor = desk.editor(FILE, cx);
    cx.read(|cx| {
        let editor = editor.read(cx);
        let text = editor.text().to_string();
        let styles =
            |highlighter: &dyn InputHighlighter| highlighter.styles(&(0..text.len()), &Names);
        let styles = editor.read_highlighter(styles).unwrap_or_default();
        let mut painted = String::new();
        for (range, style) in styles {
            let mark = match style.color.map(|color| (color.h * 10.).round() as u32) {
                Some(1) => 'k',
                Some(2) => 'n',
                _ => '.',
            };
            painted.extend(
                text[range]
                    .chars()
                    .map(|it| if it == '\n' { '\n' } else { mark }),
            );
        }
        painted
    })
}

fn open(cx: &mut TestAppContext) -> (Desk, StandIn) {
    let grammars = StandIn::default();
    let desk = desk::open_with(&[(FILE, b"abc 12\n")], Some(Arc::new(grammars.clone())), cx);
    register(&desk, cx);
    desk.open_file(FILE, cx);
    (desk, grammars)
}

/// Puts the caret at `at` and types.
fn type_at(desk: &Desk, at: usize, text: &str, cx: &mut TestAppContext) {
    desk.edit(
        FILE,
        |editor, _, cx| editor.set_selected_range(at..at, cx),
        cx,
    );
    desk.type_text(text, cx);
}

/// PL-11, AR-4: the document is coloured when the grammar answers; typing does not wait for it, the colours it
/// had move with the text, the answer to a text is moved by what was typed after it, the next text goes with
/// the edits since.
#[gpui_kit::test]
fn pl11_ar4_the_colours_come_when_the_grammar_answers_and_typing_never_waits(
    cx: &mut TestAppContext,
) {
    let (desk, grammars) = open(cx);
    assert_eq!(grammars.counts(), (1, 1), "a session for the document");
    let asked = grammars.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0],
        (Vec::new(), "abc 12\n".to_owned()),
        "a new text, whole"
    );
    assert_eq!(
        painted(&desk, cx),
        "......\n",
        "no colours before the answer"
    );

    grammars.answer(&desk, cx);
    assert_eq!(painted(&desk, cx), "kkk.nn\n");
    assert!(grammars.asked().is_empty());

    // Typed while no answer comes: the text changes at once, the colours move with it.
    type_at(&desk, 4, "def 7 ", cx);
    assert_eq!(desk.text(FILE, cx), "abc def 7 12\n");
    assert_eq!(painted(&desk, cx), "kkk.......nn\n");
    let asked = grammars.asked();
    assert_eq!(asked.len(), 1, "one text at a time: {asked:?}");
    assert_eq!(asked[0].1, "abc def 7 12\n");
    type_at(&desk, 0, "x ", cx);
    assert_eq!(desk.text(FILE, cx), "x abc def 7 12\n");
    assert_eq!(painted(&desk, cx), "..kkk.......nn\n");
    assert_eq!(
        grammars.asked().len(),
        1,
        "the next text waits for the answer"
    );

    // The answer is for the text without `x `: it is moved by it.
    grammars.answer(&desk, cx);
    assert_eq!(painted(&desk, cx), "..kkk.kkk.n.nn\n");
    let asked = grammars.asked();
    assert_eq!(asked.len(), 1, "the edits since the last text");
    let edits = &asked[0].0;
    assert!(
        !edits.is_empty() && edits.iter().all(|edit| edit.start_byte < 2),
        "{edits:?}"
    );
    assert_eq!(asked[0].1, "x abc def 7 12\n");
    grammars.answer(&desk, cx);
    assert_eq!(painted(&desk, cx), "k.kkk.kkk.n.nn\n");
}

/// PL-11, REL-1: a grammar that fails leaves the text without colours; typing goes on and the grammar is not
/// asked again.
#[gpui_kit::test]
fn pl11_rel1_a_grammar_that_fails_leaves_the_document_without_colours(cx: &mut TestAppContext) {
    let (desk, grammars) = open(cx);
    grammars.answer(&desk, cx);
    type_at(&desk, 0, "q ", cx);
    grammars.fail(&desk, cx);
    assert_eq!(painted(&desk, cx), "........\n");
    type_at(&desk, 0, "w ", cx);
    assert_eq!(desk.text(FILE, cx), "w q abc 12\n");
    assert!(grammars.asked().is_empty(), "not asked again");
}

/// PL-11: a plugin registered again — a new version of its grammar — gives the document a new session, and the
/// one before ends; the plugin that goes takes the session and the colours with it.
#[gpui_kit::test]
fn pl11_a_plugin_registered_again_gives_a_new_session_and_one_that_goes_takes_it(
    cx: &mut TestAppContext,
) {
    let (desk, grammars) = open(cx);
    grammars.answer(&desk, cx);
    let registry = desk.calls.registry();
    registry.unregister("acme.data").unwrap();
    desk.settle(cx);
    assert_eq!(
        grammars.counts(),
        (1, 0),
        "the session went with the plugin"
    );
    assert_eq!(painted(&desk, cx), "", "plain text has no highlighter");

    register(&desk, cx);
    assert_eq!(grammars.counts(), (2, 1), "a new session");
    assert_eq!(grammars.asked()[0].0, [], "the text whole");
    grammars.answer(&desk, cx);
    assert_eq!(painted(&desk, cx), "kkk.nn\n");
}

//! The part with a grammar of the tests in the place of the one of a plugin: a word in capitals is a keyword, `#` begins a
//! comment, the lines between `{` and `}` fold. It checks what it is told: the edits have to make the text it gets of the one
//! it had, with the lines and the columns of both. The grammars in WASM are tested with the whole program
//! (`crates/app/tests/windows/grammars.rs`).

use std::{
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use rune::Runtime;
use rune_kit::syntax::Syntax;
use webcyclone_core::{
    ContributionId, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        languages::{Delimiters, DocumentSymbol, Grammar, Language},
    },
    testing::{language, plugin},
};

use super::{
    Colors, Grammars, Look, Session, Symbol, TextChange,
    coloring::{Answer, Coloring, Run, Whole},
    kinds::kind_of,
};
use crate::{
    editor::{
        code::{CONSTANT, DOC_COMMENT, TAG},
        tests::{done, front_text, id_of, open, window},
        text,
    },
    testing::{TestProject, press_keys, select, settle, type_text, wait_until},
    window::State,
};

/// The captures of the grammar of the tests.
const KEYWORD: u32 = 0;
const COMMENT: u32 = 1;

/// The colors of the lines that `regions` touch, and what folds of the blocks that have such a line.
fn read(text: &str, regions: &[Range<usize>]) -> Colors {
    let mut colors = Colors {
        captures: ["keyword.of_the_tests", "comment"]
            .map(str::to_owned)
            .into(),
        lists: vec![vec![KEYWORD], vec![COMMENT]],
        ..Colors::default()
    };
    let mut is_read = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let whole = start..start + line.len();
        start = whole.end;
        let mut touching = regions.iter();
        is_read.push(touching.any(|at| at.start <= whole.end && whole.start <= at.end));
        if is_read.last() == Some(&false) {
            continue;
        }
        match colors.regions.last_mut() {
            Some(last) if last.end == whole.start => last.end = whole.end,
            _ => colors.regions.push(whole.clone()),
        }
        let code = line.find('#').unwrap_or(line.len());
        let mut at = whole.start;
        for word in line[..code].split_inclusive(|letter: char| !letter.is_alphanumeric()) {
            let name = word.trim_end_matches(|letter: char| !letter.is_alphanumeric());
            if !name.is_empty() && name.chars().all(char::is_uppercase) {
                colors.runs.push((at, at + name.len(), KEYWORD));
            }
            at += word.len();
        }
        let comment = line[code..].trim_end();
        if !comment.is_empty() {
            let from = whole.start + code;
            colors.runs.push((from, from + comment.len(), COMMENT));
        }
    }
    let folds = folds_of(text).into_iter();
    colors.folds = Some(
        folds
            .filter(|(first, last)| is_read[*first..=*last].contains(&true))
            .collect(),
    );
    colors
}

/// The blocks of a text: from a line that ends with `{` to the one that begins with its `}`.
fn folds_of(text: &str) -> Vec<(usize, usize)> {
    let (mut open, mut folds) = (Vec::new(), Vec::new());
    for (number, line) in text.lines().enumerate() {
        if line.trim().starts_with('}')
            && let Some(first) = open.pop()
        {
            folds.push((first, number));
        }
        if line.trim().ends_with('{') {
            open.push(number);
        }
    }
    folds.sort_unstable();
    folds
}

/// What a grammar reads again after the edits: the lines of the edits, or everything when the blocks are others, as the tree
/// of the text is.
fn regions_after(before: &str, edits: &[TextChange], after: &str) -> Vec<Range<usize>> {
    let changed = told(before, edits, after);
    let moved = |line| edits.iter().fold(line, |line, edit| edit.moved_line(line));
    let folds = folds_of(before).into_iter();
    let folds: Vec<_> = folds
        .map(|(first, last)| (moved(first), moved(last)))
        .collect();
    let starts = |folds: &[(usize, usize)]| folds.iter().map(|fold| fold.0).collect::<Vec<_>>();
    match starts(&folds) == starts(&folds_of(after)) {
        true => changed,
        false => std::iter::once(0..after.len()).collect(),
    }
}

/// The place of a byte as a grammar counts it.
fn point(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at];
    let line = before.rfind('\n').map_or(0, |feed| feed + 1);
    (before.matches('\n').count(), at - line)
}

/// The text the grammar had, and after each edit how long it is and which bytes nobody told it of.
fn told(before: &str, edits: &[TextChange], after: &str) -> Vec<Range<usize>> {
    // The bytes of the edits are not in them, so the text between is not known; the lengths have to agree, and the first
    // edit and the last one have their lines and columns.
    let mut length = before.len();
    let mut changed: Vec<Range<usize>> = Vec::new();
    for edit in edits {
        assert!(edit.start_byte <= edit.old_end_byte && edit.old_end_byte <= length);
        length = length - edit.old_end_byte + edit.new_end_byte;
        for range in &mut changed {
            *range = edit.moved(range.start, false)..edit.moved(range.end, true);
        }
        changed.push(edit.start_byte..edit.new_end_byte);
    }
    assert_eq!(length, after.len(), "the edits make the text");
    if let Some(first) = edits.first() {
        assert_eq!(first.start, point(before, first.start_byte));
        assert_eq!(first.old_end, point(before, first.old_end_byte));
    }
    if let Some(last) = edits.last() {
        assert_eq!(last.new_end, point(after, last.new_end_byte));
    }
    changed
}

#[derive(Default)]
struct OfTheTests {
    /// The answers wait while somebody holds it.
    gate: door::Gate,
    /// What it was asked: the number of the edits and the text.
    asked: Mutex<Vec<(usize, String)>>,
    /// It knows the declarations and the pieces in other languages.
    looks: AtomicBool,
    /// It fails on a text with this word.
    fails_on: Mutex<Option<String>>,
    sessions: AtomicUsize,
}

/// A door that a test closes: who comes to it waits until it is open.
mod door {
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Gate(Mutex<Option<async_channel::Receiver<()>>>);

    impl Gate {
        /// Closed until what it gives is dropped.
        pub fn close(&self) -> async_channel::Sender<()> {
            let (open, closed) = async_channel::bounded(1);
            *self.0.lock().unwrap() = Some(closed);
            open
        }

        pub fn waiting(&self) -> impl Future<Output = ()> + Send + use<> {
            let closed = self.0.lock().unwrap().clone();
            async move {
                if let Some(closed) = closed {
                    let _ = closed.recv().await;
                }
            }
        }
    }
}

struct OfAText {
    of: Arc<OfTheTests>,
    text: Mutex<String>,
}

impl Drop for OfAText {
    fn drop(&mut self) {
        self.of.sessions.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Session for OfAText {
    fn color(
        &self,
        edits: Vec<TextChange>,
        text: String,
    ) -> BoxFuture<'static, Result<Colors, ApiError>> {
        let before = std::mem::replace(&mut *self.text.lock().unwrap(), text.clone());
        self.of
            .asked
            .lock()
            .unwrap()
            .push((edits.len(), text.clone()));
        let regions = match edits.is_empty() {
            true => std::iter::once(0..text.len()).collect(),
            false => regions_after(&before, &edits, &text),
        };
        let fails = self.of.fails_on.lock().unwrap().clone();
        let answer = match fails.is_some_and(|word| text.contains(&word)) {
            true => Err(ApiError::new(
                "grammar.too-slow",
                "",
                "it was stopped",
                "",
                "",
            )),
            false => Ok(read(&text, &regions)),
        };
        let gate = self.of.gate.waiting();
        Box::pin(async move {
            gate.await;
            answer
        })
    }

    fn looks(&self) -> bool {
        self.of.looks.load(Ordering::SeqCst)
    }

    /// A block is a declaration of the word before its `{`; what is between `<sql ` and `>` is written in SQL.
    fn look(&self) -> BoxFuture<'static, Result<Look, ApiError>> {
        let text = self.text.lock().unwrap().clone();
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        let folds = folds_of(&text).into_iter();
        let symbols = folds.map(|(first, last)| {
            let start = starts[first];
            let name = text[start..].find('{').unwrap();
            let name = start..start + text[start..start + name].trim_end().len();
            Symbol {
                kind: "definition.class".to_owned(),
                range: start..text[starts[last]..].find('}').unwrap() + starts[last] + 1,
                name,
            }
        });
        let pieces = text.match_indices("<sql ").map(|(at, mark)| {
            let start = at + mark.len();
            let end = text[start..]
                .find('>')
                .map_or(text.len(), |end| start + end);
            (start..end, "sql".to_owned())
        });
        let look = Look {
            symbols: symbols.collect(),
            pieces: pieces.collect(),
        };
        Box::pin(std::future::ready(Ok(look)))
    }
}

impl Grammars for Arc<OfTheTests> {
    fn open(&self, _: &str, _: ContributionId, language: &Language) -> Option<Arc<dyn Session>> {
        assert!(language.grammar.is_some());
        self.sessions.fetch_add(1, Ordering::SeqCst);
        Some(Arc::new(OfAText {
            of: self.clone(),
            text: Mutex::default(),
        }))
    }
}

/// The language of files `.data` of a plugin of the person.
fn data() -> Language {
    let pair = |open: &str, close: &str| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    Language {
        brackets: vec![pair("{", "}")],
        grammar: Some(Grammar {
            module: "grammar.wasm".into(),
            highlights: "highlights.scm".into(),
            folds: Some("folds.scm".into()),
            structure: None,
            injections: None,
        }),
        ..language("data")
    }
}

/// A window with a text in front, and the grammar for the plugins that come.
fn with_a_text(project: &TestProject, name: &str) -> (Runtime<State>, Arc<OfTheTests>) {
    let mut rt = window(project);
    let grammars = Arc::new(OfTheTests::default());
    rt.state.editor.parts.grammars.given = Some(Arc::new(grammars.clone()));
    open(&mut rt, name);
    (rt, grammars)
}

fn comes(rt: &Runtime<State>, language: Language) {
    let registry = &rt.state.project.as_ref().unwrap().registry;
    let plugin = plugin("acme.data", vec![language.into()]);
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
}

fn goes(rt: &Runtime<State>) {
    let registry = &rt.state.project.as_ref().unwrap().registry;
    registry.unregister("acme.data").unwrap();
}

/// The words of the text in front with their colors.
fn colors(s: &State) -> Vec<(String, Syntax)> {
    let tab = s.editor.front().expect("a text");
    let runs = tab.parts.grammars.runs().iter();
    // A lexer of Rune gives a word with the blanks after it.
    let word = |run: &Run| tab.snapshot[run.start..run.end].trim_end().to_owned();
    runs.map(|run| (word(run), run.kind)).collect()
}

/// Waits for the grammar to have read the text as it is.
fn until_read(rt: &mut Runtime<State>) {
    wait_until(rt, "the grammar has read the text", |s| {
        let tab = s.editor.front().expect("a text");
        let own = tab.parts.grammars.0.as_ref();
        own.is_some_and(|text| {
            let whole = 0..tab.snapshot.len();
            let answer = Answer::of(read(&tab.snapshot, &[whole]), &tab.snapshot);
            text.asking.is_none()
                && Arc::ptr_eq(text.coloring.text(), &tab.snapshot)
                && text.coloring.runs() == answer.runs()
        })
    });
}

fn word(text: &str, kind: Syntax) -> (String, Syntax) {
    (text.to_owned(), kind)
}

/// PL-11: a file that is open gets the language and the colors when the plugin comes, keeps them while it is edited, and is
/// a plain text again when the plugin goes; the grammar ends with it.
#[test]
fn pl11_a_text_has_the_colors_of_the_plugin_that_is_there() {
    let project = TestProject::new()
        .file("a.data", "ONE two # three\n")
        .file("b.ts", "let a;\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    settle(&mut rt, 3);
    let language = |rt: &Runtime<State>| rt.state.editor.front().unwrap().language.clone();
    assert_eq!(language(&rt), "plaintext");
    comes(&rt, data());
    until_read(&mut rt);
    assert_eq!(language(&rt), "data");
    let expected = [
        word("ONE", Syntax::Keyword),
        word("# three", Syntax::Comment),
    ];
    assert_eq!(colors(&rt.state), expected);
    let painted = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        super::highlights(&rt.state, tab).len()
    };
    assert_eq!(painted(&rt), 2);

    select(&mut rt, 4..7);
    type_text(&mut rt, "TWO");
    until_read(&mut rt);
    assert_eq!(front_text(&rt), "ONE TWO # three\n");
    assert_eq!(colors(&rt.state)[1], word("TWO", Syntax::Keyword));
    let edits: Vec<usize> = {
        let asked = grammars.asked.lock().unwrap();
        asked.iter().map(|(edits, _)| *edits).collect()
    };
    assert_eq!(edits[0], 0, "a new text");
    assert!(edits[1..].iter().all(|edits| *edits > 0), "{edits:?}");

    // Another file is in front: the one behind it hears of the plugin that goes too.
    open(&mut rt, "b.ts");
    assert_eq!(painted(&rt), 0);
    assert_eq!(grammars.sessions.load(Ordering::SeqCst), 1);
    goes(&rt);
    wait_until(&mut rt, "it is a plain text", |s| {
        let mut tabs = s.editor.tabs.iter();
        tabs.any(|tab| tab.name == "a.data" && tab.language == "plaintext")
    });
    let ended = grammars.clone();
    wait_until(&mut rt, "its grammar ended", move |_| {
        ended.sessions.load(Ordering::SeqCst) == 0
    });
    open(&mut rt, "a.data");
    settle(&mut rt, 3);
    assert_eq!((painted(&rt), colors(&rt.state).len()), (0, 0));
}

/// AR-4: a key never waits for the grammar: the colors it gave go with the text, what is typed meanwhile is told at once
/// when it is done, and an answer to an older text is moved by the edits since.
#[test]
fn pl11_ar4_the_colors_go_with_the_text_while_the_grammar_reads() {
    let project = TestProject::new().file("a.data", "one\nTWO # x\nTHREE\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    comes(&rt, data());
    until_read(&mut rt);

    let asked = |grammars: &OfTheTests| grammars.asked.lock().unwrap().len();
    let before = asked(&grammars) + 1;
    let door = grammars.gate.close();
    select(&mut rt, 0..3);
    type_text(&mut rt, "A");
    let first = grammars.clone();
    wait_until(&mut rt, "the grammar reads", move |_| {
        asked(&first) == before
    });
    type_text(&mut rt, "B");
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "C é");
    settle(&mut rt, 3);
    assert_eq!(front_text(&rt), "AB\nC é\nTWO # x\nTHREE\n");
    let expected = [
        word("TWO", Syntax::Keyword),
        word("# x", Syntax::Comment),
        word("THREE", Syntax::Keyword),
    ];
    assert_eq!(colors(&rt.state), expected, "the ones there were");
    assert_eq!(asked(&grammars), before, "one question at a time");

    drop(door);
    until_read(&mut rt);
    assert_eq!(asked(&grammars), before + 1, "all of it in one question");
    let found = colors(&rt.state);
    assert_eq!(
        found[..2],
        [word("AB", Syntax::Keyword), word("C", Syntax::Keyword)]
    );
    assert_eq!(found[2..], expected);
}

/// REL-1: a grammar that fails leaves the text without colors, and the text is edited as before; it is not asked again.
#[test]
fn pl11_rel1_a_grammar_that_fails_leaves_the_text() {
    let text = "ONE {\n  a\n}\nb\n    c\n    d\n";
    let project = TestProject::new().file("a.data", text);
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    *grammars.fails_on.lock().unwrap() = Some("BAD".into());
    comes(&rt, data());
    until_read(&mut rt);
    let folds = |s: &State| -> Vec<(usize, usize)> {
        let regions = s.editor.front_folding().regions().iter();
        regions.map(|region| (region.first, region.last)).collect()
    };
    assert_eq!(folds(&rt.state), [(0, 2)], "as the grammar says");
    select(&mut rt, 0..3);
    type_text(&mut rt, "BAD");
    let ended = grammars.clone();
    wait_until(&mut rt, "the grammar ended", move |_| {
        ended.sessions.load(Ordering::SeqCst) == 0
    });
    assert!(colors(&rt.state).is_empty());
    wait_until(&mut rt, "the lines say what folds", move |s| {
        folds(s) == [(0, 1), (3, 5)]
    });
    let asked = grammars.asked.lock().unwrap().len();
    type_text(&mut rt, " GOOD");
    settle(&mut rt, 5);
    assert_eq!(front_text(&rt), text.replacen("ONE", "BAD GOOD", 1));
    assert_eq!(grammars.asked.lock().unwrap().len(), asked);
}

/// PL-11, ED-4: what the grammar says folds, and the closing bracket is seen behind the placeholder; what is folded stays so
/// while the text around it changes.
#[test]
fn pl11_ed4_the_lines_fold_as_the_grammar_says() {
    let project = TestProject::new().file("a.data", "x\nONE {\n  a\n\n    b\n} c\nd\n");
    let (mut rt, _) = with_a_text(&project, "a.data");
    comes(&rt, data());
    until_read(&mut rt);
    let end = "x\nONE {".len();
    select(&mut rt, end..end);
    done(&mut rt, "editor.fold");
    let hidden = |rt: &Runtime<State>| -> Vec<String> {
        let tab = rt.state.editor.front().unwrap();
        let folds = tab.parts.code_view.folding.folds().all().into_iter();
        folds
            .map(|fold| tab.snapshot[fold.hidden].to_owned())
            .collect()
    };
    let inside = "\n  a\n\n    b\n";
    assert_eq!(hidden(&rt), [inside]);
    select(&mut rt, 0..1);
    type_text(&mut rt, "NEW");
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "LINE");
    until_read(&mut rt);
    settle(&mut rt, 20);
    assert_eq!(hidden(&rt), [inside]);
    assert!(front_text(&rt).starts_with("NEW\nLINE\nONE {\n"));
}

/// PL-11, ED-2: a bracket in a comment is no pair of one in the code: the grammar says which are comments, and the signs of
/// the language do until it has read the text.
#[test]
fn pl11_ed2_the_brackets_of_a_language_have_their_pairs() {
    let project = TestProject::new().file("a.data", "ONE { # }\n  a\n} // {\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    let door = grammars.gate.close();
    // Its own comments are others than the ones that its grammar knows.
    comes(
        &rt,
        Language {
            comment: Some("//".into()),
            ..data()
        },
    );
    wait_until(&mut rt, "the language", |s| {
        s.editor.front().unwrap().language == "data"
    });
    let pair = |s: &State| {
        let tab = s.editor.front().unwrap();
        let structure = tab.structure()?;
        let (open, close) = structure.pair_at("ONE ".len())?;
        Some((open.start, close.start, structure.is_by_a_grammar))
    };
    wait_until(&mut rt, "by the signs", move |s| {
        pair(s) == Some((4, 8, false))
    });
    drop(door);
    let close = "ONE { # }\n  a\n".len();
    wait_until(&mut rt, "by the grammar", move |s| {
        pair(s) == Some((4, close, true))
    });
    select(&mut rt, 4..4);
    done(&mut rt, "editor.match-brace");
    let behind = close + 1;
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, behind);
}

/// PL-11: what a text declares is what the windows ask for, once the grammar has looked at it: a question right after a key
/// waits for the answer about that version.
#[test]
fn pl11_the_windows_hear_what_a_text_declares() {
    let project = TestProject::new().file("a.data", "ONE {\ntwo {\n}\n}\nx\nthree {\n}\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    grammars.looks.store(true, Ordering::SeqCst);
    comes(&rt, data());
    until_read(&mut rt);
    let asked = |rt: &Runtime<State>| {
        let calls = rt.state.project.as_ref().unwrap().calls.clone();
        let record = rt.state.editor.front().unwrap().record();
        let call = calls.document_symbols(&record).expect("a provider");
        let runtime = rt.state.project.as_ref().unwrap().runtime.clone();
        let (say, answer) = async_channel::bounded(1);
        runtime.spawn(Box::pin(async move {
            let _ = say.send(call.await).await;
        }));
        answer
    };
    type Symbols = Result<Option<webcyclone_core::Answer<Vec<DocumentSymbol>>>, ApiError>;
    let names = |rt: &mut Runtime<State>, answer: async_channel::Receiver<Symbols>| {
        let mut found: Option<Symbols> = None;
        for _ in 0..2000 {
            rt.frame(1. / 60.);
            if let Ok(symbols) = answer.try_recv() {
                found = Some(symbols);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let symbols = found.expect("an answer").expect("no error");
        let symbols = symbols.expect("a provider with symbols").value.into_iter();
        let symbols = symbols.map(|one| (one.name, one.depth, one.range.end.line));
        symbols.collect::<Vec<_>>()
    };
    let one = |name: &str, depth, last| (name.to_owned(), depth, last);
    let question = asked(&rt);
    let expected = [one("ONE", 0, 3), one("two", 1, 2), one("three", 0, 6)];
    assert_eq!(names(&mut rt, question), expected);
    select(&mut rt, 0..3);
    type_text(&mut rt, "NEW");
    let question = asked(&rt);
    assert_eq!(names(&mut rt, question)[0], one("NEW", 0, 3));
}

/// PL-11, L45: a piece that the grammar names a language for has the colors of that language, and they go with the text.
#[test]
fn pl11_l45_a_piece_in_another_language_has_its_colors() {
    let project = TestProject::new().file("a.data", "ONE <sql select A from b> TWO\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    grammars.looks.store(true, Ordering::SeqCst);
    comes(&rt, data());
    let keyword = |word: &str| (word.to_owned(), Syntax::Keyword);
    let is =
        |word: &'static str| move |s: &State| colors(s).contains(&(word.into(), Syntax::Keyword));
    wait_until(&mut rt, "the colors of SQL", is("select"));
    let found = colors(&rt.state);
    assert_eq!(found[0], keyword("ONE"));
    assert_eq!(found.last(), Some(&keyword("TWO")));
    assert!(
        !found.contains(&keyword("A")),
        "a keyword of the grammar around it"
    );
    let structure = rt.state.editor.front().unwrap().parts.grammars.known();
    assert_eq!(
        structure,
        Some(Vec::new()),
        "the strings are the ones of the grammar"
    );
    select(&mut rt, 0..0);
    type_text(&mut rt, "x ");
    assert!(
        colors(&rt.state).contains(&keyword("select")),
        "it goes with the text"
    );
    let at = front_text(&rt).find("select").unwrap();
    select(&mut rt, at..at + 6);
    type_text(&mut rt, "delete");
    wait_until(&mut rt, "the colors of the new words", is("delete"));
}

/// PL-11: both halves of a text in two groups have the colors.
#[test]
fn pl11_a_text_in_two_groups_has_its_colors_in_both() {
    let project = TestProject::new().file("a.data", "ONE\n");
    let (mut rt, grammars) = with_a_text(&project, "a.data");
    comes(&rt, data());
    until_read(&mut rt);
    let first = id_of(&rt, "a.data");
    done(&mut rt, "editor.split-right");
    until_read(&mut rt);
    let second = rt.state.editor.front().unwrap().id;
    assert_ne!(first, second);
    type_text(&mut rt, "TWO ");
    until_read(&mut rt);
    let of = move |s: &State| {
        [first, second].map(|id| s.editor.tab(id).unwrap().parts.grammars.runs().len())
    };
    wait_until(&mut rt, "the other half follows", move |s| of(s) == [2, 2]);
    assert_eq!(grammars.sessions.load(Ordering::SeqCst), 2);
}

/// PL-11: whatever is typed while the grammar reads, the colors and the folds are in the end the ones of the text read whole.
#[test]
fn pl11_edits_and_late_answers_end_with_the_colors_of_the_text() {
    let pieces = [
        "A", "B {\n", "}\n", "# é", "\n", " ", "word ", "ДА", "{\n}\n",
    ];
    for seed in 1..=60_u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        let mut now = "ONE {\n  two # x\n}\nTHREE\n".to_owned();
        let mut coloring = Coloring::new(now.as_str().into());
        // What the grammar reads: the text it had, the edits and the text it was given.
        let mut had = String::new();
        let mut reads: Option<(Vec<TextChange>, Arc<str>)> = coloring.request();
        for step in 0..80 {
            if step < 60 && next(3) > 0 {
                let place = |at: usize| now.floor_char_boundary(at);
                let start = place(next(now.len() + 1));
                let end = place((start + next(6)).min(now.len())).max(start);
                let piece = pieces[next(pieces.len())];
                let after = format!("{}{piece}{}", &now[..start], &now[end..]);
                if let Some(change) = text::change(&now, &after, (0, 0)) {
                    let change = TextChange::of(&change, &now, &after).expect("of these texts");
                    coloring.edited(change, after.as_str().into());
                }
                now = after;
                continue;
            }
            let Some((edits, whole)) = reads.take() else {
                reads = coloring.request();
                continue;
            };
            let regions = match edits.is_empty() {
                true => std::iter::once(0..whole.len()).collect(),
                false => regions_after(&had, &edits, &whole),
            };
            coloring.answered(Answer::of(read(&whole, &regions), &whole));
            had = whole.to_string();
        }
        let whole = 0..now.len();
        let answer = Answer::of(read(&now, &[whole]), &now);
        assert_eq!(coloring.runs(), answer.runs(), "{seed}: {now:?}");
        assert_eq!(coloring.folds(), Some(&*folds_of(&now)), "{seed}: {now:?}");
    }
}

/// PL-11: the answer about a text that was replaced while the grammar read it says nothing of the new one, which is asked
/// about as a whole.
#[test]
fn pl11_an_answer_about_a_replaced_text_says_nothing() {
    let old = "ONE {\n  TWO # x\n}\n";
    let mut coloring = Coloring::new(old.into());
    assert!(coloring.request().is_some());
    coloring.replaced("é".into());
    assert!(coloring.request().is_none(), "it still reads the old one");
    let whole = 0..old.len();
    assert!(!coloring.answered(Answer::of(read(old, &[whole]), old)));
    assert!(coloring.runs().is_empty() && coloring.folds().is_none());
    let (edits, text) = coloring.request().expect("the new text");
    assert_eq!((edits.len(), &*text), (0, "é"));
}

/// PL-11, ED-4: a block that an edit puts on one line folds no more at once, not when the grammar has read it.
#[test]
fn pl11_ed4_a_block_on_one_line_folds_no_more() {
    let (before, after) = ("ONE {\n}\nTWO {\n}\n", "ONE {}\nTWO {\n}\n");
    let mut coloring = Coloring::new(before.into());
    assert!(coloring.request().is_some());
    let whole = 0..before.len();
    coloring.answered(Answer::of(read(before, &[whole]), before));
    assert_eq!(coloring.folds(), Some(&[(0, 1), (2, 3)][..]));
    let change = text::change(before, after, (0, 0)).expect("an edit");
    let change = TextChange::of(&change, before, after).expect("of these texts");
    coloring.edited(change, after.into());
    assert_eq!(coloring.folds(), Some(&[(1, 2)][..]));
}

/// PL-11, ED-2: the code inside of a string is code again: its brackets have their pairs, the ones of a string in it do not.
#[test]
fn pl11_ed2_the_code_in_a_string_is_no_part_of_it() {
    let of = |captures: &[&str]| {
        let colors = Colors {
            captures: captures.iter().map(|name| (*name).to_owned()).collect(),
            lists: vec![(0..).take(captures.len()).collect()],
            runs: vec![(0, 1, 0)],
            ..Colors::default()
        };
        Answer::of(colors, "{").runs()[0].of
    };
    let bracket = "punctuation.bracket";
    assert_eq!(of(&["string.quoted", bracket]), Some(Whole::String));
    assert_eq!(of(&["comment", bracket]), Some(Whole::Comment));
    for code in ["embedded", "interpolation.begin", "none"] {
        assert_eq!(of(&["string", code, bracket]), None, "{code}");
        let inner = of(&["string", code, "string"]);
        assert_eq!(inner, Some(Whole::String), "{code}");
    }
}

/// REL-1: the answer is of code of somebody else: a run inside of a letter, past the end or of a list that is not there does
/// no harm.
#[test]
fn pl11_rel1_an_answer_that_does_not_fit_the_text() {
    let text = "é b";
    let colors = Colors {
        captures: ["string", "nothing"].map(str::to_owned).into(),
        lists: vec![vec![0], vec![1], vec![0, 1], vec![7]],
        runs: vec![
            (0, 1, 0),
            (1, 2, 0),
            (0, 3, 2),
            (3, 90, 0),
            (3, 4, 1),
            (3, 4, 3),
            (3, 4, 9),
        ],
        ..Colors::default()
    };
    let run = |start, end| Run {
        start,
        end,
        kind: Syntax::String,
        of: Some(Whole::String),
    };
    let answer = Answer::of(colors, text);
    assert_eq!(answer.runs(), [run(0, 2), run(0, 3), run(3, 4)]);
}

/// UI-12: the captures of the queries of the published grammars have the colors that the same words have in the languages of
/// the program; the last part of a name says less than the ones before it.
#[test]
fn pl11_ui12_the_captures_have_the_kinds_of_the_scheme() {
    for (capture, kind) in [
        ("keyword", Some(Syntax::Keyword)),
        ("keyword.control.import", Some(Syntax::Keyword)),
        ("constant", Some(CONSTANT)),
        ("constant.builtin", Some(Syntax::Keyword)),
        ("constant.builtin.boolean", Some(Syntax::Keyword)),
        ("constant.numeric.integer", Some(Syntax::Number)),
        ("string", Some(Syntax::String)),
        ("string.escape", Some(Syntax::Keyword)),
        ("string.special", Some(Syntax::String)),
        ("string.special.key", Some(Syntax::Property)),
        ("string.regexp", Some(Syntax::Regex)),
        ("comment.line", Some(Syntax::Comment)),
        ("comment.documentation", Some(DOC_COMMENT)),
        ("function.method.call", Some(Syntax::Function)),
        ("variable", Some(Syntax::Variable)),
        ("variable.parameter", Some(Syntax::Parameter)),
        ("type.builtin", Some(Syntax::Keyword)),
        ("type.definition", Some(Syntax::Type)),
        ("tag", Some(TAG)),
        ("tag.attribute", Some(Syntax::Attribute)),
        ("punctuation.bracket", Some(Syntax::Punctuation)),
        ("markup.heading.1", Some(Syntax::Heading)),
        ("spell", None),
        ("_private", None),
        ("", None),
    ] {
        assert_eq!(kind_of(capture), kind, "{capture}");
    }
}

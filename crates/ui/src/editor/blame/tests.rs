//! G16, G17 (docs/decisions/0198): the column and the words are drawn from one answer of a sample provider; what comes of
//! `git blame` is tested in the plugin git.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use rune::Runtime;
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        text::{Position, Range},
        vcs::{FileBase, VcsEvent},
        vcs_handler::VcsHandler,
    },
};

use super::{
    super::{code_view, grey},
    column::{column_key, line_key},
    inline::{Part, inline_key},
    lines::Blamed,
    *,
};
use crate::testing::{
    TestProject, click, element, focused, headless, open_file, press_keys, rect, settle, type_text,
    until_open, wait_until,
};

const SHOW: &str = "samplevcs.show-commit";
const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";
const CODE: &str = "function a() {\n  one();\n}\ntwo();\n";
/// 2026-12-20 and 2026-12-24, at noon in UTC.
const OLD: i64 = 1_797_768_000;
const NEW: i64 = 1_798_113_600;

/// Two commits: the first three lines and the fifth one are of the old one.
fn annotations() -> Vec<Annotation> {
    let of = |first: u32, end: u32, revision: &str, author: &str, time, summary: &str| Annotation {
        lines: Range {
            start: Position {
                line: first,
                character: 0,
            },
            end: Position {
                line: end,
                character: 0,
            },
        },
        revision: revision.into(),
        author: author.into(),
        time,
        summary: summary.into(),
    };
    vec![
        of(0, 3, "aaa1", "Anna", OLD, "The first one"),
        of(3, 4, "bbb2", "Boris", NEW, "The fourth line"),
        of(4, 5, "aaa1", "Anna", OLD, "The first one"),
    ]
}

/// A provider with one file, which counts what it is asked.
#[derive(Clone, Default)]
struct Sample {
    log: Arc<Mutex<Vec<String>>>,
    fails: Arc<AtomicBool>,
}

impl Sample {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn asked(&self) -> usize {
        let log = self.log.lock().unwrap();
        log.iter().filter(|line| line.starts_with("blame")).count()
    }

    fn register(&self, rt: &Runtime<State>) {
        let provider = VcsProvider {
            annotation_command: Some(SHOW.into()),
            ..webcyclone_core::testing::vcs_provider("samplevcs.repository")
        };
        let command =
            webcyclone_core::testing::text_command(SHOW, &[("path", true), ("revision", true)]);
        let plugin = Plugin {
            handlers: Handlers {
                command_handler: Some(Arc::new(self.clone())),
                vcs_handler: Some(Arc::new(self.clone())),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("samplevcs", vec![provider.into(), command.into()])
        };
        let project = rt.state.project.as_ref().unwrap();
        let registered = project.registry.register(plugin, TrustLevel::BuiltIn);
        registered.unwrap();
    }
}

impl VcsHandler for Sample {
    fn base(&self, _: String, path: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        let content = match path.as_str() {
            "a.txt" => Some(TEXT),
            "code.ts" => Some(CODE),
            _ => None,
        };
        let base = content.map(|content| FileBase {
            content: content.into(),
            revision: "bbb2".into(),
        });
        Box::pin(async { Ok(base) })
    }

    fn annotations(
        &self,
        _: String,
        path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        self.log.lock().unwrap().push(format!("blame {path}"));
        let fails = self.fails.load(Ordering::SeqCst);
        Box::pin(async move {
            match fails {
                true => Err(no_editor("the sample")),
                false => Ok(annotations()),
            }
        })
    }

    fn event(&self, _: String, _: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

impl CommandHandler for Sample {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let args = args.into_iter().map(|argument| match argument.value {
            Value::Text(text) => format!(" {}={text}", argument.name),
            other => format!(" {}={other:?}", argument.name),
        });
        let line = format!("{command}{}", args.collect::<String>());
        self.log.lock().unwrap().push(line);
        Box::pin(async { Ok(()) })
    }
}

/// A window with `a.txt`, which the provider knows, in front.
fn window(sample: &Sample) -> (TestProject, Runtime<State>) {
    window_with(sample, "")
}

/// The same with these settings of the person.
fn window_with(sample: &Sample, settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .settings(settings)
        .file("a.txt", TEXT)
        .file("code.ts", CODE)
        .file("new.txt", "new\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    sample.register(&rt);
    open_file(&mut rt, "a.txt");
    wait_until(&mut rt, "the base", |s| {
        s.editor.front().is_some_and(|tab| tab.changes.has_base())
    });
    (project, rt)
}

fn front(rt: &Runtime<State>) -> u64 {
    rt.state.editor.front.unwrap()
}

/// What the words after the line of the caret say.
fn words(rt: &Runtime<State>) -> Option<String> {
    let label = element_of(rt, &inline_key(front(rt)))?;
    let (_, by) = label.split_once(": ").unwrap();
    Some(by.to_owned())
}

fn element_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    let elements = rt.elements().into_iter();
    let mut found = elements.filter(|element| element.key.as_deref() == Some(key));
    found.next()?.label
}

fn until_blamed(rt: &mut Runtime<State>) {
    wait_until(rt, "who changed the lines", |s| {
        s.editor.front().unwrap().parts.blame.blamed().is_some()
    });
    settle(rt, 2);
}

fn run(rt: &mut Runtime<State>, command: &'static str) {
    rt.update(move |s, tx| drop(crate::window::run_command(s, command, Vec::new(), tx)));
    settle(rt, 2);
}

/// G16: the lines of a base have the commit of their run, a line after the last run has none; the newest commit has the
/// strongest ground.
#[test]
fn g16_git6_the_commit_of_a_line_of_the_base() {
    let blamed = Blamed::of(annotations());
    let of = |line| blamed.at(line).map(|commit| commit.revision.as_str());
    let lines = [0, 2, 3, 4, 5].map(of);
    assert_eq!(
        lines,
        [Some("aaa1"), Some("aaa1"), Some("bbb2"), Some("aaa1"), None]
    );
    let newness = [0, 3].map(|line| blamed.at(line).unwrap().newness);
    assert_eq!(newness, [0., 1.]);
    assert_eq!(blamed.authors(0..5), ["Anna", "Boris"]);
    assert_eq!(blamed.authors(3..4), ["Boris"]);
    assert!(blamed.authors(7..9).is_empty());
    // The one of the most lines, not the one of the first line.
    let mut later = annotations().split_off(1);
    later[1].lines.end.line = 9;
    assert_eq!(Blamed::of(later).authors(3..9), ["Anna", "Boris"]);
    assert!(Blamed::default().at(0).is_none());
    let only = Blamed::of(annotations().split_off(2));
    assert_eq!(only.at(4).unwrap().newness, 1., "the only one is new");
}

/// G17, UI-22: the words are the author, the time and the first line of the message; without a message nothing stands for
/// it.
#[test]
fn g17_ui22_the_words_of_a_commit() {
    let mut commit = Blamed::of(annotations()).at(3).unwrap().clone();
    commit.time = "15:00".into();
    assert_eq!(commit.inline(), "Boris, 24.12.2026 15:00 • The fourth line");
    let parts: Vec<Part> = commit
        .inline_parts()
        .iter()
        .map(|(part, _)| *part)
        .collect();
    use Part::{Author, Between, Summary, When};
    assert_eq!(parts, [Author, Between, When, Between, Summary]);
    commit.summary.clear();
    assert_eq!(commit.inline(), "Boris, 24.12.2026 15:00");
    commit.author = "A name that is much too long for the column".into();
    assert_eq!(
        commit.short(Shows::default()),
        "24.12.2026 A name that is much…"
    );
}

/// G16, GT-126: the command shows the date and the author before the numbers of the lines and hides them; a line that was
/// changed has nobody; a press shows the commit.
#[test]
fn g16_gt126_the_column_of_the_authors() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    let id = front(&rt);
    let text = crate::editor::view::text_key(id);
    let before = rect(&rt, &text)[0];
    run(&mut rt, ANNOTATE);
    until_blamed(&mut rt);
    let label = |rt: &Runtime<State>, line| element_of(rt, &line_key(line));
    assert!(
        label(&rt, 0).unwrap().contains("Anna"),
        "{:?}",
        label(&rt, 0)
    );
    assert!(label(&rt, 3).unwrap().contains("Boris"));
    assert!(label(&rt, 5).is_none(), "after the last line of the base");
    let column = rect(&rt, &column_key(id));
    assert!((rect(&rt, &text)[0] - before - column[2]).abs() < 1.);
    // The ground of the newer commit is the stronger one.
    sample.take();
    click(&mut rt, &line_key(3));
    wait_until(&mut rt, "the commit", {
        let log = sample.log.clone();
        move |_| !log.lock().unwrap().is_empty()
    });
    assert_eq!(
        sample.take(),
        ["samplevcs.show-commit path=a.txt revision=bbb2"]
    );

    // A new line in the middle has nobody, and the ones below keep theirs, at once.
    press_keys(&mut rt, "cmd-home down");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 1);
    assert!(label(&rt, 0).unwrap().contains("Anna"));
    assert!(label(&rt, 2).is_none() || label(&rt, 1).is_none());
    assert!(label(&rt, 4).unwrap().contains("Boris"));

    run(&mut rt, ANNOTATE);
    assert!(rt.find(&column_key(id)).is_none());
    assert_eq!(rect(&rt, &text)[0], before);
}

/// G16: what the provider cannot say is said to the person who asked for the column; the words of the line keep silent, and
/// nobody asks again until the column opens.
#[test]
fn g16_a_failure_is_said_to_who_asked() {
    let sample = Sample::default();
    sample.fails.store(true, Ordering::SeqCst);
    let (_project, mut rt) = window(&sample);
    let log = sample.log.clone();
    wait_until(&mut rt, "the question", move |_| {
        !log.lock().unwrap().is_empty()
    });
    settle(&mut rt, 20);
    let messages = |rt: &Runtime<State>| rt.state.shell.cards.commands.len();
    assert_eq!((sample.asked(), messages(&rt)), (1, 0));
    run(&mut rt, ANNOTATE);
    wait_until(&mut rt, "the message", |s| {
        s.shell.cards.commands.len() == 1
    });
    assert!(!rt.state.editor.front().unwrap().parts.blame.is_open);
    assert_eq!(sample.asked(), 2);
}

/// G17, UI-22: the words are of the line of the caret, in the editor with the focus, and go with the first letter.
#[test]
fn g17_ui22_the_words_after_the_line_of_the_caret() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    until_blamed(&mut rt);
    let id = front(&rt);
    assert!(words(&rt).unwrap().starts_with("Anna, 20.12.2026 "));
    let place = |rt: &Runtime<State>| rect(rt, &inline_key(id));
    let first = place(&rt);
    press_keys(&mut rt, "down down down");
    settle(&mut rt, 1);
    assert!(words(&rt).unwrap().ends_with(" • The fourth line"));
    let fourth = place(&rt);
    let height = rt.state.code_font.style_of(6).line_px();
    assert!((fourth[1] - first[1] - 3. * height).abs() < 1.);
    assert!(fourth[0] > first[0], "after a longer line");
    // A press shows the commit, and the caret stays.
    sample.take();
    let caret = rt.state.editor.front().unwrap().edit.focus;
    click(&mut rt, &inline_key(id));
    let log = sample.log.clone();
    wait_until(&mut rt, "the commit", move |_| {
        !log.lock().unwrap().is_empty()
    });
    assert_eq!(
        sample.take(),
        ["samplevcs.show-commit path=a.txt revision=bbb2"]
    );
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, caret);

    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    assert_eq!(words(&rt), None, "the line is not of the base any more");
    press_keys(&mut rt, "up");
    settle(&mut rt, 1);
    assert!(words(&rt).is_some());
    // Elsewhere is another place to look at.
    press_keys(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    assert_ne!(focused(&mut rt), None);
    assert_eq!(words(&rt), None, "the text has no focus");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(words(&rt).is_some());

    run(&mut rt, TOGGLE_INLINE);
    wait_until(&mut rt, "the setting", |s| {
        !is_on(&s.editor.link.as_ref().unwrap().settings, INLINE)
    });
    settle(&mut rt, 2);
    assert_eq!(words(&rt), None);
}

/// G17: the end of a line that begins a fold is in the fold: no words stand there.
#[test]
fn g17_the_words_are_not_behind_a_fold() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    open_file(&mut rt, "code.ts");
    until_blamed(&mut rt);
    assert!(words(&rt).is_some());
    run(&mut rt, "editor.toggle-fold");
    assert_eq!(words(&rt), None);
    run(&mut rt, "editor.toggle-fold");
    assert!(words(&rt).is_some());
}

/// G17: only for a file that is seen git is asked, not for each open one.
#[test]
fn g17_a_file_behind_is_asked_about_when_it_comes() {
    let sample = Sample::default();
    let (_project, mut rt) = window_with(&sample, "[editor]\ninline-blame = false\n");
    open_file(&mut rt, "new.txt");
    run(&mut rt, TOGGLE_INLINE);
    wait_until(&mut rt, "the setting", |s| {
        is_on(&s.editor.link.as_ref().unwrap().settings, INLINE)
    });
    settle(&mut rt, 30);
    assert_eq!(sample.asked(), 0);
    open_file(&mut rt, "a.txt");
    until_blamed(&mut rt);
    assert_eq!(sample.asked(), 1);
}

/// G17: a file that version control does not have has no words, and nobody is asked.
#[test]
fn g17_a_new_file_has_no_words() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    until_blamed(&mut rt);
    assert_eq!(sample.asked(), 1);
    open_file(&mut rt, "new.txt");
    settle(&mut rt, 30);
    assert_eq!((words(&rt), sample.asked()), (None, 1));
}

/// GT-128, GT-129, GT-131, GT-132, G13, G31: the menu of the column changes what it shows, and has the commands of the plugin git where that
/// plugin is there: they get the file and the revision of the line.
#[test]
fn g47_gt129_the_menu_of_the_column() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    let open = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find(&line_key(3)).expect("the line");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 2);
        let menu = rt.state.editor.parts.code_view.menu.as_ref();
        let lines = menu.expect("the menu").lines.iter();
        let items = lines.filter_map(|line| match line {
            code_view::menu::Line::Item(item) => Some(item.title.clone()),
            _ => None,
        });
        items.collect::<Vec<String>>()
    };
    let choose = |rt: &mut Runtime<State>, items: &[String], title: &str| {
        let at = items.iter().position(|item| item == title).expect(title);
        click(rt, &code_view::menu::item_key(at));
        settle(rt, 2);
    };
    run(&mut rt, ANNOTATE);
    until_blamed(&mut rt);
    let label = |rt: &Runtime<State>| {
        let elements = rt.elements().into_iter();
        let own = format!("{}/", element(rt, &line_key(3)).path);
        let mut inside = elements.filter(|element| element.path.starts_with(&own));
        inside.find_map(|element| element.text)
    };
    assert_eq!(label(&rt).as_deref(), Some("24.12.2026 Boris"));
    let items = open(&mut rt);
    assert!(
        !items.contains(&"Hide This Revision".to_owned()),
        "{items:?}"
    );
    choose(&mut rt, &items, "Revision");
    wait_until(&mut rt, "the revision", move |s| {
        let tab = s.editor.front().unwrap();
        tab.parts.blame.shows.has_revision
    });
    assert_eq!(label(&rt).as_deref(), Some("bbb2 24.12.2026 Boris"));
    let items = open(&mut rt);
    choose(&mut rt, &items, "Initials");
    wait_until(&mut rt, "the initials", move |s| {
        let tab = s.editor.front().unwrap();
        tab.parts.blame.shows.name == shows::Name::Initials
    });
    assert_eq!(label(&rt).as_deref(), Some("bbb2 24.12.2026 B"));

    let of_a_line = [
        column::DIFF,
        column::HIDE,
        column::OPEN_ISSUE,
        column::OPEN_PAGE,
    ]
    .map(|command| {
        let parameters = [("path", true), ("revision", true)];
        webcyclone_core::api::manifest::Contribution::from(webcyclone_core::testing::text_command(
            command,
            &parameters,
        ))
    });
    let plugin = Plugin {
        handlers: Handlers {
            command_handler: Some(Arc::new(sample.clone())),
            ..Handlers::default()
        },
        ..webcyclone_core::testing::plugin("git", of_a_line.into())
    };
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    settle(&mut rt, 2);
    sample.take();
    for (title, command) in [
        ("Show Diff", column::DIFF),
        ("Open the Issue in Browser", column::OPEN_ISSUE),
        ("View Commit in Browser", column::OPEN_PAGE),
        ("Hide This Revision", column::HIDE),
    ] {
        let items = open(&mut rt);
        choose(&mut rt, &items, title);
        let log = sample.log.clone();
        let expected = format!("{command} path=a.txt revision=bbb2");
        wait_until(&mut rt, "the command", move |_| {
            log.lock().unwrap().contains(&expected)
        });
    }
}

/// Offers the same to every question.
struct Offers;

impl grey::Source for Offers {
    fn ask(&self, _: grey::Asked) -> BoxFuture<'static, Result<Vec<String>, String>> {
        Box::pin(async { Ok(vec![" and more".to_owned()]) })
    }
}

/// L9, G17: grey text behind the caret stands where the words are: they come back when it goes.
#[test]
fn g17_l9_grey_text_has_the_place_of_the_words() {
    let sample = Sample::default();
    let (_project, mut rt) = window(&sample);
    until_blamed(&mut rt);
    rt.state.project.as_ref().unwrap().trust.set(true);
    rt.state.editor.parts.grey.source = Some(Arc::new(Offers));
    rt.update(|s, _| s.editor.front_mut().unwrap().edit.set_selection(3, 3));
    settle(&mut rt, 2);
    assert!(words(&rt).is_some());
    run(&mut rt, grey::SHOW);
    wait_until(&mut rt, "the suggestion", |s| {
        grey::is_in(s, s.editor.front().unwrap())
    });
    settle(&mut rt, 2);
    assert!(element_of(&rt, grey::FIRST_LINE).is_some());
    assert_eq!(words(&rt), None);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(element_of(&rt, grey::FIRST_LINE), None);
    assert!(words(&rt).is_some());
}

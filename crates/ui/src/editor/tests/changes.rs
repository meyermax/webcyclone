//! The tests of the marks of the changes (RS-2, GIT-1, docs/decisions/0054, 0163): ported from
//! `crates/app/tests/application/vcs.rs` of `main`. The provider is a sample whose bases the test gives; the core does
//! not know which one it talks to.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    Runtime as CoreRuntime, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        listeners::DocumentListener,
        themes::ColorRole,
        values::{Value, ValueKind},
        vcs::{Annotation, FileBase, FileState, FileStatus, VcsEvent, VcsProvider},
        vcs_handler::VcsHandler,
    },
    line_changes::{self, Group, Kind, LARGEST},
};

use super::{answer_of, open, typed, window};
use crate::{
    editor::{
        changes::{self, LONGEST_WAIT, PANEL_LINES, TYPING_PAUSE},
        changes_view::{self, PANEL, REVERT, RULER, RULER_MARKS, SHOW_DIFF, STRIP, bar_key},
        code_view::rows::Rows,
        plugin::{NEXT_CHANGE, PREVIOUS_CHANGE, REVERT_CHANGE, UNDO},
        view,
    },
    testing::{TestProject, click, element, headless, rect, settle, wait_until},
    window::State,
};

mod panel;

const PROVIDER: &str = "samplevcs.repository";
const DIFF: &str = "samplevcs.show-diff";

const NOTES: &str = "src/notes.txt";
const BASE: &str = "let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\nlet e = 5;\n";
/// A line added after the first one, the third one changed, the last one deleted.
const TEXT: &str = "let a = 1;\nlet added = 0;\nlet b = 2;\nlet c = 30;\nlet d = 4;\n";

/// What the provider has and what it was asked.
#[derive(Clone, Default)]
struct SampleVcs {
    bases: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// `base src/a.ts`, `samplevcs.show-diff path=src/a.ts line=3`.
    log: Arc<Mutex<Vec<String>>>,
    hangs: Arc<AtomicBool>,
}

impl SampleVcs {
    fn with(path: &str, base: impl Into<Vec<u8>>) -> Self {
        let vcs = Self::default();
        vcs.set_base(path, base);
        vcs
    }

    fn set_base(&self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.bases.lock().unwrap().insert(path.into(), bytes.into());
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// Registers it in the project of the window, with the command of Show Diff or without it.
    fn register(&self, rt: &Runtime<State>, with_diff: bool) {
        let mut contributions = vec![
            VcsProvider {
                diff_command: with_diff.then(|| DIFF.into()),
                ..webcyclone_core::testing::vcs_provider(PROVIDER)
            }
            .into(),
        ];
        if with_diff {
            let parameter = |name: &str, kind| Parameter {
                name: name.into(),
                kind,
                required: true,
            };
            let command = Command {
                id: DIFF.into(),
                title_key: "title".into(),
                condition: None,
                parameters: vec![
                    parameter("path", ValueKind::Text),
                    parameter("line", ValueKind::Integer),
                ],
            };
            contributions.push(command.into());
        }
        let plugin = Plugin {
            handlers: Handlers {
                command_handler: Some(Arc::new(self.clone())),
                vcs_handler: Some(Arc::new(self.clone())),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("samplevcs", contributions)
        };
        let project = rt.state.project.as_ref().expect("a project");
        project
            .registry
            .register(plugin, TrustLevel::BuiltIn)
            .expect("the provider");
    }
}

/// A plugin that has a copy of [`NOTES`] by the edits it hears: each is in the text that the ones before it left
/// (`documents.wit`).
#[derive(Clone)]
struct CopyOfTheText(Arc<Mutex<String>>);

impl CopyOfTheText {
    /// Listens from now on; the document has the text `text`.
    fn register(rt: &Runtime<State>, text: &str) -> Self {
        let copy = Self(Arc::new(Mutex::new(text.to_owned())));
        let listener = DocumentListener {
            languages: Vec::new(),
            selections: false,
        };
        let plugin = Plugin {
            handlers: Handlers {
                document_handler: Some(Arc::new(copy.clone())),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("copy", vec![listener.into()])
        };
        let project = rt.state.project.as_ref().expect("a project");
        project
            .registry
            .register(plugin, TrustLevel::BuiltIn)
            .expect("the listener");
        copy
    }
}

impl DocumentHandler for CopyOfTheText {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let DocumentEvent::Changed(change) = event {
            let mut text = self.0.lock().unwrap();
            for edit in change.edits.expect("the edits") {
                let place = |position| crate::editor::text::offset(&text, position);
                let range = place(edit.range.start)..place(edit.range.end);
                text.replace_range(range, &edit.new_text);
            }
        }
        Box::pin(async { Ok(()) })
    }
}

impl VcsHandler for SampleVcs {
    fn base(&self, _: String, path: String) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        self.log.lock().unwrap().push(format!("base {path}"));
        let hangs = self.hangs.load(Ordering::SeqCst);
        let content = self.bases.lock().unwrap().get(&path).cloned();
        Box::pin(async move {
            if hangs {
                std::future::pending::<()>().await;
            }
            Ok(content.map(|content| FileBase {
                content,
                revision: "c0ffee1".into(),
            }))
        })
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

impl CommandHandler for SampleVcs {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let args = args.into_iter().map(|argument| match argument.value {
            Value::Text(text) => format!(" {}={text}", argument.name),
            Value::Integer(number) => format!(" {}={number}", argument.name),
            other => format!(" {}={other:?}", argument.name),
        });
        let line = format!("{command}{}", args.collect::<String>());
        self.log.lock().unwrap().push(line);
        Box::pin(async { Ok(()) })
    }
}

type Shown = Vec<(Range<usize>, Kind)>;

fn shown_in(s: &State, path: &str) -> Shown {
    let tab = s.editor.named(path).expect("the tab");
    let groups = tab.changes.groups().iter();
    groups
        .map(|group| (group.new.clone(), group.kind()))
        .collect()
}

fn shown(rt: &Runtime<State>) -> Shown {
    shown_in(&rt.state, NOTES)
}

/// Frames until the marks of the document are these.
fn wait_for(rt: &mut Runtime<State>, path: &str, marks: &[(Range<usize>, Kind)]) {
    let what = format!("the marks of {path} are {marks:?}");
    wait_until(rt, &what, |s| shown_in(s, path) == marks);
    settle(rt, 2);
}

fn expected() -> Shown {
    vec![
        (1..2, Kind::Added),
        (3..4, Kind::Modified),
        (5..5, Kind::Deleted),
    ]
}

/// The project has [`NOTES`] with [`TEXT`], open; its base is [`BASE`].
fn started() -> (TestProject, Runtime<State>, SampleVcs) {
    let project = TestProject::new().file(NOTES, TEXT);
    let mut rt = window(&project);
    let vcs = SampleVcs::with(NOTES, BASE);
    vcs.register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &expected());
    (project, rt, vcs)
}

fn text_of(rt: &Runtime<State>) -> String {
    rt.state
        .editor
        .front()
        .expect("the tab")
        .snapshot
        .to_string()
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().expect("the tab").caret_line
}

fn select(rt: &mut Runtime<State>, range: Range<usize>) {
    rt.update(|s: &mut State, _| {
        let id = s.editor.front().expect("the tab").id;
        let tab = s.editor.tab_mut(id).expect("the tab");
        tab.edit.set_selection(range.start, range.end);
        s.editor.touched();
    });
    settle(rt, 1);
}

fn put_caret(rt: &mut Runtime<State>, line: usize) {
    let text = text_of(rt);
    let at = text.split_inclusive('\n').take(line).map(str::len).sum();
    select(rt, at..at);
}

fn is_there(rt: &Runtime<State>, key: &str) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// Runs a command and waits until the window did it.
fn command(rt: &mut Runtime<State>, command: &str) {
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let call = calls.run_command(command, Vec::new()).expect("a command");
    answer_of(rt, call).expect("the command");
    settle(rt, 2);
}

/// Whether the text of the document in front has the focus.
fn text_has_focus(rt: &Runtime<State>) -> bool {
    rt.state.editor.front().expect("the tab").edit.focused
}

/// GIT-1: the lines that differ from the base are marked in a strip before the numbers: a bar from the top of the first
/// line to the bottom of the last, a short mark between two lines for a deletion; a reader of the screen hears what
/// changed. The base is asked once. The strip is there without a change too: the numbers do not move by the first one.
#[test]
fn rs2_git1_the_changed_lines_are_marked_before_the_numbers() {
    let (_project, mut rt, vcs) = started();
    assert_eq!(vcs.take_log(), [format!("base {NOTES}")]);
    let tab = rt.state.editor.front().unwrap();
    let id = tab.id;
    let line = rt.state.code_font.style().line_px();
    let top = rect(&rt, &format!("editor-gutter-{id}"));
    let strip = rect(&rt, &format!("editor-changes-{id}"));
    assert_eq!(strip[2], STRIP);
    let numbers = strip[0] + STRIP + view::STRIP_GAP;
    assert_eq!(numbers, top[0], "right before the numbers");
    assert_eq!(strip[3], top[3], "as high as the numbers");
    let first = top[1] + view::PAD_Y;
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    let added = element(&rt, &bar_key(0));
    assert!(near(added.rect[1], first + line), "{:?}", added.rect);
    assert!(near(added.rect[3], line), "{:?}", added.rect);
    assert_eq!(added.label.as_deref(), Some("Added line 2"));
    let modified = element(&rt, &bar_key(1));
    assert!(
        near(modified.rect[1], first + 3. * line),
        "{:?}",
        modified.rect
    );
    assert_eq!(modified.label.as_deref(), Some("Changed line 4"));
    let deleted = element(&rt, &bar_key(2));
    let boundary = first + 5. * line;
    assert!(
        near(deleted.rect[1] + deleted.rect[3] / 2., boundary) && deleted.rect[3] < line / 2.,
        "{:?} at {boundary}",
        deleted.rect
    );
    assert_eq!(deleted.label.as_deref(), Some("Deleted before line 6"));
    // The colors are the roles of version control of the theme.
    let look = &rt.state.look;
    let bars = [
        (0, ColorRole::VcsAdded),
        (1, ColorRole::VcsModified),
        (2, ColorRole::VcsDeleted),
    ];
    for (bar, role) in bars {
        let place = element(&rt, &bar_key(bar));
        let mut inside = rt.elements().into_iter();
        let painted = inside.find(|element| {
            element.path.starts_with(&place.path)
                && element.path != place.path
                && element.fill == look.color(role)
        });
        assert!(painted.is_some(), "{role:?}");
    }
    // A text shorter than the viewport has the marks at the right edge beside its lines.
    let ruler = rect(&rt, RULER);
    let lines = rt.state.editor.front().unwrap().lines as f32;
    assert!(near(ruler[1], top[1]), "{ruler:?}");
    assert!(near(ruler[3], 2. * view::PAD_Y + lines * line), "{ruler:?}");
    // Every change taken back.
    select(&mut rt, 0..TEXT.len());
    command(&mut rt, REVERT_CHANGE);
    wait_for(&mut rt, NOTES, &[]);
    assert_eq!(text_of(&rt), BASE);
    let without = rect(&rt, &format!("editor-changes-{id}"));
    assert_eq!((without[0], without[2]), (strip[0], strip[2]));
    let numbers = rect(&rt, &format!("editor-gutter-{id}"));
    assert_eq!((numbers[0], numbers[2]), (top[0], top[2]));
}

/// GIT-1: a mark at the right edge is where its lines are in the text; a short one is seen all the same, around its
/// place, and stays at the edge.
#[test]
fn rs2_git1_the_marks_at_the_edge_are_where_the_lines_are() {
    let mark = |run: Range<usize>, content: f32, edge: f32| {
        let (top, height) = changes_view::ruler_mark(&run, 20., content, edge);
        (top.round(), height.round())
    };
    // The text is as high as the edge: beside the lines.
    assert_eq!(mark(2..4, 216., 216.), (48., 40.));
    // Ten times higher than the edge.
    assert_eq!(mark(100..150, 6_016., 601.6), (201., 100.));
    // A deletion, between two lines and at both ends.
    assert_eq!(mark(5..5, 216., 216.), (105., 6.));
    assert_eq!(mark(0..0, 6_016., 601.6), (0., 6.));
    assert_eq!(mark(300..300, 6_016., 601.6), (596., 6.));
}

/// GIT-1: the marks of a text longer than the viewport take the height of the viewport.
#[test]
fn rs2_git1_the_marks_of_a_long_text_fit_the_edge() {
    let base: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let text = base.replace("line 300\n", "line three hundred\n");
    let project = TestProject::new().file(NOTES, &text);
    let mut rt = window(&project);
    SampleVcs::with(NOTES, base).register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &[(300..301, Kind::Modified)]);
    let body = rect(&rt, &view::scroll_key(rt.state.editor.front().unwrap().id));
    let ruler = rect(&rt, RULER);
    assert_eq!((ruler[1], ruler[3]), (body[1], body[3]));
    assert_eq!(ruler[0] + ruler[2], body[0] + body[2], "at the right edge");
}

/// GIT-1: a group of several lines is one bar, and what a reader hears has the first and the last line.
#[test]
fn rs2_git1_a_bar_is_as_high_as_its_lines() {
    let groups = [
        Group {
            old: 0..0,
            new: 0..3,
        },
        Group {
            old: 3..5,
            new: 6..8,
        },
        Group {
            old: 9..10,
            new: 12..12,
        },
        Group {
            old: 12..14,
            new: 12..13,
        },
    ];
    let pieces = changes_view::pieces(&groups, 10., &Rows::new(40, [], []));
    let shown: Vec<_> = pieces
        .iter()
        .map(|piece| (piece.height, piece.group))
        .collect();
    let expected = [
        (view::PAD_Y, None),
        (30., Some(0)),
        (30., None),
        (20., Some(1)),
        (37., None),
        (6., Some(2)),
        // What touches a deletion begins below its mark.
        (0., None),
        (7., Some(3)),
    ];
    assert_eq!(shown, expected);
}

/// GIT-1, AR-4: an edit moves the marks at once, before the text is compared again; the comparison that comes after it
/// says what changed. Typing the old text back takes the mark away.
#[test]
fn rs2_git1_ar4_an_edit_moves_the_marks_at_once() {
    let (_project, mut rt, _vcs) = started();
    // The comparison waits for a pause that does not come before the assertion.
    let big = |rt: &mut Runtime<State>, lines| {
        rt.update(|s: &mut State, _| {
            let id = s.editor.front().unwrap().id;
            s.editor.tab_mut(id).unwrap().changes.big_text = lines;
        });
    };
    put_caret(&mut rt, 0);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    rt.frame(1. / 60.);
    let moved = shown(&rt);
    let of_the_moved = [
        (2..3, Kind::Added),
        (4..5, Kind::Modified),
        (6..6, Kind::Deleted),
    ];
    // Moved by the edit; a comparison that was very fast has the new line too.
    assert_eq!(moved[moved.len() - 3..], of_the_moved);
    wait_for(
        &mut rt,
        NOTES,
        &[
            (0..1, Kind::Added),
            (2..3, Kind::Added),
            (4..5, Kind::Modified),
            (6..6, Kind::Deleted),
        ],
    );
    big(&mut rt, usize::MAX);
    command(&mut rt, UNDO);
    wait_for(&mut rt, NOTES, &expected());
    // The old text typed back: the change is gone.
    let at = TEXT.find("30").unwrap() + 1;
    select(&mut rt, at..at + 1);
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::NONE,
    });
    wait_for(
        &mut rt,
        NOTES,
        &[(1..2, Kind::Added), (5..5, Kind::Deleted)],
    );
    assert_eq!(text_of(&rt), TEXT.replace("30", "3"));
}

/// GIT-1: a press on a bar opens the panel of its change with the old lines and leaves the caret and the focus in the
/// text; Revert puts them back in one edit that one undo takes back; the panel goes. Show Diff runs the command of the
/// provider with the file and the line.
#[test]
fn rs2_git1_the_panel_of_a_change_reverts_it_in_one_step() {
    let (_project, mut rt, vcs) = started();
    click(&mut rt, &bar_key(1));
    settle(&mut rt, 2);
    let panel = element(&rt, PANEL);
    assert_eq!(panel.label.as_deref(), Some("Changed line 4"));
    let mut elements = rt.elements().into_iter();
    let old = elements.find(|element| element.text.as_deref() == Some("let c = 3;"));
    assert!(old.is_some(), "the old line");
    let bar = rect(&rt, &bar_key(1));
    assert!(
        (panel.rect[0] - (bar[0] + bar[2] + 4.)).abs() < 1.5,
        "beside its bar"
    );
    assert_eq!(caret_line(&rt), 0, "the press does not move the caret");
    assert!(text_has_focus(&rt));
    click(&mut rt, REVERT);
    settle(&mut rt, 2);
    assert_eq!(text_of(&rt), TEXT.replace("30", "3"));
    assert!(!is_there(&rt, PANEL));
    assert!(text_has_focus(&rt));
    wait_for(
        &mut rt,
        NOTES,
        &[(1..2, Kind::Added), (5..5, Kind::Deleted)],
    );
    command(&mut rt, UNDO);
    assert_eq!(text_of(&rt), TEXT, "one step of undo");
    wait_for(&mut rt, NOTES, &expected());
    vcs.take_log();
    click(&mut rt, &bar_key(0));
    settle(&mut rt, 2);
    click(&mut rt, SHOW_DIFF);
    let log = vcs.log.clone();
    let asked = format!("{DIFF} path={NOTES} line=1");
    wait_until(&mut rt, "Show Diff", |_| {
        log.lock().unwrap().contains(&asked)
    });
    settle(&mut rt, 2);
    assert!(!is_there(&rt, PANEL));
}

/// GIT-1: without a command of the provider for it the panel has no Show Diff; it closes at a press elsewhere, at one
/// more press on its bar, at Escape, which leaves the text and the caret, at typing and with its tab.
#[test]
fn rs2_git1_what_closes_the_panel_of_a_change() {
    let project = TestProject::new()
        .file(NOTES, TEXT)
        .file("other.txt", "a\n");
    let mut rt = window(&project);
    let vcs = SampleVcs::with(NOTES, BASE);
    vcs.register(&rt, false);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &expected());
    let open_panel = |rt: &mut Runtime<State>| {
        click(rt, &bar_key(2));
        settle(rt, 2);
        assert!(is_there(rt, PANEL));
    };
    open_panel(&mut rt);
    assert!(is_there(&rt, REVERT));
    assert!(!is_there(&rt, SHOW_DIFF));
    let title = element(&rt, PANEL);
    assert_eq!(title.label.as_deref(), Some("Deleted before line 6"));
    // A press inside leaves it open.
    let at = title.rect;
    rt.pointer_down(at[0] + 3., at[1] + 3.);
    rt.pointer_up(at[0] + 3., at[1] + 3.);
    settle(&mut rt, 2);
    assert!(is_there(&rt, PANEL), "a press inside");
    let text = rect(&rt, &view::text_key(rt.state.editor.front().unwrap().id));
    let (x, y) = (text[0] + 60., text[1] + view::PAD_Y + 2.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(!is_there(&rt, PANEL), "a press elsewhere");
    open_panel(&mut rt);
    click(&mut rt, &bar_key(2));
    settle(&mut rt, 2);
    assert!(!is_there(&rt, PANEL), "one more press on the bar");
    open_panel(&mut rt);
    let before = (text_of(&rt), caret_line(&rt));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    settle(&mut rt, 2);
    assert!(!is_there(&rt, PANEL), "Escape");
    assert_eq!((text_of(&rt), caret_line(&rt)), before);
    open_panel(&mut rt);
    typed(&mut rt, "x");
    settle(&mut rt, 2);
    assert!(!is_there(&rt, PANEL), "an edit");
    command(&mut rt, UNDO);
    wait_for(&mut rt, NOTES, &expected());
    open_panel(&mut rt);
    open(&mut rt, "other.txt");
    open(&mut rt, NOTES);
    assert!(!is_there(&rt, PANEL), "another tab came to the front");
}

/// GIT-1: the panel of an added change says that its lines are new; the one of a long change shows its first old lines
/// and how many more there are.
#[test]
fn rs2_git1_the_panel_of_new_lines_and_of_many_old_ones() {
    let old: String = (0..30).map(|line| format!("old {line}\n")).collect();
    let project = TestProject::new()
        .file(NOTES, TEXT)
        .file("long.txt", "a\nnew\n");
    let mut rt = window(&project);
    let vcs = SampleVcs::with(NOTES, BASE);
    vcs.set_base("long.txt", format!("a\n{old}"));
    vcs.register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &expected());
    let texts = |rt: &Runtime<State>| -> Vec<String> {
        let panel = element(rt, PANEL);
        let elements = rt.elements().into_iter();
        let inside = elements.filter(|element| element.path.starts_with(&panel.path));
        inside.filter_map(|element| element.text).collect()
    };
    click(&mut rt, &bar_key(0));
    settle(&mut rt, 2);
    let said = texts(&rt);
    assert!(said.contains(&"The lines are new.".to_owned()), "{said:?}");
    open(&mut rt, "long.txt");
    wait_for(&mut rt, "long.txt", &[(1..2, Kind::Modified)]);
    click(&mut rt, &bar_key(0));
    settle(&mut rt, 2);
    let said = texts(&rt);
    let lines = said.iter().filter(|line| line.starts_with("old ")).count();
    assert_eq!(lines, PANEL_LINES);
    assert!(said.contains(&"… and 18 more lines".to_owned()), "{said:?}");
    let panel = element(&rt, PANEL).rect;
    let line = rt.state.code_font.style().line_px();
    assert!(panel[3] > PANEL_LINES as f32 * line, "{panel:?}");
}

/// GIT-1, UI-1: Next Change and Previous Change go round the changes; Revert Change takes back the one at the caret, and
/// every one at the lines of the selection in one step.
#[test]
fn rs2_git1_ui1_the_commands_go_to_the_changes_and_revert_them() {
    let (_project, mut rt, _vcs) = started();
    let copy = CopyOfTheText::register(&rt, TEXT);
    let copied = |text: &str| {
        webcyclone_core::testing::eventually(|| *copy.0.lock().unwrap() == text);
    };
    let mut lines = Vec::new();
    for _ in 0..4 {
        command(&mut rt, NEXT_CHANGE);
        lines.push(caret_line(&rt));
    }
    assert_eq!(lines, [1, 3, 5, 1]);
    lines.clear();
    for _ in 0..3 {
        command(&mut rt, PREVIOUS_CHANGE);
        lines.push(caret_line(&rt));
    }
    assert_eq!(lines, [5, 3, 1]);
    command(&mut rt, REVERT_CHANGE);
    assert_eq!(text_of(&rt), TEXT.replace("let added = 0;\n", ""));
    wait_for(
        &mut rt,
        NOTES,
        &[(2..3, Kind::Modified), (4..4, Kind::Deleted)],
    );
    put_caret(&mut rt, 4);
    command(&mut rt, REVERT_CHANGE);
    assert_eq!(text_of(&rt), BASE.replace("let c = 3;", "let c = 30;"));
    wait_for(&mut rt, NOTES, &[(2..3, Kind::Modified)]);
    // On a line that did not change it does nothing.
    put_caret(&mut rt, 0);
    command(&mut rt, REVERT_CHANGE);
    assert_eq!(text_of(&rt), BASE.replace("let c = 3;", "let c = 30;"));
    command(&mut rt, UNDO);
    command(&mut rt, UNDO);
    assert_eq!(text_of(&rt), TEXT);
    wait_for(&mut rt, NOTES, &expected());
    // From the added line to the changed one: both, as one step; the plugins hear the edits.
    let documents = super::documents(&rt);
    let version = documents.store().get(NOTES).unwrap().document.version;
    let end = TEXT.find("30").unwrap();
    select(&mut rt, TEXT.find("added").unwrap()..end);
    command(&mut rt, REVERT_CHANGE);
    let reverted = BASE.replace("let e = 5;\n", "");
    assert_eq!(text_of(&rt), reverted);
    let document = documents.store().get(NOTES).unwrap();
    assert_eq!(document.document.version, version + 1, "one version");
    copied(&reverted);
    wait_for(&mut rt, NOTES, &[(4..4, Kind::Deleted)]);
    command(&mut rt, UNDO);
    assert_eq!(text_of(&rt), TEXT);
}

/// GIT-1: the change that Next Change goes to comes into sight in a long text.
#[test]
fn rs2_git1_the_next_change_comes_into_sight() {
    let base: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let text = base.replace("line 300\n", "line three hundred\n");
    let project = TestProject::new().file(NOTES, &text);
    let mut rt = window(&project);
    SampleVcs::with(NOTES, base).register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &[(300..301, Kind::Modified)]);
    assert!(!is_there(&rt, &bar_key(0)), "far below what is in sight");
    command(&mut rt, NEXT_CHANGE);
    settle(&mut rt, 60);
    let body = rect(&rt, &view::scroll_key(rt.state.editor.front().unwrap().id));
    let bar = element(&rt, &bar_key(0)).rect;
    assert!(
        bar[1] >= body[1] && bar[1] + bar[3] <= body[1] + body[3],
        "{bar:?} in {body:?}"
    );
}

/// GIT-1, ED-5: the base is read as the document: CRLF of both is no change, a last line without its line break is one; a
/// new file is all added; a binary or a huge base, or none, has no marks but the place of the strip.
#[test]
fn rs2_git1_the_line_breaks_and_the_kinds_of_bases() {
    let project = TestProject::new()
        .file("crlf.txt", &TEXT.replace('\n', "\r\n"))
        .file("no-break.txt", "a\nb\n")
        .file("new.txt", "a\nb\n")
        .file("binary.txt", "a\n")
        .file("huge.txt", "a\n")
        .file("none.txt", "a\n");
    let mut rt = window(&project);
    let vcs = SampleVcs::with("crlf.txt", BASE.replace('\n', "\r\n"));
    vcs.set_base("no-break.txt", "a\nb");
    vcs.set_base("new.txt", "");
    vcs.set_base("binary.txt", b"a\0b\n".to_vec());
    vcs.set_base("huge.txt", vec![b'a'; LARGEST + 1]);
    vcs.register(&rt, true);
    for name in ["binary.txt", "huge.txt", "none.txt"] {
        open(&mut rt, name);
        wait_until(&mut rt, "the answer", |s| {
            !s.editor.named(name).unwrap().changes.is_asking()
        });
        assert_eq!(shown_in(&rt.state, name), [], "{name}");
        let changes = &rt.state.editor.named(name).unwrap().changes;
        assert!(!changes.has_base() && changes.is_on(), "{name}");
        assert!(!is_there(&rt, RULER));
    }
    open(&mut rt, "no-break.txt");
    wait_for(&mut rt, "no-break.txt", &[(1..2, Kind::Modified)]);
    open(&mut rt, "new.txt");
    wait_for(&mut rt, "new.txt", &[(0..2, Kind::Added)]);
    open(&mut rt, "crlf.txt");
    wait_for(&mut rt, "crlf.txt", &expected());
    put_caret(&mut rt, 3);
    command(&mut rt, REVERT_CHANGE);
    assert_eq!(text_of(&rt), TEXT.replace("30", "3"));
}

/// GIT-1: after `bases-changed` the core asks the base again, for the file or for all, and not for another file.
#[test]
fn rs2_git1_the_bases_are_asked_again_when_they_change() {
    let (_project, mut rt, vcs) = started();
    vcs.take_log();
    vcs.set_base(NOTES, TEXT);
    let store = rt.state.project.as_ref().unwrap().services.vcs.clone();
    store
        .bases_changed(PROVIDER, Some(vec!["src/other.ts".into()]))
        .unwrap();
    // A piece of news after it: the window heard of both when it has the color of the status.
    let status = |path: &str, state| FileStatus {
        path: path.into(),
        state,
    };
    store
        .set_statuses(PROVIDER, vec![status(NOTES, FileState::Modified)])
        .unwrap();
    wait_for_tab_color(&mut rt, ColorRole::VcsModified);
    assert_eq!(vcs.take_log(), Vec::<String>::new(), "not this file");
    store
        .bases_changed(PROVIDER, Some(vec![NOTES.into()]))
        .unwrap();
    wait_for(&mut rt, NOTES, &[]);
    assert_eq!(vcs.take_log(), [format!("base {NOTES}")]);
    vcs.set_base(NOTES, BASE);
    store.bases_changed(PROVIDER, None).unwrap();
    wait_for(&mut rt, NOTES, &expected());
}

/// The color of the name in the tab of [`NOTES`].
fn tab_color(rt: &Runtime<State>) -> Option<rune::Color> {
    let id = rt.state.editor.named(NOTES)?.id;
    let tab = element(rt, &view::tab_key(id));
    let mut elements = rt.elements().into_iter();
    let name = elements.find(|element| {
        element.path.starts_with(&tab.path) && element.text.as_deref() == Some("notes.txt")
    });
    name?.text_color
}

fn wait_for_tab_color(rt: &mut Runtime<State>, role: ColorRole) {
    let deadline = Instant::now() + crate::testing::WAIT;
    while tab_color(rt) != Some(rt.state.look.color(role)) {
        assert!(Instant::now() < deadline, "the tab is not {role:?}");
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// GIT-1, UI-5: the tab of a file has the color of its status, as its row in the tree; the provider that goes takes the
/// colors, the marks and the strip with it, and they come back with it.
#[test]
fn rs2_git1_ui5_the_tab_has_the_color_of_the_status_and_the_provider_takes_it_away() {
    let (_project, mut rt, vcs) = started();
    let id = rt.state.editor.front().unwrap().id;
    let (store, registry) = {
        let project = rt.state.project.as_ref().unwrap();
        (project.services.vcs.clone(), project.registry.clone())
    };
    assert_eq!(tab_color(&rt), Some(rt.state.look.text()));
    let status = FileStatus {
        path: NOTES.into(),
        state: FileState::Added,
    };
    store.set_statuses(PROVIDER, vec![status]).unwrap();
    wait_for_tab_color(&mut rt, ColorRole::VcsAdded);
    for entry in registry.all::<VcsProvider>() {
        registry.withdraw(entry.id).unwrap();
    }
    wait_until(&mut rt, "the marks go", |s| {
        !s.editor.front().unwrap().changes.is_on()
    });
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), []);
    assert!(!is_there(&rt, &format!("editor-changes-{id}")));
    assert_eq!(tab_color(&rt), Some(rt.state.look.text()));
    registry
        .register(
            Plugin {
                handlers: Handlers {
                    vcs_handler: Some(Arc::new(vcs)),
                    ..Handlers::default()
                },
                ..webcyclone_core::testing::plugin(
                    "again",
                    vec![webcyclone_core::testing::vcs_provider("again.repository").into()],
                )
            },
            TrustLevel::BuiltIn,
        )
        .unwrap();
    wait_for(&mut rt, NOTES, &expected());
}

/// AR-4: a provider that does not answer holds nothing: typing works and there are no marks.
#[test]
fn rs2_ar4_git1_a_provider_that_hangs_holds_nothing() {
    let project = TestProject::new().file(NOTES, TEXT);
    let mut rt = window(&project);
    let vcs = SampleVcs::with(NOTES, BASE);
    vcs.hangs.store(true, Ordering::SeqCst);
    vcs.register(&rt, true);
    open(&mut rt, NOTES);
    let log = vcs.log.clone();
    wait_until(&mut rt, "the question", |_| !log.lock().unwrap().is_empty());
    typed(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(text_of(&rt), format!("x{TEXT}"));
    assert_eq!(shown(&rt), []);
    command(&mut rt, NEXT_CHANGE);
    assert_eq!(caret_line(&rt), 0, "there is no change to go to");
}

/// The pool of the tests with a clock and pauses that the test moves: [`TYPING_PAUSE`] ends when the test says so.
struct HeldPauses {
    pool: Arc<dyn CoreRuntime>,
    now: Mutex<Instant>,
    waiting: Mutex<Vec<async_channel::Sender<()>>>,
}

impl HeldPauses {
    /// Moves the clock by `by` and ends the pauses that wait.
    fn pass(&self, by: Duration) {
        *self.now.lock().unwrap() += by;
        self.waiting.lock().unwrap().clear();
    }

    fn waits(&self) -> bool {
        !self.waiting.lock().unwrap().is_empty()
    }
}

impl CoreRuntime for HeldPauses {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.pool.spawn(task);
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        if duration != TYPING_PAUSE {
            return self.pool.timer(duration);
        }
        let (sender, receiver) = async_channel::bounded::<()>(1);
        self.waiting.lock().unwrap().push(sender);
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }

    fn now(&self) -> Instant {
        *self.now.lock().unwrap()
    }
}

/// The project of [`started`] whose text counts as a big one, with the pauses in the hands of the test.
fn started_big() -> (TestProject, Runtime<State>, Arc<HeldPauses>) {
    let project = TestProject::new().file(NOTES, TEXT);
    let pauses = Arc::new(HeldPauses {
        pool: Arc::new(webcyclone_core::testing::ThreadRuntime),
        now: Mutex::new(Instant::now()),
        waiting: Mutex::default(),
    });
    let mut startup = project.startup();
    startup.runtime = Some(pauses.clone());
    let mut rt = headless(State::opening(startup, None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    SampleVcs::with(NOTES, BASE).register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &expected());
    rt.update(|s: &mut State, _| {
        let id = s.editor.front().unwrap().id;
        s.editor.tab_mut(id).unwrap().changes.big_text = 0;
    });
    (project, rt, pauses)
}

/// AR-4, GIT-1: a big text is compared when the typing pauses, at the latest a while after the first edit the marks have
/// not seen; the marks move with the edits meanwhile.
#[test]
fn rs2_ar4_git1_a_big_text_is_compared_when_the_typing_pauses() {
    let (_project, mut rt, pauses) = started_big();
    typed(&mut rt, "\n");
    settle(&mut rt, 5);
    let moved = [
        (2..3, Kind::Added),
        (4..5, Kind::Modified),
        (6..6, Kind::Deleted),
    ];
    assert_eq!(shown(&rt), moved, "moved, not compared yet");
    pauses.pass(TYPING_PAUSE);
    wait_until(&mut rt, "compared in the pause", |s| {
        shown_in(s, NOTES)[0] == (0..1, Kind::Added)
    });
    // Typing on in the next line, a key every half of a pause: the comparison waits for a pause, but not longer than the
    // longest wait.
    let mut waited = Duration::ZERO;
    while waited < LONGEST_WAIT {
        typed(&mut rt, "x");
        settle(&mut rt, 2);
        assert_eq!(shown(&rt)[0], (0..1, Kind::Added), "after {waited:?}");
        let half = TYPING_PAUSE / 2;
        waited += half;
        pauses.pass(half);
        // The pause that ended begins again.
        if waited < LONGEST_WAIT {
            let again = pauses.clone();
            wait_until(&mut rt, "one more pause", move |_| again.waits());
        }
    }
    wait_until(&mut rt, "compared while typing on", |s| {
        shown_in(s, NOTES)[0] == (0..3, Kind::Modified)
    });
}

/// AR-4, GIT-1: a comparison that ends after the text was edited says where the changes were: its marks go on with the
/// edits made meanwhile, not back.
#[test]
fn rs2_ar4_git1_a_comparison_that_comes_late_goes_on_with_the_edits() {
    let (_project, mut rt, _pauses) = started_big();
    let groups = line_changes::compare(BASE, TEXT);
    let id = rt.state.editor.front().unwrap().id;
    let mut begun = (0, 0);
    rt.update(|s: &mut State, _| {
        begun = s.editor.tab_mut(id).unwrap().changes.begin_a_comparison();
    });
    click(&mut rt, &bar_key(1));
    settle(&mut rt, 2);
    assert!(is_there(&rt, PANEL));
    typed(&mut rt, "\n");
    settle(&mut rt, 2);
    let moved = [
        (2..3, Kind::Added),
        (4..5, Kind::Modified),
        (6..6, Kind::Deleted),
    ];
    assert_eq!(shown(&rt), moved);
    assert!(
        !is_there(&rt, PANEL),
        "closed by the edit, not by the answer"
    );
    let (question, version) = begun;
    rt.update(|s: &mut State, _| {
        changes::compared(
            &mut s.editor,
            id,
            question,
            version,
            (groups, Default::default()),
        );
    });
    settle(&mut rt, 1);
    assert_eq!(shown(&rt), moved, "of the text of before");
}

/// GIT-1 (review A of stage 3, finding 19): an edit that takes the unchanged line above a change and the one below it,
/// and Revert Change before the text is compared again: the lines of the base that the edit took come back with the
/// change, nothing of the base is lost.
#[test]
fn rs2_git1_a_revert_before_the_comparison_brings_back_the_lines_an_edit_took() {
    let (_project, mut rt, _pauses) = started_big();
    let start = TEXT.find("let b").unwrap();
    let end = TEXT.find("let d = 4;").unwrap() + "let d = 4;".len();
    select(&mut rt, start..end);
    typed(&mut rt, "Y");
    settle(&mut rt, 1);
    assert_eq!(text_of(&rt), "let a = 1;\nlet added = 0;\nY\n");
    command(&mut rt, REVERT_CHANGE);
    assert_eq!(
        text_of(&rt),
        "let a = 1;\nlet added = 0;\nlet b = 2;\nlet c = 3;\nlet d = 4;\n"
    );
}

/// AR-4: the right edge has at most a few hundred marks of the changes: near groups are one mark.
#[test]
fn rs2_ar4_git1_the_marks_at_the_edge_are_few() {
    let group = |new: Range<usize>, old: Range<usize>| Group { old, new };
    let groups: Vec<Group> = (0..2_000)
        .map(|index| group(index * 50..index * 50 + 1, index * 50..index * 50 + 1))
        .collect();
    let runs = changes_view::ruler_runs(&groups, 100_000);
    assert!(runs.len() <= RULER_MARKS, "{}", runs.len());
    assert_eq!(runs[0].0.start, 0);
    let far = [group(10..11, 10..10), group(5_000..5_000, 4_000..4_001)];
    assert_eq!(
        changes_view::ruler_runs(&far, 10_000),
        [(10..11, Kind::Added), (5_000..5_000, Kind::Deleted)]
    );
    let near = [group(10..11, 10..10), group(20..21, 19..20)];
    assert_eq!(
        changes_view::ruler_runs(&near, 10_000),
        [(10..21, Kind::Modified)]
    );
}

/// AR-4, GIT-1: of thousands of changes the strip has the ones in sight only.
#[test]
fn rs2_ar4_git1_the_strip_builds_the_bars_in_sight() {
    let base: String = (0..6_000).map(|line| format!("line {line}\n")).collect();
    let text: String = (0..6_000)
        .map(|line| match line % 3 {
            0 => format!("changed {line}\n"),
            _ => format!("line {line}\n"),
        })
        .collect();
    let project = TestProject::new().file(NOTES, &text);
    let mut rt = window(&project);
    SampleVcs::with(NOTES, base).register(&rt, true);
    open(&mut rt, NOTES);
    wait_until(&mut rt, "the marks", |s| shown_in(s, NOTES).len() == 2_000);
    settle(&mut rt, 5);
    let elements = rt.elements().into_iter();
    let bars = elements.filter(|element| {
        element.key.as_deref().is_some_and(|key| {
            key.strip_prefix("change-")
                .is_some_and(|index| index.parse::<usize>().is_ok())
        })
    });
    let bars = bars.count();
    assert!((5..200).contains(&bars), "{bars}");
}

/// GIT-1, NAV-7: lines that go back to the base move the places of Back, as an edit of the person does.
#[test]
fn sa_git1_nav7_a_revert_moves_the_places_of_back() {
    let base: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let project = TestProject::new().file(NOTES, &format!("added\nadded\n{base}"));
    let mut rt = window(&project);
    SampleVcs::with(NOTES, base).register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &[(0..2, Kind::Added)]);
    put_caret(&mut rt, 300);
    put_caret(&mut rt, 0);
    command(&mut rt, REVERT_CHANGE);
    assert!(text_of(&rt).starts_with("line 0\n"));
    command(&mut rt, crate::navigation::BACK);
    assert_eq!(caret_line(&rt), 298, "the line it was");
}

/// NAV-7, GIT-1: a jump to a place far to the right shows it with the columns after it, though the marks of the changes and the numbers of
/// the lines stand over the left edge of the text.
#[test]
fn sa_nav7_git1_a_jump_sideways_shows_the_place_beside_the_marks() {
    let long = format!("{}end\n", "word ".repeat(200));
    // The files of notes wrap by the settings: nothing is to the right then.
    let project = TestProject::new()
        .file(NOTES, &format!("added\n{long}"))
        .settings("[editor]\nsoft-wrap = false\n");
    let mut rt = window(&project);
    SampleVcs::with(NOTES, long.as_bytes()).register(&rt, true);
    open(&mut rt, NOTES);
    wait_for(&mut rt, NOTES, &[(0..1, Kind::Added)]);
    let id = rt.state.editor.front().expect("the tab").id;
    let style = rt.state.code_font.style();
    let go_to = |rt: &mut Runtime<State>, character: i64| {
        let args = vec![
            Argument::new(crate::editor::plugin::PATH, NOTES),
            Argument::new(crate::editor::plugin::LINE, 1),
            Argument::new(crate::editor::plugin::CHARACTER, character),
        ];
        super::run(rt, crate::editor::plugin::OPEN_FILE, args);
        wait_until(rt, "the caret is there", |s| {
            s.editor.front().expect("the tab").edit.focus == "added\n".len() + character as usize
        });
        settle(rt, 5);
        // Where the caret is in the window: its text begins after the marks and the numbers.
        let text = rect(rt, &view::text_key(id))[0] + view::PAD_X;
        text + rune::text::advance("0", style) * character as f32
    };
    let body = |rt: &Runtime<State>| rect(rt, &view::scroll_key(id));
    let far = go_to(&mut rt, 900);
    let [left, _, width, _] = body(&rt);
    let columns = (left + width - far) / rune::text::advance("0", style);
    assert!(columns > 3.9, "{columns} columns after the place");
    // Back to the left: past the marks and the numbers, not under them.
    let near = go_to(&mut rt, 300);
    let gutter = rect(&rt, &format!("editor-gutter-{id}"));
    let marks = view::GUTTER_LEFT + STRIP + view::STRIP_GAP;
    assert_eq!(gutter[0], body(&rt)[0] + marks, "the numbers stay");
    let room = near - (gutter[0] + gutter[2]);
    assert!(
        room > view::PAD_X - 1.,
        "{room} between the numbers and the place"
    );
}

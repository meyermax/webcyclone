//! The marks of a third-party plugin in the text of a tab (S7, PL-8).

use std::sync::{Arc, Mutex};

use rune::Runtime;
use webcyclone_core::{
    TrustLevel,
    api::{
        commands::{Argument, Command},
        decorations::{Decoration, DecorationKind, Decorations as _, GutterIcon, Underline},
        icons::{ActionIcon, Icon},
        manifest::{ClipboardAccess, Permissions, StringResource},
        search::CommandTarget,
        text::{Position, Range as Places},
        texts::Message,
        themes::ColorRole,
    },
    testing::{decoration_source, handlers, plugin},
};

use super::*;
use crate::{
    editor::{
        code_view::stripe::{self, Kind},
        tests::{open, window},
    },
    seen::Seen,
    testing::{TestProject, click, element, select, settle, type_text, wait_until},
};

const PLUGIN: &str = "acme.marks";
const SOURCE: &str = "acme.marks.source";
const FIX: &str = "acme.marks.fix";
const FILE: &str = "a.ts";
const TEXT: &str = "let one;\nlet two;\nlet three;\nlet four;\n";

/// What the commands of the plugin were run with.
type Ran = Arc<Mutex<Vec<String>>>;

/// A window with the file open and the plugin, which may read the clipboard or not.
fn started(reads_the_clipboard: bool) -> (TestProject, Runtime<State>, Ran) {
    let project = TestProject::new().file(FILE, TEXT);
    let mut rt = window(&project);
    let ran = Ran::default();
    let heard = ran.clone();
    let command = Command {
        id: FIX.into(),
        title_key: "title".into(),
        condition: None,
        parameters: Vec::new(),
    };
    let mut marks = plugin(
        PLUGIN,
        vec![decoration_source(SOURCE).into(), command.into()],
    );
    marks.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Marks\"\nleft = \"Left in line %{line}\"\n".into(),
    }];
    if reads_the_clipboard {
        marks.manifest.permissions = Some(Permissions {
            clipboard: vec![ClipboardAccess::Read],
            ..Permissions::default()
        });
    }
    marks.handlers = handlers(move |call| {
        heard.lock().unwrap().push(call);
        std::future::ready(Ok(()))
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    registry.register(marks, TrustLevel::ThirdParty).unwrap();
    open(&mut rt, FILE);
    settle(&mut rt, 3);
    (project, rt, ran)
}

/// The word of a line that is marked: `one` of the first.
fn word(line: u32) -> Places {
    let length = TEXT.lines().nth(line as usize).unwrap().len() as u32 - 5;
    Places::new(Position::new(line, 4), Position::new(line, 4 + length))
}

fn mark(line: u32, kind: DecorationKind) -> Decoration {
    Decoration {
        range: word(line),
        kind,
    }
}

fn icon(line: u32, command: Option<&str>) -> Decoration {
    let said = Message::new("left").with("line", (line + 1).to_string());
    let kind = GutterIcon {
        icon: Icon::Action(ActionIcon::Tag),
        tooltip: Some(said),
        command: command.map(|command| CommandTarget {
            command: command.into(),
            arguments: Vec::<Argument>::new(),
        }),
    };
    mark(line, DecorationKind::GutterIcon(kind))
}

fn version_of(rt: &Runtime<State>) -> u32 {
    rt.state.editor.front().unwrap().version
}

fn set(rt: &Runtime<State>, version: u32, marks: Vec<Decoration>) {
    let store = &rt.state.project.as_ref().unwrap().services.decorations;
    let version = Some(version);
    store
        .set(SOURCE.into(), FILE.into(), version, marks)
        .expect("set");
}

fn marks(s: &State) -> &[Mark] {
    s.editor.front().unwrap().parts.plugin_marks.marks()
}

/// The words that are marked now, with their lines.
fn marked(s: &State) -> Vec<(usize, String)> {
    let text = &s.editor.front().unwrap().snapshot;
    let words = marks(s).iter();
    words
        .map(|mark| (mark.line, text[mark.range.clone()].to_owned()))
        .collect()
}

fn until_marks(rt: &mut Runtime<State>, count: usize) {
    wait_until(rt, "the marks", |s| marks(s).len() == count);
    settle(rt, 1);
}

/// PL-8: each kind of a mark is painted at its words in the colors of the theme: a line under them, straight or wavy, a
/// line through them, faded and colored words, a ground behind them, a mark on the stripe at the edge.
#[test]
fn s7_pl8_the_marks_of_a_plugin_are_painted_in_the_text() {
    let (_project, mut rt, _) = started(false);
    let underline = |wavy| Underline {
        wavy,
        color: ColorRole::Warning,
    };
    let all = vec![
        mark(0, DecorationKind::Underline(underline(true))),
        mark(1, DecorationKind::Underline(underline(false))),
        mark(1, DecorationKind::Strikethrough),
        mark(2, DecorationKind::Faded),
        mark(2, DecorationKind::TextColor(ColorRole::Success)),
        mark(3, DecorationKind::Background(ColorRole::Error)),
        mark(3, DecorationKind::Ruler(ColorRole::Info)),
    ];
    let version = version_of(&rt);
    set(&rt, version, all);
    until_marks(&mut rt, 7);
    let s = &rt.state;
    let tab = s.editor.front().unwrap();
    let look = &s.look;
    let line = |range: Range<usize>| TextDecoration::underline(range);
    let color = look.color(ColorRole::Warning);
    assert_eq!(
        decorations(s, tab),
        [
            line(4..7).color(color).wavy(),
            line(13..16).color(color),
            TextDecoration::strikethrough(13..16).color(look.text()),
        ]
    );
    let words =
        |range: Range<usize>, ground: Color| TextHighlight::new(range, ground).pad(0.).vpad(0.);
    let none = Color::TRANSPARENT;
    assert_eq!(
        highlights(s, tab),
        [
            words(22..27, none).color(look.muted()),
            words(22..27, none).color(look.color(ColorRole::Success)),
            words(33..37, look.color(ColorRole::Error).alpha(FILL)),
        ]
    );
    let of_the_stripe = stripe::marks(s, tab).into_iter();
    let of_the_stripe: Vec<_> = of_the_stripe.map(|mark| (mark.kind, mark.lines)).collect();
    assert!(
        of_the_stripe.contains(&(Kind::Plugin(ColorRole::Info), 3..4)),
        "{of_the_stripe:?}"
    );
}

/// PL-8, SEC-1: an icon stands beside its line, one of a line, says what the plugin says and whose it is, and a press runs
/// its command; one without a command is a picture. The lane is there with the source, before the first icon, and goes
/// with it.
#[test]
fn s7_pl8_an_icon_on_the_margin_says_whose_it_is_and_runs_its_command() {
    let (_project, mut rt, ran) = started(false);
    let text_starts_at = |rt: &Runtime<State>| {
        let id = rt.state.editor.front().unwrap().id;
        element(rt, &crate::editor::body::text_key(id)).rect[0]
    };
    let with_a_lane = text_starts_at(&rt);
    let version = version_of(&rt);
    set(
        &rt,
        version,
        vec![icon(1, Some(FIX)), icon(1, None), icon(3, None)],
    );
    until_marks(&mut rt, 3);
    assert_eq!(text_starts_at(&rt), with_a_lane, "the text does not move");
    let shown = element(&rt, &icon_key(1));
    assert_eq!(
        shown.accessible_name.as_deref(),
        Some("Left in line 2 — Marks")
    );
    assert_eq!(shown.role, "button", "the first one of the line");
    assert_eq!(element(&rt, &icon_key(3)).role, "img");
    click(&mut rt, &icon_key(1));
    wait_until(&mut rt, "the command ran", |_| {
        !ran.lock().unwrap().is_empty()
    });
    assert_eq!(*ran.lock().unwrap(), [format!("run {FIX}")]);

    // A text that the plugin does not hear about has no lane.
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    let only = |language: &str| {
        let listener = DocumentListener {
            languages: vec![language.into()],
            selections: false,
        };
        let source = decoration_source("acme.other.source");
        plugin("acme.other", vec![source.into(), listener.into()])
    };
    registry.unregister(PLUGIN).unwrap();
    until_marks(&mut rt, 0);
    for (language, has_it) in [("markdown", false), ("typescript", true)] {
        let mut other = only(language);
        other.handlers = handlers(|_| std::future::ready(Ok(())));
        registry.register(other, TrustLevel::ThirdParty).unwrap();
        settle(&mut rt, 20);
        assert_eq!(text_starts_at(&rt) == with_a_lane, has_it, "{language}");
        registry.unregister("acme.other").unwrap();
        settle(&mut rt, 20);
    }
    until_marks(&mut rt, 0);
    settle(&mut rt, 2);
    assert!(rt.find(&icon_key(1)).is_none());
    assert!(text_starts_at(&rt) < with_a_lane, "nor does its lane stay");
}

/// PL-8: the marks go with what is typed until the plugin sets others: typed before a word they move, typed at its ends
/// they do not grow, typed inside they do. Marks that the plugin made for an earlier version come where their words are
/// now.
#[test]
fn s7_pl8_the_marks_go_with_the_edits() {
    let (_project, mut rt, _) = started(false);
    let before = version_of(&rt);
    set(
        &rt,
        before,
        vec![mark(1, DecorationKind::Faded), icon(3, None)],
    );
    until_marks(&mut rt, 2);
    let words = |two: (usize, &str), four: usize| {
        vec![(two.0, two.1.to_owned()), (four, "four".to_owned())]
    };
    select(&mut rt, 0..0);
    type_text(&mut rt, "// a line\n");
    assert_eq!(marked(&rt.state), words((2, "two"), 4));
    assert!(rt.find(&icon_key(4)).is_some() && rt.find(&icon_key(3)).is_none());
    let at = rt
        .state
        .editor
        .front()
        .unwrap()
        .snapshot
        .find("two")
        .unwrap();
    select(&mut rt, at + 1..at + 1);
    type_text(&mut rt, "-");
    assert_eq!(marked(&rt.state), words((2, "t-wo"), 4));
    for end in [at, at + 5] {
        select(&mut rt, end..end);
        type_text(&mut rt, "x");
    }
    assert_eq!(marked(&rt.state), words((2, "t-wo"), 4));

    // The plugin was slow: what it says is about the text before all that.
    set(&rt, before, vec![mark(3, DecorationKind::Strikethrough)]);
    until_marks(&mut rt, 1);
    assert_eq!(marked(&rt.state), [(4, "four".to_owned())]);

    // The beginning of a mark goes with the lines before it: the mark is where they were.
    let text = &rt.state.editor.front().unwrap().snapshot;
    let from = text.find("let three").unwrap();
    let to = text.find("ur;").unwrap();
    select(&mut rt, from..to);
    type_text(&mut rt, "x");
    assert_eq!(marked(&rt.state), [(3, "xur".to_owned())]);
}

/// SEC-1, RS-4: what an icon of a plugin says that reads the clipboard an agent does not read; the person does.
#[test]
fn s7_sec1_an_agent_does_not_read_the_icon_of_a_plugin_with_the_clipboard() {
    for reads_the_clipboard in [false, true] {
        let (_project, mut rt, _) = started(reads_the_clipboard);
        let version = version_of(&rt);
        set(&rt, version, vec![icon(1, None)]);
        until_marks(&mut rt, 1);
        let elements = rt.elements();
        assert!(format!("{elements:?}").contains("Left in line 2"));
        let read = format!("{:?}", Seen::of(&elements, true).elements);
        assert_eq!(read.contains("Left in line 2"), !reads_the_clipboard);
    }
}

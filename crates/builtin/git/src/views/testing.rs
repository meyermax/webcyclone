//! A stage for the tests of the views of the plugin (RS-9, docs/decisions/0163): one view on the whole of a headless
//! runtime of Rune, with a host that writes down the commands its buttons run and the texts of the plugin's resources.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rune::{
    AppSpec, Color, Cx, EditLens, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, Tx,
    TxHandler, el,
};
use webcyclone_plugin_api::icons::Icon;
use webcyclone_view_api::{
    CodeColors, CodeKinds, FileRead, Glyph, Look, MenuLine, NativeView, Texts, ViewHost,
};

/// The size of the stage, and the height of a line of the code on it.
pub(crate) const SIZE: (f32, f32) = (1000., 600.);
pub(crate) const LINE: f32 = 20.;

/// The host of a view of a test.
#[derive(Default)]
pub(crate) struct FakeHost {
    ran: RefCell<Vec<String>>,
    menu: RefCell<Vec<MenuLine>>,
    /// The files of the disk that the view may read.
    pub(crate) files: RefCell<HashMap<String, Vec<u8>>>,
}

impl FakeHost {
    /// The commands that the view ran since the last call.
    pub(crate) fn take_ran(&self) -> Vec<String> {
        self.ran.take()
    }

    /// The same, and they stay for the next call.
    pub(crate) fn ran(&self) -> Vec<String> {
        self.ran.borrow().clone()
    }

    /// The items of the menu that the view opened last: their commands and whether they can be chosen.
    pub(crate) fn take_menu(&self) -> Vec<(String, bool)> {
        let lines = self.menu.take().into_iter();
        let items = lines.filter_map(|line| match line {
            MenuLine::Item {
                command, available, ..
            } => Some((command, available)),
            _ => None,
        });
        items.collect()
    }

    /// The same menu as it was given.
    pub(crate) fn take_menu_lines(&self) -> Vec<MenuLine> {
        self.menu.take()
    }
}

/// The kinds of the test: a digit is a token of the kind 1.
fn kinds(_language: &str, text: &str) -> CodeKinds {
    let digits = text
        .char_indices()
        .filter(|(_, sign)| sign.is_ascii_digit());
    digits.map(|(at, _)| (at..at + 1, 1)).collect()
}

/// The color of the kind 1 on the stage.
pub(crate) fn digit() -> Color {
    Color::srgb(0x00aa_bbcc)
}

impl ViewHost for FakeHost {
    // A picture is a square of its size, filled with its tint.
    fn icon(&self, icon: &Icon, size: f32, _dark: bool, tint: Option<Color>) -> El {
        let picture = el().size(size, size).test_id(format!("{icon:?}"));
        picture.fill(tint.unwrap_or(Color::TRANSPARENT))
    }

    fn glyph(&self, glyph: Glyph, size: f32, _dark: bool, tint: Option<Color>) -> El {
        let picture = el().size(size, size).test_id(format!("{glyph:?}"));
        picture.fill(tint.unwrap_or(Color::TRANSPARENT))
    }

    fn run(&self, command: &str) {
        self.ran.borrow_mut().push(command.to_owned());
    }

    fn shortcut(&self, _command: &str) -> Option<String> {
        None
    }

    fn field(&self, key: &str, input: El) -> El {
        let (lens, changed) = (key.to_owned(), key.to_owned());
        // The test holds what it asks of the view, not the view itself, when the view has a field.
        let lens = rune::edit_access_opt(move |stage: &mut Stage| {
            Rc::get_mut(&mut stage.view)?.field(&lens)
        });
        let typed = move |stage: &mut Stage, _tx: &mut Tx| stage.view.typed(&changed);
        input
            .on_edit_handler(EditLens::new_opt(lens))
            .on_input_change_handler(TxHandler::new(typed))
    }

    fn scroll_bar(&self, viewport: El, _sideways: bool, _look: &Look) -> El {
        viewport
    }

    fn open_menu(&self, _at: (f32, f32), lines: Vec<MenuLine>) {
        *self.menu.borrow_mut() = lines;
    }

    fn read_file(&self, path: &str, done: FileRead) {
        let read = self.files.borrow().get(path).cloned();
        thread::spawn(move || done(read.ok_or_else(|| "gone".into())));
    }

    fn code_colors(&self) -> CodeColors {
        CodeColors {
            kinds,
            palette: |look| vec![look.text(), digit()],
        }
    }
}

/// The texts of the resources of the plugin: its tables and their lines `name = "text"`.
pub(crate) fn texts() -> Texts {
    let mut table = "";
    let mut texts = std::collections::HashMap::new();
    for line in include_str!("../../locales/en.toml").lines() {
        let name = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'));
        if let Some(name) = name {
            table = name;
        } else if let Some((name, text)) = line.split_once(" = \"") {
            let text = text.strip_suffix('"').unwrap_or(text).replace("\\\"", "\"");
            texts.insert(format!("{table}.{name}"), text);
        }
    }
    Arc::new(move |key| {
        texts
            .get(key)
            .unwrap_or_else(|| panic!("no text {key}"))
            .clone()
    })
}

/// The state of the runtime: the view.
pub(crate) struct Stage {
    pub(crate) view: Rc<dyn NativeView>,
    pub(crate) look: Look,
    /// The element that gets the focus in the next frame.
    focus: Option<String>,
}

/// The view on a stage of a size, in a theme: made ready as the window does it, and one frame drawn.
pub(crate) fn stage_of(
    view: Rc<dyn NativeView>,
    size: (f32, f32),
    dark: bool,
) -> (Runtime<Stage>, Rc<FakeHost>) {
    let host = Rc::new(FakeHost::default());
    view.texts(texts());
    view.host(host.clone());
    view.connect(Arc::new(|| {}));
    let mut look = Look::standard(dark);
    (look.code_size, look.code_line) = (13., LINE);
    let spec = AppSpec {
        poll: Some(|stage: &mut Stage, now: f64, tx: &mut Tx| {
            let changed = stage.view.poll(now);
            stage.view.settle(tx);
            if let Some(key) = stage.focus.take() {
                tx.focus(key, false);
            }
            changed
        }),
        ..AppSpec::without_init("test", size, |stage: &Stage, _: &mut Cx<Stage>| {
            stage.view.view(&stage.look)
        })
    };
    let mut rt = spec
        .with_state(Stage {
            view,
            look,
            focus: None,
        })
        .headless_runtime(size, Env::new(dark, 2.));
    rt.frame(0.);
    (rt, host)
}

pub(crate) fn settle(rt: &mut Runtime<Stage>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1. / 60.);
    }
    let unreadable = unreadable(rt);
    assert!(unreadable.is_empty(), "white on white: {unreadable:?}");
}

/// The words that nobody gave a color: they are white, which a light window does not show unless they stand on a button.
fn unreadable(rt: &Runtime<Stage>) -> Vec<String> {
    if rt.state.look.dark {
        return Vec::new();
    }
    let is_light = |color: Color| color.a > 0.5 && color.r.min(color.g).min(color.b) > 0.7;
    let elements = rt.elements().into_iter();
    let unreadable = elements.filter(|it| {
        let is_white = it.text_color == Some(Color::WHITE) && !it.exiting;
        is_white && it.effective_fill.is_none_or(is_light)
    });
    let words = unreadable.filter_map(|it| it.text);
    words.filter(|words| !words.trim().is_empty()).collect()
}

/// Frames until the condition holds: the threads of a view work in real time.
pub(crate) fn wait_until(
    rt: &mut Runtime<Stage>,
    what: &str,
    holds: impl Fn(&Runtime<Stage>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.frame(1. / 60.);
        if holds(rt) {
            settle(rt, 2);
            return;
        }
        assert!(Instant::now() < deadline, "waited in vain: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// The time a view is given to do what it must not: a test that nothing happens waits for it.
pub(crate) fn a_while(rt: &mut Runtime<Stage>) {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        thread::sleep(Duration::from_millis(5));
    }
}

/// The element with a key; not one that is gone, which Rune still draws for a moment.
pub(crate) fn found(rt: &Runtime<Stage>, key: &str) -> Option<ElementInfo> {
    let mut elements = rt.elements().into_iter();
    elements.find(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

pub(crate) fn element(rt: &Runtime<Stage>, key: &str) -> ElementInfo {
    found(rt, key).unwrap_or_else(|| panic!("no element {key}"))
}

/// The pictures in the element with a key, from the left: what each is, its side and its color.
pub(crate) fn pictures_in(rt: &Runtime<Stage>, key: &str) -> Vec<(String, f32, Color)> {
    let own = format!("{}/", element(rt, key).path);
    let elements = rt.elements().into_iter();
    let inside = elements.filter(|it| !it.exiting && it.path.starts_with(&own));
    let mut pictures: Vec<_> = inside
        .filter_map(|it| Some((it.rect, it.test_id?, it.fill)))
        .collect();
    pictures.sort_by(|(one, ..), (other, ..)| one[0].total_cmp(&other[0]));
    let shown = pictures.into_iter();
    shown.map(|(at, name, tint)| (name, at[2], tint)).collect()
}

/// The rows of the list `list` as they are drawn, from the top; not the ones a collapsed row takes away, which Rune still
/// draws for a moment.
pub(crate) fn rows_of(rt: &Runtime<Stage>, list: &str) -> Vec<ElementInfo> {
    let elements = rt.elements().into_iter();
    let is_row = |element: &ElementInfo| ["treeitem", "listitem"].contains(&element.role);
    let mut rows: Vec<ElementInfo> = elements
        .filter(|element| is_row(element) && !element.exiting && element.path.contains(list))
        .collect();
    rows.sort_by(|one, other| one.rect[1].total_cmp(&other.rect[1]));
    rows
}

/// The texts in an element, or its own, from the left, and from the top where they are under each other.
pub(crate) fn words_of(rt: &Runtime<Stage>, of: &ElementInfo) -> Vec<String> {
    let own = format!("{}/", of.path);
    let elements = rt.elements().into_iter();
    let inside = elements.filter(|element| {
        !element.exiting && (element.path == of.path || element.path.starts_with(&own))
    });
    let texts = inside.filter_map(|element| Some((element.rect, element.text?)));
    let mut texts: Vec<([f32; 4], String)> = texts.collect();
    texts.sort_by(|(one, _), (other, _)| {
        let is_beside = one[1] < other[1] + other[3] && other[1] < one[1] + one[3];
        match is_beside {
            true => one[0].total_cmp(&other[0]),
            false => one[1].total_cmp(&other[1]),
        }
    });
    texts.into_iter().map(|(_, text)| text).collect()
}

/// What a reader of the screen is told of the element with a key.
pub(crate) fn told(rt: &Runtime<Stage>, key: &str) -> Option<rune::rune_json::Value> {
    fn find(value: &rune::rune_json::Value, key: &str) -> Option<rune::rune_json::Value> {
        if value.get("key").and_then(|found| found.as_str()) == Some(key) {
            return Some(value.clone());
        }
        let children = value.get("children")?.as_array()?;
        children.iter().find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key)
}

/// The name of an element for a reader of the screen.
pub(crate) fn label(rt: &Runtime<Stage>, key: &str) -> Option<String> {
    let found = found(rt, key)?;
    found.accessible_name.or(found.label).or(found.text)
}

/// The states of an element for a reader of the screen: `checked`, `selected`, `disabled`.
fn states(rt: &Runtime<Stage>, key: &str) -> Vec<String> {
    let told = told(rt, key).unwrap_or_default();
    let states = told.get("states").and_then(|states| states.as_array());
    let states = states.unwrap_or_default().iter();
    states
        .filter_map(|state| state.as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn is_checked(rt: &Runtime<Stage>, key: &str) -> Option<String> {
    let mut states = states(rt, key).into_iter();
    states.find(|state| ["checked", "unchecked", "mixed"].contains(&state.as_str()))
}

pub(crate) fn is_selected(rt: &Runtime<Stage>, key: &str) -> bool {
    states(rt, key).iter().any(|state| state == "selected")
}

pub(crate) fn is_off(rt: &Runtime<Stage>, key: &str) -> bool {
    element(rt, key).disabled
}

pub(crate) fn click(rt: &mut Runtime<Stage>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    // A person presses what they see: not what is scrolled away or lies under an edge.
    let [left, top, width, height] = element(rt, key).visible;
    let is_seen = x >= left && x <= left + width && y >= top && y <= top + height;
    assert!(
        is_seen,
        "{key} at {x}, {y} is out of sight: {:?}",
        element(rt, key).visible
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 2);
}

/// The focus comes to an element, as the window gives it to a view.
pub(crate) fn focus(rt: &mut Runtime<Stage>, key: &str) {
    rt.state.focus = Some(key.to_owned());
    rt.invalidate();
    settle(rt, 2);
    assert!(element(rt, key).focused, "the focus is in {key}");
}

/// Two clicks of a person, one after the other.
pub(crate) fn double_click(rt: &mut Runtime<Stage>, key: &str) {
    click(rt, key);
    click(rt, key);
}

/// A click of the right button.
pub(crate) fn right_click(rt: &mut Runtime<Stage>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
}

pub(crate) fn press(rt: &mut Runtime<Stage>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

/// A command of the view, as the window routes it to the view with the focus.
pub(crate) fn run(rt: &mut Runtime<Stage>, command: &str) {
    let ran = rt.state.view.run(command, Vec::new());
    ran.unwrap_or_else(|error| panic!("{command}: {error}"));
    rt.invalidate();
    settle(rt, 2);
}

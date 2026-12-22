//! A stage for the tests of the views of the plugin (RS-9, docs/decisions/0163): one view on the whole of a headless
//! runtime of Rune, with a host that writes down the commands its buttons run and the texts of the plugin's resources.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rune::{AppSpec, Color, Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, Tx, el};
use webcyclone_plugin_api::icons::Icon;
use webcyclone_view_api::{CodeColors, CodeKinds, Glyph, Look, NativeView, Texts, ViewHost};

/// The size of the stage, and the height of a line of the code on it.
pub(crate) const SIZE: (f32, f32) = (1000., 600.);
pub(crate) const LINE: f32 = 20.;

/// The host of a view of a test.
#[derive(Default)]
pub(crate) struct FakeHost {
    ran: RefCell<Vec<String>>,
}

impl FakeHost {
    /// The commands that the view ran since the last call.
    pub(crate) fn take_ran(&self) -> Vec<String> {
        self.ran.take()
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
    fn icon(&self, icon: &Icon, size: f32, _dark: bool, _tint: Option<Color>) -> El {
        el().size(size, size).test_id(format!("{icon:?}"))
    }

    fn glyph(&self, glyph: Glyph, size: f32, _dark: bool, _tint: Option<Color>) -> El {
        el().size(size, size).test_id(format!("{glyph:?}"))
    }

    fn run(&self, command: &str) {
        self.ran.borrow_mut().push(command.to_owned());
    }

    fn shortcut(&self, _command: &str) -> Option<String> {
        None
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
    look: Look,
}

/// The view on the stage: made ready as the window does it, and one frame drawn.
pub(crate) fn stage(view: Rc<dyn NativeView>) -> (Runtime<Stage>, Rc<FakeHost>) {
    let host = Rc::new(FakeHost::default());
    view.texts(texts());
    view.host(host.clone());
    view.connect(Arc::new(|| {}));
    let mut look = Look::standard(false);
    (look.code_size, look.code_line) = (13., LINE);
    let spec = AppSpec {
        poll: Some(|stage: &mut Stage, now: f64, tx: &mut Tx| {
            let changed = stage.view.poll(now);
            stage.view.settle(tx);
            changed
        }),
        ..AppSpec::without_init("test", SIZE, |stage: &Stage, _: &mut Cx<Stage>| {
            stage.view.view(&stage.look)
        })
    };
    let mut rt = spec
        .with_state(Stage { view, look })
        .headless_runtime(SIZE, Env::new(false, 2.));
    rt.frame(0.);
    (rt, host)
}

pub(crate) fn settle(rt: &mut Runtime<Stage>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1. / 60.);
    }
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

/// The element with a key.
pub(crate) fn found(rt: &Runtime<Stage>, key: &str) -> Option<ElementInfo> {
    let mut elements = rt.elements().into_iter();
    elements.find(|element| element.key.as_deref() == Some(key))
}

pub(crate) fn element(rt: &Runtime<Stage>, key: &str) -> ElementInfo {
    found(rt, key).unwrap_or_else(|| panic!("no element {key}"))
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

pub(crate) fn click(rt: &mut Runtime<Stage>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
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

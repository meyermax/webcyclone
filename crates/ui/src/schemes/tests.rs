//! U43: Quick Switch Scheme and the zoom of the window.

use webcyclone_core::{
    TrustLevel,
    api::{
        themes::{Appearance, Color, ColorRole, Theme, ThemeColor},
        values::Value,
    },
    testing as core_testing,
};

use super::*;
use crate::testing::{
    TestProject, click, focused, headless, open_file, press_keys, rect, settle, until_open,
    wait_until,
};

/// The window of a project with a light and a dark theme.
struct Window {
    project: TestProject,
    rt: rune::Runtime<State>,
}

impl Window {
    fn new(settings: &str) -> Self {
        let project = TestProject::new().file("a.txt", "one").settings(settings);
        let mut rt = headless(State::opening(project.startup(), None), false);
        until_open(&mut rt);
        let theme = |id: &str, appearance, red| {
            Theme {
                id: id.into(),
                name_key: id.replace("themes.", ""),
                appearance,
                colors: vec![ThemeColor {
                    role: ColorRole::Accent,
                    color: Color {
                        red,
                        green: 0,
                        blue: 0,
                        alpha: 255,
                    },
                }],
            }
            .into()
        };
        let contributions = vec![
            theme(theme::LIGHT_THEME, Appearance::Light, 10),
            theme(theme::DARK_THEME, Appearance::Dark, 20),
        ];
        let mut plugin = core_testing::plugin("themes", contributions);
        plugin.manifest.strings[0].toml =
            "name = \"Themes\"\nlight = \"Day\"\ndark = \"Night\"\n".into();
        plugin.manifest.name_key = "name".into();
        let registry = rt.state.project.as_ref().unwrap().registry.clone();
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        open_file(&mut rt, "a.txt");
        wait_until(&mut rt, "the light theme", |s| {
            s.look.id == theme::LIGHT_THEME
        });
        Self { project, rt }
    }

    fn press(&mut self, keys: &str) {
        press_keys(&mut self.rt, keys);
        settle(&mut self.rt, 3);
    }

    fn list(&self) -> &Schemes {
        &self.rt.state.schemes
    }

    fn look(&self) -> &str {
        &self.rt.state.look.id
    }

    fn value(&self, key: &str) -> Value {
        let project = self.rt.state.project.as_ref().unwrap();
        project.settings.get(key.into()).unwrap()
    }

    /// The file of the settings of the person, once it is this text.
    fn written(&mut self, text: &str) {
        let file = self.project.paths().settings();
        wait_until(&mut self.rt, text, |_| {
            std::fs::read_to_string(&file).is_ok_and(|read| read == text)
        });
    }
}

/// U43, UI-108: the keys open the list of what can be switched, Right and Enter go into it, Left comes back; the theme that
/// counts now is the highlighted one.
#[test]
fn u43_ui108_the_list_goes_into_the_themes_and_back() {
    let mut window = Window::new("");
    let before = focused(&mut window.rt);
    window.press("ctrl-`");
    assert_eq!(
        window.list().titles(),
        ["Theme", "Editor Color Scheme", "Zoom IDE", "View Mode"]
    );
    assert_eq!(window.list().highlighted(), Some("Theme"));
    assert_eq!(focused(&mut window.rt).as_deref(), Some(LIST_ID));
    window.press("right");
    assert_eq!(window.list().titles(), ["As the System", "Day", "Night"]);
    assert_eq!(window.list().highlighted(), Some("As the System"));
    window.press("left");
    window.press("up");
    assert_eq!(
        window.list().highlighted(),
        Some("View Mode"),
        "around the end"
    );
    window.press("up");
    window.press("enter");
    assert_eq!(window.list().highlighted(), Some("100%"));
    window.press("left");
    assert_eq!(
        window.list().highlighted(),
        Some("Zoom IDE"),
        "where it was"
    );
    window.press("escape");
    assert!(!window.list().is_open());
    assert_eq!(focused(&mut window.rt), before, "the focus is back");
    window.press("ctrl-`");
    window.press("ctrl-`");
    assert!(!window.list().is_open(), "the same keys close it");
}

/// U43, UI-108: the window has the highlighted theme at once; Escape and Left take it back, Enter writes it.
#[test]
fn u43_ui108_a_theme_is_seen_before_it_is_chosen() {
    let mut window = Window::new("");
    let font = window.rt.state.look.code_family.clone();
    window.press("ctrl-`");
    window.press("enter");
    window.press("up");
    assert_eq!(window.list().highlighted(), Some("Night"));
    assert_eq!(window.look(), theme::DARK_THEME);
    assert_eq!(
        window.rt.state.scheme_dark,
        Some(true),
        "the system is told"
    );
    assert_eq!(window.rt.state.look.code_family, font);
    assert_eq!(window.value(THEME_SETTING), Value::from(""), "only seen");
    window.press("left");
    assert_eq!(window.look(), theme::LIGHT_THEME);
    window.press("enter");
    window.press("up");
    window.press("escape");
    assert_eq!(window.look(), theme::LIGHT_THEME);
    assert!(!window.list().is_open());

    window.press("ctrl-`");
    window.press("1");
    window.press("3");
    assert!(!window.list().is_open(), "a digit chooses");
    assert_eq!(window.value(THEME_SETTING), Value::from(theme::DARK_THEME));
    assert_eq!(window.look(), theme::DARK_THEME);
    window.written("[ui]\ntheme = \"themes.dark\"\n");
}

/// U43, UI-106: the keys make the whole window bigger and smaller, step by step to the ends, and as it was; the setting has
/// the size.
#[test]
fn u43_ui106_the_keys_change_the_size_of_the_window() {
    let mut window = Window::new("[ui]\nzoom = 175\n");
    wait_until(&mut window.rt, "the size of the settings", |s| {
        zoom(s) == 1.75
    });
    window.press("ctrl-alt-=");
    assert_eq!(window.value(ZOOM_SETTING), Value::Integer(200));
    assert_eq!(zoom(&window.rt.state), 2.);
    window.press("ctrl-alt-=");
    assert_eq!(window.value(ZOOM_SETTING), Value::Integer(200), "the end");
    // The window is laid out as one of half the size: a bar as high as ever is half as wide.
    let shape = |window: &Window| {
        let bar = rect(&window.rt, "status-bar");
        bar[2] / bar[3]
    };
    let big = shape(&window);
    window.press("ctrl-alt-0");
    assert_eq!(zoom(&window.rt.state), 1.);
    assert!((shape(&window) - 2. * big).abs() < 0.1, "{big}");
    window.press("ctrl-alt--");
    assert_eq!(window.value(ZOOM_SETTING), Value::Integer(90));
    window.written("[ui]\nzoom = 90\n");
}

/// U43, UI-106, UI-108: a size is seen before it is chosen too, and a press on a line chooses it.
#[test]
fn u43_ui108_a_size_is_seen_before_it_is_chosen() {
    let mut window = Window::new("");
    window.press("ctrl-`");
    window.press("3");
    window.press("down");
    assert_eq!(window.list().highlighted(), Some("110%"));
    assert_eq!(zoom(&window.rt.state), 1.1);
    assert_eq!(window.value(ZOOM_SETTING), Value::Integer(100));
    window.press("escape");
    settle(&mut window.rt, 2);
    assert_eq!(zoom(&window.rt.state), 1.);
    window.press("ctrl-`");
    click(&mut window.rt, &line_key(2));
    settle(&mut window.rt, 3);
    click(&mut window.rt, &line_key(5));
    settle(&mut window.rt, 3);
    assert_eq!(window.value(ZOOM_SETTING), Value::Integer(125));
    assert!(!window.list().is_open());
}

/// U43: the steps between the sizes, also from one that is not in the list.
#[test]
fn u43_ui106_the_next_size() {
    assert_eq!(stepped(100, true), 110);
    assert_eq!(stepped(100, false), 90);
    assert_eq!(stepped(200, true), 200);
    assert_eq!(stepped(70, false), 70);
    assert_eq!(stepped(130, true), 150);
    assert_eq!(stepped(130, false), 125);
}

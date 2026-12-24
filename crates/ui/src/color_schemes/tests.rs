//! U44: the color schemes of the code.

use std::path::PathBuf;

use rune::{Key, KeyEvent, Mods, PaintCommand};
use webcyclone_core::{SettingsLayer, api::values::Value};

use super::{
    page::{
        DELETE_ID, DELETE_NO_ID, DELETE_YES_ID, DUPLICATE_ID, LANGUAGE_ID, NAME_ID, RENAME_ID,
        RESET_ID, part_key,
    },
    *,
};
use crate::{
    schemes::QUICK_SWITCH,
    settings_window::{Page, SETTINGS_WINDOW_ID, open_at},
    testing::{
        TestProject, click, element, element_text, focused, headless, open_file, press_keys,
        settle, type_text, until_open, wait_until,
    },
};

const NIGHT: &str = "\
appearance = \"dark\"

[colors]
text = \"#010203\"
keyword = \"#102030\"

[languages.json]
string = \"#aa00bb\"
";

struct Window {
    project: TestProject,
    rt: rune::Runtime<State>,
}

impl Window {
    /// The window of a project with a file of the code; the person has these schemes and settings.
    fn new(schemes: &[(&str, &str)], settings: &str) -> Self {
        let project = TestProject::new()
            .file("a.ts", "const a = 'b';\n")
            .file("b.json", "{\"a\": \"b\"}\n")
            .settings(settings);
        let directory = project.paths().config_dir().join(disk::DIRECTORY);
        std::fs::create_dir_all(&directory).unwrap();
        for (name, text) in schemes {
            std::fs::write(directory.join(format!("{name}.toml")), text).unwrap();
        }
        let mut rt = headless(State::opening(project.startup(), None), false);
        until_open(&mut rt);
        open_file(&mut rt, "a.ts");
        let count = schemes.len();
        wait_until(&mut rt, "the schemes are read", |s| {
            s.color_schemes.schemes.len() == count
        });
        settle(&mut rt, 2);
        Self { project, rt }
    }

    fn file(&self, name: &str) -> PathBuf {
        let directory = self.project.paths().config_dir().join(disk::DIRECTORY);
        directory.join(format!("{name}.toml"))
    }

    /// The file of a scheme, once it is as expected; `None`: there is none.
    fn written(&mut self, name: &str, holds: impl Fn(Option<&str>) -> bool) {
        let file = self.file(name);
        wait_until(&mut self.rt, &format!("the file of {name}"), |_| {
            holds(std::fs::read_to_string(&file).ok().as_deref())
        });
        settle(&mut self.rt, 3);
    }

    fn color(&self, language: &str, kind: Syntax) -> String {
        hex(code_theme(&self.rt.state.look, language).color(kind))
    }

    fn chosen(&mut self, name: &str) {
        wait_until(&mut self.rt, &format!("the scheme {name}"), |s| {
            chosen(s) == name
        });
        settle(&mut self.rt, 3);
    }

    /// The page of the color schemes.
    fn page(&mut self) {
        self.rt.update(|s, tx| open_at(s, Page::COLOR_SCHEME, tx));
        settle(&mut self.rt, 30);
        assert!(self.rt.find(DUPLICATE_ID).is_some());
    }

    fn press(&mut self, key: &str) {
        let shown = key.to_owned();
        self.rt.update(move |_, tx| tx.scroll_into_view(shown));
        settle(&mut self.rt, 20);
        click(&mut self.rt, key);
        settle(&mut self.rt, 3);
    }

    /// Types a color into the field of the picker.
    fn type_a_color(&mut self, color: &str) {
        self.press("hex");
        press_keys(&mut self.rt, "cmd-a");
        type_text(&mut self.rt, color);
        press_keys(&mut self.rt, "enter");
        settle(&mut self.rt, 3);
    }
}

fn code_theme(look: &Look, language: &str) -> SyntaxTheme {
    crate::editor::code::syntax_theme(look, language)
}

fn hex(color: Color) -> String {
    color.hex()[..7].to_owned()
}

/// U44: a file and its scheme are one another; what is wrong is said with its line and left out, the rest counts.
#[test]
fn u44_ui110_the_file_of_a_scheme() {
    let (scheme, errors) = file::parse(NIGHT, "Night", "Night.toml");
    assert_eq!(errors, []);
    assert_eq!((scheme.name.as_str(), scheme.is_dark), ("Night", true));
    assert_eq!(scheme.color("text", None), Some(0x0001_0203));
    assert_eq!(scheme.color("string", None), None);
    assert_eq!(scheme.color("string", group_of("jsonc")), Some(0x00aa_00bb));
    assert_eq!(scheme.color("keyword", group_of("json")), Some(0x0010_2030));
    let text = file::text(&scheme);
    assert!(
        text.ends_with(&NIGHT[NIGHT.find("\n\n").unwrap()..]),
        "{text}"
    );
    assert_eq!(file::parse(&text, "Night", "").0, scheme);

    let wrong = "appearance = \"gray\"\n[colors]\nkeyword = \"red\"\nstring = \"#0af\"\nwords = \"#000000\"\n\
                 [languages.rust]\nkeyword = \"#000000\"\n[more]\n";
    let (scheme, errors) = file::parse(wrong, "Odd", "Odd.toml");
    let places: Vec<&str> = errors.iter().map(|error| error.place.as_str()).collect();
    let at = |line: usize| format!("file Odd.toml, line {line}");
    let mut places: Vec<String> = places.into_iter().map(str::to_owned).collect();
    places.sort();
    assert_eq!(places, [at(1), at(3), at(5), at(6), at(8)]);
    assert_eq!(scheme.colors, Colors::from([("string", 0x0000_aaff)]));
    let (scheme, errors) = file::parse("[colors\n", "Odd", "Odd.toml");
    assert!(!errors.is_empty() && scheme.colors.is_empty());
}

/// U44: a name is one a file can have on every system.
#[test]
fn u44_ui110_a_name_of_a_scheme() {
    for name in ["Night", "My colors 2", "Ночь", "a.b"] {
        assert!(file::is_a_name(name), "{name}");
    }
    let long = "a".repeat(81);
    for name in [
        "", " a", "a ", ".a", "a.", "a/b", "a\\b", "a:b", "a\nb", "a#b", &long,
    ] {
        assert!(!file::is_a_name(name), "{name:?}");
    }
}

/// U44, UI-110: the scheme of the settings gives the code its colors, a language of its own ones first; the theme stays.
/// The colors are the ones that are painted in the editor.
#[test]
fn u44_ui110_the_code_has_the_colors_of_the_scheme() {
    let mut window = Window::new(&[("Night", NIGHT)], "[editor]\ncolor-scheme = \"Night\"\n");
    assert_eq!(window.color("typescript", Syntax::Keyword), "#102030");
    assert_eq!(window.color("json", Syntax::String), "#aa00bb");
    let of_the_theme = Look {
        id: String::new(),
        ..window.rt.state.look.clone()
    };
    let string = hex(code_theme(&of_the_theme, "typescript").color(Syntax::String));
    assert_eq!(window.color("typescript", Syntax::String), string);
    assert_eq!(window.color("typescript", Syntax::Punctuation), "#010203");
    assert_eq!(window.rt.state.look.text(), of_the_theme.text());

    let painted = |window: &mut Window, line: &str, word: &str| {
        let painted = window.rt.frame_snapshot(1. / 60.).snapshot;
        let mut runs = painted.commands.iter().filter_map(|command| match command {
            PaintCommand::Text(run) if run.display.starts_with(line) => Some(run),
            _ => None,
        });
        let run = runs.find(|run| run.display[run.bytes.clone()].contains(word));
        hex(run.unwrap_or_else(|| panic!("{word} is not painted")).color)
    };
    assert_eq!(painted(&mut window, "const a", "const"), "#102030");
    assert_eq!(painted(&mut window, "const a", "'b'"), string);
    open_file(&mut window.rt, "b.json");
    settle(&mut window.rt, 3);
    assert_eq!(painted(&mut window, "{\"a\"", "\"b\""), "#aa00bb");
}

/// U44: views of plugins get the numbers of the kinds with the language in them, so its colors come to them too.
#[test]
fn u44_ui110_the_views_of_plugins_have_the_colors_of_the_language() {
    let window = Window::new(&[("Night", NIGHT)], "[editor]\ncolor-scheme = \"Night\"\n");
    let colors = crate::editor::code::code_colors();
    let palette = (colors.palette)(&window.rt.state.look);
    let of = |language: &str, text: &str, at: usize| {
        let kinds = (colors.kinds)(language, text);
        let (_, kind) = kinds.iter().find(|(range, _)| range.contains(&at)).unwrap();
        hex(palette[usize::from(*kind)])
    };
    assert_eq!(of("json", "[\"b\"]", 2), "#aa00bb");
    let string = window.color("typescript", Syntax::String);
    assert_eq!(of("typescript", "let a = 'b'", 9), string);
    assert_eq!(of("typescript", "let a = 'b'", 0), "#102030");
}

/// U44: a change of the file comes to the open window, a file that goes takes its colors away, and what is wrong in a file
/// is said in a card.
#[test]
fn u44_ui110_the_files_are_followed() {
    let mut window = Window::new(&[("Night", NIGHT)], "[editor]\ncolor-scheme = \"night\"\n");
    assert_eq!(
        window.color("css", Syntax::Keyword),
        "#102030",
        "any capitals"
    );
    let file = window.file("Night");
    std::fs::write(&file, "[colors]\nkeyword = \"#445566\"\nstring = 5\n").unwrap();
    wait_until(&mut window.rt, "the new color", |s| {
        hex(code_theme(&s.look, "css").color(Syntax::Keyword)) == "#445566"
    });
    settle(&mut window.rt, 3);
    let errors = &window.rt.state.color_schemes.errors;
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].place.ends_with("Night.toml, line 3"),
        "{errors:?}"
    );
    std::fs::remove_file(&file).unwrap();
    wait_until(&mut window.rt, "the colors of the theme", |s| {
        s.color_schemes.schemes.is_empty() && of(&s.look).is_none()
    });
    assert!(window.rt.state.color_schemes.errors.is_empty());
}

/// U44, UI-110: Duplicate makes a scheme of one's own out of the colors of the theme and asks for its name; Rename and
/// Delete change its file and the setting.
#[test]
fn u44_ui110_a_scheme_is_duplicated_renamed_and_deleted() {
    let mut window = Window::new(&[("Taken", "")], "");
    window.page();
    assert!(
        window.rt.find(RENAME_ID).is_none(),
        "the theme has its name"
    );
    window.press(DUPLICATE_ID);
    window.chosen("Theme colors copy");
    window.written("Theme colors copy", |text| {
        text.is_some_and(|text| text.contains("appearance = \"light\""))
    });
    assert_eq!(focused(&mut window.rt).as_deref(), Some(NAME_ID));
    // The name is selected: what is typed takes its place.
    type_text(&mut window.rt, "taken");
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 2);
    let row = element_text(&window.rt, "color-scheme").unwrap();
    assert!(row.contains("There is a scheme of this name"), "{row}");
    press_keys(&mut window.rt, "cmd-a");
    type_text(&mut window.rt, "a/b");
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 2);
    let row = element_text(&window.rt, "color-scheme").unwrap();
    assert!(row.contains("The name is the one of a file"), "{row}");
    press_keys(&mut window.rt, "cmd-a");
    type_text(&mut window.rt, "Mine");
    press_keys(&mut window.rt, "enter");
    window.chosen("Mine");
    window.written("Mine", |text| text.is_some());
    window.written("Theme colors copy", |text| text.is_none());
    assert_eq!(window.rt.state.color_schemes.names(), ["Mine", "Taken"]);

    // The same name with other capitals is the same file on most disks.
    window.press(RENAME_ID);
    press_keys(&mut window.rt, "cmd-a");
    type_text(&mut window.rt, "MINE");
    press_keys(&mut window.rt, "enter");
    window.chosen("MINE");
    window.written("MINE", |text| text.is_some());

    window.press(RENAME_ID);
    type_text(&mut window.rt, "Other");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 3);
    assert!(window.rt.find(NAME_ID).is_none());
    assert!(
        window.rt.find(SETTINGS_WINDOW_ID).is_some(),
        "it stays open"
    );

    window.press(DELETE_ID);
    window.press(DELETE_NO_ID);
    assert_eq!(chosen(&window.rt.state), "MINE");
    window.press(DELETE_ID);
    window.press(DELETE_YES_ID);
    window.written("MINE", |text| text.is_none());
    window.chosen("");
    assert_eq!(window.rt.state.color_schemes.names(), ["Taken"]);
    assert!(of(&window.rt.state.look).is_none());
}

/// U44, UI-110: a color is chosen for a part, for every language or for one; it is written, and Reset gives back the one it
/// had.
#[test]
fn u44_ui110_a_color_is_chosen_for_a_part() {
    let mut window = Window::new(&[("Mine", "")], "[editor]\ncolor-scheme = \"Mine\"\n");
    window.page();
    let before = window.color("html", Syntax::Keyword);
    assert!(element(&window.rt, &part_key("text")).selected);
    window.press(&part_key("keyword"));
    assert!(element(&window.rt, &part_key("keyword")).selected);
    window.type_a_color("#123456");
    assert_eq!(window.color("html", Syntax::Keyword), "#123456");
    let has =
        |line: &'static str| move |text: Option<&str>| text.is_some_and(|it| it.contains(line));
    window.written("Mine", has("[colors]\nkeyword = \"#123456\"\n"));

    // Only for JSON.
    window.press(&format!("{LANGUAGE_ID}-trigger"));
    settle(&mut window.rt, 30);
    click(&mut window.rt, &format!("{LANGUAGE_ID}-option-1"));
    settle(&mut window.rt, 30);
    assert!(
        window.rt.find(RESET_ID).is_none(),
        "JSON has none of its own"
    );
    window.type_a_color("#654321");
    assert_eq!(window.color("json", Syntax::Keyword), "#654321");
    assert_eq!(window.color("html", Syntax::Keyword), "#123456");
    window.written("Mine", has("[languages.json]\nkeyword = \"#654321\"\n"));
    window.press(RESET_ID);
    assert_eq!(window.color("json", Syntax::Keyword), "#123456");
    window.written("Mine", |text| {
        text.is_some_and(|text| !text.contains("languages"))
    });

    window.press(&format!("{LANGUAGE_ID}-trigger"));
    settle(&mut window.rt, 30);
    click(&mut window.rt, &format!("{LANGUAGE_ID}-option-every"));
    settle(&mut window.rt, 30);
    window.press(RESET_ID);
    assert_eq!(window.color("html", Syntax::Keyword), before);
    window.written("Mine", |text| {
        text.is_some_and(|text| !text.contains("keyword"))
    });
}

/// U44: a color is seen in the editor while the pointer moves and written when it lets go; Escape gives back the one it
/// had, and a scheme the person is not changing is not written.
#[test]
fn u44_ui110_a_color_is_seen_before_it_is_chosen() {
    let mut window = Window::new(&[("Mine", "")], "[editor]\ncolor-scheme = \"Mine\"\n");
    window.page();
    window.press(&part_key("string"));
    let before = window.color("css", Syntax::String);
    let drag = |window: &mut Window| {
        let [x, y, width, height] = element(&window.rt, "square").rect;
        window.rt.pointer_down(x + width * 0.2, y + height * 0.2);
        window.rt.frame(1. / 60.);
        window.rt.pointer_move(x + width * 0.9, y + height * 0.1);
        settle(&mut window.rt, 2);
    };
    drag(&mut window);
    let seen = window.color("css", Syntax::String);
    assert_ne!(seen, before);
    assert_eq!(std::fs::read_to_string(window.file("Mine")).unwrap(), "");
    window.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    settle(&mut window.rt, 3);
    assert_eq!(window.color("css", Syntax::String), before);
    let scheme = current(&window);
    assert!(scheme.colors.is_empty(), "nothing is left of it");
    window.rt.pointer_up(0., 0.);
    settle(&mut window.rt, 2);

    drag(&mut window);
    let [x, y, width, height] = element(&window.rt, "square").rect;
    window.rt.pointer_up(x + width * 0.9, y + height * 0.1);
    settle(&mut window.rt, 3);
    let line = format!("string = \"{}\"", window.color("css", Syntax::String));
    window.written("Mine", |text| text.is_some_and(|text| text.contains(&line)));
}

fn current(window: &Window) -> Scheme {
    let state = &window.rt.state;
    let scheme = state.color_schemes.named(&chosen(state)).unwrap();
    Scheme::clone(scheme)
}

/// U44, UI-108: the color schemes are in the list of Quick Switch Scheme: the highlighted one is seen, Escape takes it back,
/// Enter writes it.
#[test]
fn u44_ui108_a_color_scheme_is_seen_before_it_is_chosen() {
    let mut window = Window::new(&[("Night", NIGHT), ("Day", "")], "");
    let before = window.color("css", Syntax::Keyword);
    let switch = |window: &mut Window| {
        window.rt.update(|s, tx| {
            crate::window::run_command(s, QUICK_SWITCH, Vec::new(), tx).unwrap();
        });
        settle(&mut window.rt, 3);
        press_keys(&mut window.rt, "2");
        settle(&mut window.rt, 3);
    };
    switch(&mut window);
    let titles = window.rt.state.schemes.titles();
    assert_eq!(titles, ["As the Theme", "Day", "Night"]);
    press_keys(&mut window.rt, "up");
    settle(&mut window.rt, 3);
    assert_eq!(window.color("css", Syntax::Keyword), "#102030");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 3);
    assert_eq!(window.color("css", Syntax::Keyword), before);
    switch(&mut window);
    press_keys(&mut window.rt, "3");
    window.chosen("Night");
    assert_eq!(window.color("css", Syntax::Keyword), "#102030");
}

/// U44, UI-125: a project may have a scheme of the person for its code.
#[test]
fn u44_ui125_a_project_names_a_scheme() {
    let mut window = Window::new(&[("Night", NIGHT)], "");
    let project = window.rt.state.project.as_ref().unwrap();
    let call = project
        .settings
        .set(SettingsLayer::Project, SETTING, Value::from("Night"));
    project.runtime.spawn(Box::pin(async move {
        call.unwrap().await.unwrap();
    }));
    window.chosen("Night");
    assert_eq!(window.color("css", Syntax::Keyword), "#102030");
}

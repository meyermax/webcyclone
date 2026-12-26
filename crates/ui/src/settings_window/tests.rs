//! UI-6, UI-1, RS-3: the settings window on `rune::Runtime` without a screen, with the core on a temporary project. The
//! tests are the ones of `main` (`crates/app/tests/application/settings_window.rs`), their requirement after `rs3_`; the
//! pages of the built-in plugins are tested in the application (`crates/app/tests/windows`).

use std::sync::Mutex;

use rune::Runtime;
use webcyclone_core::{
    TrustLevel,
    api::{
        Plugin,
        settings::{Setting, SettingChoice, Settings as _},
    },
    testing as core_testing, writes,
};

use super::*;
use crate::{
    plugin::FIND_ACTION,
    testing::{
        TestProject, click, element, focused, headless, press_keys, rect, settle, type_text,
        wait_until,
    },
};

mod exchange;

const SIZE: &str = "acme.font-size";
const WRAP: &str = "acme.wrap";
const RATIO: &str = "acme.ratio";
const GREETING: &str = "acme.greeting";
const FORMATTER: &str = "acme.formatter";
const INTERVAL: &str = "ui.double-tap-interval";

/// A plugin with a setting of each kind of field.
fn acme() -> Plugin {
    let setting = |key: &str, default: Value, description: &str| Setting {
        key: key.into(),
        kind: default.kind(),
        default,
        description_key: description.into(),
        choices: Vec::new(),
        program: false,
    };
    let choice = |value: &str, title: &str| SettingChoice {
        value: value.into(),
        title_key: title.into(),
    };
    let contributions = vec![
        setting(SIZE, 14.into(), "size").into(),
        setting(WRAP, false.into(), "wrap").into(),
        setting(RATIO, 1.5.into(), "ratio").into(),
        setting(GREETING, "hello".into(), "greeting").into(),
        Setting {
            choices: vec![choice("server", "server"), choice("prettier", "prettier")],
            ..setting(FORMATTER, "server".into(), "formatter")
        }
        .into(),
    ];
    let mut plugin = core_testing::plugin("acme", contributions);
    plugin.manifest.name_key = "name".into();
    plugin.manifest.strings[0].toml = "name = \"Acme Tools\"\n\
        size = \"The size of the letters in the editor\"\n\
        wrap = \"Long lines go on the next line\"\n\
        ratio = \"How wide the gutter is\"\n\
        greeting = \"What the status bar says\"\n\
        formatter = \"Who formats the code\"\n\
        server = \"Language server\"\n\
        prettier = \"Prettier\"\n"
        .into();
    plugin.handlers = core_testing::handlers(|_| std::future::ready(Ok(())));
    plugin
}

const TOOL: &str = "forge.tool";
const ARGUMENTS: &str = "forge.arguments";
const LANGUAGES: &str = "forge.languages";

/// A plugin that starts a program: its path, its arguments, and a list that has nothing to do with it.
fn forge() -> Plugin {
    let setting = |key: &str, default: Value, program: bool| {
        let setting = Setting {
            key: key.into(),
            kind: default.kind(),
            default,
            description_key: "words".into(),
            choices: Vec::new(),
            program,
        };
        setting.into()
    };
    let contributions = vec![
        setting(TOOL, "".into(), true),
        setting(ARGUMENTS, Value::Texts(Vec::new()), true),
        setting(LANGUAGES, Value::Texts(vec!["json".into()]), false),
    ];
    let mut plugin = core_testing::plugin("forge", contributions);
    plugin.manifest.name_key = "name".into();
    plugin.manifest.strings[0].toml =
        "name = \"Forge\"\nwords = \"A setting of the forge\"\n".into();
    plugin.handlers = core_testing::handlers(|_| std::future::ready(Ok(())));
    plugin
}

/// A binding of the keymap file of the person.
fn bound(keys: &str, command: &str) -> String {
    format!("[[bindings]]\ncommand = \"{command}\"\nkeys = \"{keys}\"\n")
}

fn write_keymap(project: &TestProject, text: &str) {
    std::fs::write(project.paths().keymap(), text).unwrap();
}

struct Window {
    project: TestProject,
    rt: Runtime<State>,
}

impl Window {
    /// The window of a project, its files read.
    fn over(project: TestProject) -> Self {
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the files of the person are read", |s| {
            let project = s.project.as_ref();
            project.is_some_and(|project| project.configuration_read.is_closed())
        });
        settle(&mut rt, 2);
        Self { project, rt }
    }

    fn with_acme(mut self) -> Self {
        let registry = self.core().registry.clone();
        registry.register(acme(), TrustLevel::BuiltIn).unwrap();
        settle(&mut self.rt, 2);
        self
    }

    /// The window with the plugin `forge` and its page of the settings.
    fn at_forge() -> Self {
        let mut window = Self::over(TestProject::new()).with_acme();
        let registry = window.core().registry.clone();
        registry.register(forge(), TrustLevel::BuiltIn).unwrap();
        settle(&mut window.rt, 2);
        window.open();
        window.page("Forge");
        window
    }

    /// Chooses whose settings the window changes: 0 the ones of the person, 1 the ones of the project.
    fn change_the_ones_of(&mut self, scope: usize) {
        click(&mut self.rt, &format!("{SETTINGS_SCOPE_ID}-trigger"));
        settle(&mut self.rt, 30);
        let option = format!("{SETTINGS_SCOPE_ID}-option-{scope}");
        click(&mut self.rt, &option);
        settle(&mut self.rt, 30);
    }

    /// The window with the plugin `acme` and its page of the settings.
    fn at_acme(settings: &str) -> Self {
        let mut window = Self::over(TestProject::new().settings(settings)).with_acme();
        window.open();
        window.page("Acme Tools");
        window
    }

    fn core(&self) -> &Project {
        self.rt.state.project.as_ref().unwrap()
    }

    fn view(&self) -> &SettingsWindow {
        &self.rt.state.settings_window
    }

    fn open(&mut self) {
        press_keys(&mut self.rt, "cmd-,");
        self.wait("the settings window opens", SettingsWindow::is_open);
        // The families of the fonts come from a thread.
        self.wait("the fonts", |view| view.families.code.len() > 2);
        settle(&mut self.rt, 30);
    }

    fn wait(&mut self, what: &str, holds: impl Fn(&SettingsWindow) -> bool) {
        wait_until(&mut self.rt, what, |s| holds(&s.settings_window));
        settle(&mut self.rt, 2);
    }

    fn page(&mut self, name: &str) {
        let page = self.named(name);
        self.press(&page);
        assert_eq!(self.view().page(), Some(&page));
    }

    /// The page of the program or of a plugin with a name; the first of two.
    fn named(&self, name: &str) -> Page {
        let pages = self.view().pages();
        let found = pages.iter().find(|(_, page)| page == name);
        let (page, _) = found.unwrap_or_else(|| panic!("no page {name}: {pages:?}"));
        page.clone()
    }

    /// Presses a page in the tree, as a person does: first the marks of the pages around it that are closed.
    fn press(&mut self, page: &Page) {
        let mut way = page.parents();
        way.push(page.clone());
        for pair in way.windows(2) {
            let tree = self.view().open.as_ref().unwrap().tree();
            if !tree.iter().any(|row| row.page == pair[1]) {
                self.press_in_the_tree(&chevron_key(&pair[0].id()));
            }
        }
        self.press_in_the_tree(&page_key(&page.id()));
    }

    fn press_in_the_tree(&mut self, key: &str) {
        let shown = key.to_owned();
        self.rt.update(move |_, tx| tx.scroll_into_view(shown));
        settle(&mut self.rt, 20);
        click(&mut self.rt, key);
        settle(&mut self.rt, 2);
    }

    /// The names of the pages in the tree, each with a dot for each page it is inside of.
    fn tree(&self) -> Vec<String> {
        let tree = self.view().tree().into_iter();
        tree.map(|(depth, name)| format!("{}{name}", ".".repeat(depth)))
            .collect()
    }

    /// Writes a query into a field of search.
    fn search_in(&mut self, field: &str, query: &str) {
        click(&mut self.rt, field);
        press_keys(&mut self.rt, "cmd-a");
        press_keys(&mut self.rt, "backspace");
        type_text(&mut self.rt, query);
    }

    fn search(&mut self, query: &str) {
        self.search_in(SETTINGS_SEARCH_ID, query);
    }

    /// Replaces the text of the field of a setting, without Enter.
    fn write(&mut self, key: &str, text: &str) {
        self.search_in(&field_key(key), text);
    }

    fn edit(&mut self, key: &str, text: &str) {
        self.write(key, text);
        press_keys(&mut self.rt, "enter");
    }

    fn value(&self, key: &str) -> Value {
        self.core().settings.get(key.into()).unwrap()
    }

    fn is_modified(&self, key: &str) -> bool {
        self.rt.find(&reset_key(key)).is_some()
    }

    fn file(&self) -> Option<String> {
        std::fs::read_to_string(self.project.paths().settings()).ok()
    }

    /// Waits until the settings file is `text`: the core writes it on its threads.
    fn written(&mut self, text: Option<&str>) {
        let file = self.project.paths().settings();
        let deadline = std::time::Instant::now() + crate::testing::WAIT;
        while std::fs::read_to_string(&file).ok().as_deref() != text {
            assert!(std::time::Instant::now() < deadline, "{:?}", self.file());
            self.rt.frame(1. / 60.);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        settle(&mut self.rt, 2);
    }

    /// The titles and the keys of the bindings that are shown.
    fn bindings(&self) -> Vec<String> {
        let rows = self.view().bindings().into_iter();
        rows.map(|[title, keys, ..]| format!("{title} {keys}").trim().to_owned())
            .collect()
    }

    /// What is wrong with a binding.
    fn issue(&self, title: &str, keys: &str) -> String {
        let rows = self.view().bindings();
        let row = rows.iter().find(|row| row[0] == title && row[1] == keys);
        row.unwrap_or_else(|| panic!("no row {title} {keys}: {rows:?}"))[3].clone()
    }

    fn shortcut(&self, command: &str) -> String {
        self.core().keymap.keymap().shortcuts(command)[0].to_string()
    }

    /// Waits for a card with the words.
    fn told(&mut self, words: &str) {
        wait_until(&mut self.rt, words, |s| {
            let messages = &s.project.as_ref().unwrap().messages;
            format!("{:?}", messages.on_screen()).contains(words)
        });
    }

    fn messages(&self) -> String {
        format!("{:?}", self.core().messages.on_screen())
    }
}

/// UI-6: the window opens by its shortcut and from Find Action, only once, with the focus in its search; Escape closes it
/// and gives the focus back.
#[test]
fn rs3_ui6_the_window_opens_by_its_shortcut_and_from_find_action() {
    let mut window = Window::over(TestProject::new().file("a.txt", "one"));
    crate::testing::open_file(&mut window.rt, "a.txt");
    let before = focused(&mut window.rt);
    assert!(before.is_some(), "the focus is in the text");
    window.open();
    assert_eq!(window.view().page(), Some(&Page::FIRST));
    assert_eq!(focused(&mut window.rt).as_deref(), Some(SETTINGS_SEARCH_ID));
    press_keys(&mut window.rt, "escape");
    assert!(!window.view().is_open());
    settle(&mut window.rt, 30);
    assert_eq!(focused(&mut window.rt), before);

    let keys = window.shortcut(FIND_ACTION);
    press_keys(&mut window.rt, &keys);
    settle(&mut window.rt, 2);
    type_text(&mut window.rt, "settings");
    press_keys(&mut window.rt, "enter");
    window.wait("Find Action opens it", SettingsWindow::is_open);
    assert!(window.rt.state.palettes.open.is_none());
    settle(&mut window.rt, 30);
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);
    assert_eq!(focused(&mut window.rt), before, "not the field of the list");
    press_keys(&mut window.rt, "cmd-,");
    settle(&mut window.rt, 2);
    // Again: the same window has the focus.
    click(&mut window.rt, &page_key("keymap"));
    press_keys(&mut window.rt, "cmd-,");
    settle(&mut window.rt, 2);
    assert_eq!(focused(&mut window.rt).as_deref(), Some(SETTINGS_SEARCH_ID));
    assert_eq!(window.view().page(), Some(&Page::KEYMAP), "as it was");
}

/// L17: a list of a plugin leads to a page by its name; a name that no page has opens the window as it was.
#[test]
fn l17_the_window_opens_at_a_page() {
    let mut window = Window::over(TestProject::new());
    for (page, shown) in [("keymap", Page::KEYMAP), ("no-such-page", Page::KEYMAP)] {
        let page = vec![Argument::new(SETTINGS_PAGE, page)];
        let rt = &mut window.rt;
        rt.update(move |s, tx| crate::window::run_command(s, OPEN_SETTINGS, page, tx).unwrap());
        window.wait("the window opens", SettingsWindow::is_open);
        settle(&mut window.rt, 30);
        assert_eq!(window.view().page(), Some(&shown));
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 30);
    }
}

/// UI-6: a page for a plugin that has no place in the tree of the program, by its name, with a control for every setting;
/// the page goes with its plugin.
#[test]
fn rs3_ui6_the_window_has_a_page_of_each_plugin_with_its_settings() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    assert_eq!(
        window.view().shown(),
        [
            "ui.theme",
            "ui.zoom",
            "ui.font-family",
            "ui.background-picture",
            "ui.background-strength",
            "ui.compact-mode",
            "ui.project-gradient",
            "ui.tool-window-names",
            "ui.tool-window-bars",
            "ui.widescreen-tool-windows",
            "ui.side-by-side-left",
            "ui.side-by-side-right",
            "ui.size-of-each-tool-window",
            "ui.presentation-zoom",
            "ui.presentation-assistant",
            "ui.status-bar",
            "ui.hidden-status-widgets",
            "ui.status-widgets-order",
            "ui.navigation-bar",
            "ui.system-notifications",
            "ui.quiet-notifications",
            "editor.tree-guides",
            "editor.tree-compact"
        ]
    );
    let theme = element(&window.rt, &setting_key("ui.theme"));
    let words = format!("{theme:?}");
    assert!(words.contains("The color theme"), "{words}");

    window.page("Font");
    assert_eq!(window.view().shown()[..3], fonts::FONT_SETTINGS);

    window.page("Acme Tools");
    let acme = [SIZE, WRAP, RATIO, GREETING, FORMATTER];
    assert_eq!(window.view().shown(), acme);
    for key in [SIZE, WRAP, RATIO, GREETING] {
        assert!(window.rt.find(&field_key(key)).is_some(), "{key}");
    }
    let list = format!("{}-trigger", field_key(FORMATTER));
    assert!(window.rt.find(&list).is_some());
    assert_eq!(window.view().field(SIZE), Some("14"));

    window.core().registry.unregister("acme").unwrap();
    window.wait("the page goes with its plugin", |view| {
        !view.pages().iter().any(|(_, name)| name == "Acme Tools")
    });
    assert_eq!(window.view().page(), Some(&Page::KEYMAP));
    assert!(!window.tree().contains(&".Acme Tools".to_owned()));
}

/// UI-6: the search finds a setting by its name, its description, its key, its pages and the name of its plugin.
#[test]
fn rs3_ui6_the_search_finds_settings_by_description_key_and_plugin() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    for (query, found) in [
        ("letters", &[SIZE][..]),
        ("LETTERS editor", &[SIZE]),
        ("font-size acme", &[SIZE]),
        ("acme.wrap", &[WRAP]),
        ("acme tools", &[SIZE, WRAP, RATIO, GREETING, FORMATTER]),
        ("color theme", &["ui.theme", "editor.color-scheme"]),
        ("shift shift", &[INTERVAL]),
        ("formats the code", &[FORMATTER]),
        (
            "autosave",
            &[
                "editor.autosave",
                "editor.autosave-on-switch",
                "editor.autosave-after",
            ],
        ),
        ("line height", &["editor.line-spacing"]),
        ("editor font ligatures", &["editor.ligatures"]),
        ("nothing like it", &[]),
    ] {
        window.search(query);
        assert_eq!(window.view().found(), found, "{query}");
    }
    assert!(window.rt.find("settings-nothing").is_some());
    window.search("");
    assert!(window.view().found().is_empty());
    assert!(window.rt.find("settings-nothing").is_none());
}

/// UI-6: a change in the window has an effect at once and is written into the file as text: comments and order stay.
#[test]
fn rs3_ui6_a_change_is_written_into_the_file_with_its_comments() {
    let text = "# My settings.\n\n[acme]\n# Bigger letters.\nfont-size = 16 # for the evening\ngreeting = 'hi'\n";
    let mut window = Window::at_acme(text);
    assert_eq!(window.view().field(SIZE), Some("16"));
    assert!(window.is_modified(SIZE) && !window.is_modified(WRAP));

    window.edit(SIZE, "18");
    assert_eq!(window.value(SIZE), Value::from(18));
    let bigger = text.replace("16", "18");
    window.written(Some(&bigger));

    click(&mut window.rt, &field_key(WRAP));
    assert_eq!(window.value(WRAP), Value::from(true));
    window.written(Some(&format!("{bigger}wrap = true\n")));
    assert!(window.is_modified(WRAP));
    assert_eq!(window.messages(), "[]");
}

/// UI-6: a text is written when the focus leaves its field; Escape closes the window and leaves the value as it was.
#[test]
fn rs3_ui6_a_text_is_written_when_the_focus_leaves_and_not_on_escape() {
    let mut window = Window::at_acme("");
    window.write(GREETING, "good day");
    assert_eq!(window.value(GREETING), Value::from("hello"), "not yet");
    click(&mut window.rt, SETTINGS_SEARCH_ID);
    assert_eq!(window.value(GREETING), Value::from("good day"));
    let written = "[acme]\ngreeting = \"good day\"\n";
    window.written(Some(written));

    window.write(GREETING, "good night");
    press_keys(&mut window.rt, "escape");
    assert!(!window.view().is_open());
    settle(&mut window.rt, 30);
    assert_eq!(window.value(GREETING), Value::from("good day"));

    // A press outside is a press elsewhere: what was typed is written.
    window.open();
    window.page("Acme Tools");
    window.write(GREETING, "good night");
    window.rt.pointer_down(8., 400.);
    window.rt.pointer_up(8., 400.);
    settle(&mut window.rt, 2);
    assert!(!window.view().is_open());
    assert_eq!(window.value(GREETING), Value::from("good night"));
}

/// UI-6: a reset removes the line of the value; the default counts again.
#[test]
fn rs3_ui6_a_reset_removes_the_value_from_the_file() {
    let text = "[acme]\n# Bigger letters.\nfont-size = 16 # for the evening\ngreeting = 'hi'\n";
    let mut window = Window::at_acme(text);
    click(&mut window.rt, &reset_key(SIZE));
    window.written(Some("[acme]\n# Bigger letters.\ngreeting = 'hi'\n"));
    assert_eq!(window.value(SIZE), Value::from(14));
    assert_eq!(window.view().field(SIZE), Some("14"));
    assert!(!window.is_modified(SIZE) && window.is_modified(GREETING));
}

/// UI-6: a choice is picked from the list of the choices of the setting, by a click and by the keys.
#[test]
fn rs3_ui6_a_choice_is_picked_from_its_list() {
    let mut window = Window::at_acme("");
    let list = field_key(FORMATTER);
    click(&mut window.rt, &format!("{list}-trigger"));
    settle(&mut window.rt, 30);
    let labels = |window: &Window| {
        let content = crate::testing::element_text(&window.rt, &format!("{list}-content"));
        content.unwrap_or_default()
    };
    let shown = labels(&window);
    assert!(shown.contains("Language server") && shown.contains("Prettier"));
    click(&mut window.rt, &format!("{list}-option-1"));
    assert_eq!(window.value(FORMATTER), Value::from("prettier"));
    window.written(Some("[acme]\nformatter = \"prettier\"\n"));
    settle(&mut window.rt, 30);
    assert!(labels(&window).is_empty(), "the list closes");
    assert!(window.view().is_open(), "the window stays");

    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 30);
    press_keys(&mut window.rt, "up");
    press_keys(&mut window.rt, "enter");
    assert_eq!(window.value(FORMATTER), Value::from("server"));
    // Escape closes the list, then the window.
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 30);
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);
    assert!(window.view().is_open() && labels(&window).is_empty());
    press_keys(&mut window.rt, "escape");
    assert!(!window.view().is_open());
}

/// RS-3, UI-15 (the owner on question 2 of R0): the family of the font of the code is chosen from a list: JetBrains Mono
/// NL first, IBM Plex Mono, then the monospaced families of the computer; the editor has the chosen one at once.
#[test]
fn rs3_ui15_the_font_of_the_code_is_chosen_from_a_list() {
    let mut window = Window::over(TestProject::new().file("a.txt", "one"));
    crate::testing::open_file(&mut window.rt, "a.txt");
    window.open();
    window.page("Font");
    let row = |window: &Window| row_of(&window.rt.state, fonts::FONT_FAMILY_SETTING).cloned();
    let found = row(&window).unwrap();
    let names: Vec<_> = found.choices.iter().map(|(_, name)| name.clone()).collect();
    assert_eq!(names, fonts::code_families());
    assert_eq!(names[..2], ["JetBrains Mono NL", "IBM Plex Mono"]);
    let menlo = names.iter().position(|name| name == "Menlo").unwrap();
    assert_eq!(
        found.value,
        Value::from("JetBrains Mono NL"),
        "the standard"
    );
    assert_eq!(found.default, "JetBrains Mono NL");
    assert!(!window.is_modified(fonts::FONT_FAMILY_SETTING));
    let list = field_key(fonts::FONT_FAMILY_SETTING);
    let choose = |window: &mut Window, at: usize| {
        click(&mut window.rt, &format!("{list}-trigger"));
        settle(&mut window.rt, 30);
        // The list is longer than it is high.
        window
            .rt
            .update(|_, tx| tx.scroll_into_view(format!("{list}-option-{at}")));
        settle(&mut window.rt, 30);
        click(&mut window.rt, &format!("{list}-option-{at}"));
        settle(&mut window.rt, 30);
    };
    choose(&mut window, menlo);
    window.written(Some("[editor]\nfont-family = \"Menlo\"\n"));
    assert_eq!(window.rt.state.code_font.family, "Menlo");
    choose(&mut window, 1);
    window.written(Some("[editor]\nfont-family = \"IBM Plex Mono\"\n"));
    assert_eq!(window.rt.state.code_font.family, "IBM Plex Mono");
    click(&mut window.rt, &reset_key(fonts::FONT_FAMILY_SETTING));
    window.written(Some("[editor]\n"));
    assert_eq!(window.rt.state.code_font.family, "JetBrains Mono NL");
    assert_eq!(
        row(&window).unwrap().value,
        Value::from("JetBrains Mono NL")
    );
}

/// UI-112 (U58): the family of the interface is chosen from a list too, on the page Appearance.
#[test]
fn u58_ui112_the_font_of_the_interface_is_chosen_from_a_list() {
    let mut window = Window::over(TestProject::new());
    window.open();
    let row = row_of(&window.rt.state, fonts::UI_FONT_SETTING).unwrap();
    let names: Vec<_> = row.choices.iter().map(|(_, name)| name.clone()).collect();
    assert_eq!(names, fonts::Families::of_the_computer().interface);
    assert_eq!(
        (&row.value, row.default.as_str()),
        (&Value::from("Inter"), "Inter")
    );
    let list = field_key(fonts::UI_FONT_SETTING);
    let other = names.iter().position(|name| name == "Helvetica").unwrap();
    click(&mut window.rt, &format!("{list}-trigger"));
    settle(&mut window.rt, 30);
    let option = format!("{list}-option-{other}");
    window
        .rt
        .update(|_, tx| tx.scroll_into_view(option.clone()));
    settle(&mut window.rt, 30);
    click(&mut window.rt, &option);
    settle(&mut window.rt, 30);
    window.written(Some("[ui]\nfont-family = \"Helvetica\"\n"));
    assert_eq!(window.rt.state.interface_family, "Helvetica");
}

/// RS-3: a family the person wrote into the file stays the value of the list, in the way the computer writes it, also when
/// it is not a monospaced one.
#[test]
fn rs3_ui15_a_family_of_the_file_is_in_the_list_while_it_is_the_value() {
    for (written, shown, is_added) in [("menlo", "Menlo", false), ("Helvetica", "Helvetica", true)]
    {
        let settings = format!("[editor]\nfont-family = \"{written}\"\n");
        let mut window = Window::over(TestProject::new().settings(&settings));
        window.open();
        let row = row_of(&window.rt.state, fonts::FONT_FAMILY_SETTING).unwrap();
        assert_eq!(row.value, Value::from(shown));
        let known = fonts::code_families().len();
        assert_eq!(row.choices.len(), known + usize::from(is_added));
        let current = row.choices.iter().filter(|(_, name)| name == shown);
        assert_eq!(current.count(), 1);
        let label = format!("{}-trigger", field_key(fonts::FONT_FAMILY_SETTING));
        window.page("Font");
        let trigger = crate::testing::element_text(&window.rt, &label).unwrap();
        assert!(trigger.contains(shown), "{trigger}");
    }
}

/// AG-6: a text that is not a value of the kind of the setting, and a value the check of the setting refuses, are named in
/// the row and not written.
#[test]
fn rs3_ag6_a_text_that_does_not_fit_is_named_in_its_row() {
    let mut window = Window::at_acme("");
    window.edit(SIZE, "big");
    assert_eq!(window.value(SIZE), Value::from(14));
    assert_eq!(window.view().error(SIZE), Some("Write a whole number"));
    assert!(window.rt.find(&error_key(SIZE)).is_some());

    window.edit(SIZE, "15");
    assert_eq!(window.view().error(SIZE), None);
    assert_eq!(window.value(SIZE), Value::from(15));
    window.written(Some("[acme]\nfont-size = 15\n"));

    window.page("Font");
    window.edit(fonts::FONT_SIZE_SETTING, "200");
    assert_eq!(
        window.view().error(fonts::FONT_SIZE_SETTING),
        Some("the size is 200, the editor takes a number from 6 to 72, or 0 for the standard size")
    );
    assert_eq!(window.file().unwrap(), "[acme]\nfont-size = 15\n");
    // The text as it was takes the error away.
    window.edit(fonts::FONT_SIZE_SETTING, "0");
    assert_eq!(window.view().error(fonts::FONT_SIZE_SETTING), None);
}

/// UI-6: an edit of the file in another editor is seen in the window and used without a restart; the text somebody types
/// is left alone.
#[test]
fn rs3_ui6_an_edit_of_the_file_elsewhere_is_seen_and_used() {
    let mut window = Window::at_acme("");
    window.write(RATIO, "2.");
    let file = window.project.paths().settings();
    std::fs::write(
        &file,
        "[acme]\nfont-size = 20\ngreeting = \"hey\"\nratio = 3.5\n",
    )
    .unwrap();
    window.wait("the new value is seen", |view| {
        view.field(SIZE) == Some("20")
    });
    assert_eq!(window.value(SIZE), Value::from(20));
    assert_eq!(window.view().field(GREETING), Some("hey"));
    assert_eq!(window.view().field(RATIO), Some("2."), "it is edited");
    assert!(window.is_modified(SIZE));

    std::fs::remove_file(&file).unwrap();
    window.wait("the file is gone", |view| view.field(SIZE) == Some("14"));
    assert_eq!(window.value(SIZE), Value::from(14));
}

/// UI-6: a value of the file of the project counts over the one of the person; the row says so, and a change and a reset
/// go to the file of the project.
#[test]
fn rs3_ui6_a_value_of_the_project_is_changed_and_reset_in_its_file() {
    let project = TestProject::new()
        .settings("[acme]\nfont-size = 20\n")
        .file(
            ".webcyclone/settings.toml",
            "# The project.\nacme.font-size = 30\n",
        );
    let file = project.root().join(".webcyclone/settings.toml");
    let mut window = Window::over(project).with_acme();
    window.open();
    window.page("Acme Tools");
    assert_eq!(window.view().field(SIZE), Some("30"));
    let row = crate::testing::element_text(&window.rt, &setting_key(SIZE)).unwrap();
    assert!(row.contains("Set by the project"), "{row}");
    let read = |window: &mut Window, text: &str| {
        wait_until(&mut window.rt, text, |_| {
            std::fs::read_to_string(&file).unwrap() == text
        });
        settle(&mut window.rt, 2);
    };

    window.edit(SIZE, "31");
    assert_eq!(window.value(SIZE), Value::from(31));
    read(&mut window, "# The project.\nacme.font-size = 31\n");
    assert_eq!(window.file().unwrap(), "[acme]\nfont-size = 20\n");

    click(&mut window.rt, &reset_key(SIZE));
    read(&mut window, "# The project.\n");
    assert_eq!(window.value(SIZE), Value::from(20), "the person's again");
    let row = crate::testing::element_text(&window.rt, &setting_key(SIZE)).unwrap();
    assert!(row.contains("Modified"), "the file of the person: {row}");
}

/// AG-6, UI-15: an error in the file is shown in the window and in a card, a refused value in the words of its check; the
/// values from before stay.
#[test]
fn rs3_ag6_ui15_an_error_in_the_file_is_shown_and_the_values_stay() {
    let mut window = Window::at_acme("[acme]\nfont-size = 20\n");
    assert_eq!(window.view().problems(), [""; 0]);
    let file = window.project.paths().settings();
    std::fs::write(&file, "[acme]\nfont-size = = 21\n").unwrap();
    window.wait("the error is shown", |view| !view.problems().is_empty());
    assert_eq!(window.value(SIZE), Value::from(20));
    let problems = window.view().problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("settings.toml, line 2"));
    window.told("settings.toml, line 2");
    assert!(window.rt.find(&problem_key(0)).is_some());

    std::fs::write(&file, "[editor]\nfont-size = 200\n").unwrap();
    let words = "settings.toml, line 2, setting editor.font-size: the size is 200, the editor takes a number from 6 \
                 to 72, or 0 for the standard size.";
    window.wait("the refused value is shown", |view| {
        view.problems()
            .first()
            .is_some_and(|first| first.contains(words))
    });
    assert_eq!(window.value(fonts::FONT_SIZE_SETTING), Value::Number(0.));

    std::fs::write(&file, "[acme]\nfont-size = 21\n").unwrap();
    window.wait("the file is right again", |view| view.problems().is_empty());
    assert_eq!(window.value(SIZE), Value::from(21));
}

/// UI-1, SEC-2: a file of the person opens with what its project came with, in the next project of the window too, so no
/// test starts an application of the system.
#[test]
fn rs3_ui1_a_file_opens_with_what_the_project_came_with() {
    let (first, second) = (TestProject::new(), TestProject::new());
    let mut rt = headless(State::opening(first.startup(), None), false);
    rt.update(|s, _| s.open(second.startup()));
    rt.update(|s, tx| crate::window::run_command(s, OPEN_KEYMAP_FILE, Vec::new(), tx).unwrap());
    wait_until(&mut rt, "the file is opened", |_| {
        second.opened_outside() == [second.paths().keymap()]
    });
    assert!(first.opened_outside().is_empty());
}

/// UI-1, UI-6: the window opens the files of the person; one that is not there is made with comments that explain it, one
/// that is there stays.
#[test]
fn rs3_ui1_the_window_opens_the_files_and_makes_them_first() {
    let project = TestProject::new();
    let mut window = Window::over(project);
    let opened = Arc::new(Mutex::new(Vec::new()));
    let into = opened.clone();
    window.rt.state.settings_window.open_file = Arc::new(move |file, project| {
        assert!(project.is_some());
        into.lock().unwrap().push(file.to_owned());
    });
    let (keymap, settings) = {
        let paths = window.project.paths();
        (paths.keymap(), paths.settings())
    };
    let wait = |window: &mut Window, files: &[&PathBuf]| {
        wait_until(&mut window.rt, "the file is opened", |_| {
            opened.lock().unwrap().iter().eq(files.iter().copied())
        });
    };
    window.open();
    window.page("Keymap");
    click(&mut window.rt, "button-ui.open-keymap-file");
    wait(&mut window, &[&keymap]);
    let text = std::fs::read_to_string(&keymap).unwrap();
    let keys = window.shortcut(FIND_ACTION);
    assert!(text.contains(&format!("# keys = \"{keys}\"")), "{text}");
    let table: toml::Table = text.parse().unwrap();
    assert!(table.is_empty(), "only comments: {text}");

    std::fs::write(&keymap, "# mine\n").unwrap();
    let run = |window: &mut Window, command: &str| {
        let runner = window.core().runner.clone();
        runner
            .execute_by_person(command.into(), Vec::new())
            .unwrap();
    };
    run(&mut window, OPEN_KEYMAP_FILE);
    wait(&mut window, &[&keymap, &keymap]);
    assert_eq!(std::fs::read_to_string(&keymap).unwrap(), "# mine\n");
    run(&mut window, OPEN_SETTINGS_FILE);
    wait(&mut window, &[&keymap, &keymap, &settings]);
    let text = std::fs::read_to_string(&settings).unwrap();
    let table: toml::Table = text.parse().unwrap();
    assert!(table.is_empty() && text.starts_with('#'), "{text}");
    assert_eq!(window.messages(), "[]");
}

/// UI-139: the sheet has the keys in force under the menus, and is made anew each time.
#[test]
fn u59_ui139_the_sheet_of_the_keys() {
    let project = TestProject::new();
    write_keymap(&project, &bound("f6", OPEN_SETTINGS));
    let mut window = Window::over(project);
    let opened = Arc::new(Mutex::new(Vec::new()));
    let into = opened.clone();
    window.rt.state.settings_window.open_file = Arc::new(move |file, _| {
        into.lock().unwrap().push(file.to_owned());
    });
    let sheet = window
        .project
        .paths()
        .keymap()
        .with_file_name("keymap.html");
    for times in 1..=2 {
        std::fs::write(&sheet, "an old one").unwrap();
        let runner = window.core().runner.clone();
        runner
            .execute_by_person(KEYMAP_SHEET.into(), Vec::new())
            .unwrap();
        wait_until(&mut window.rt, "the sheet is opened", |_| {
            opened.lock().unwrap().len() == times
        });
        let text = std::fs::read_to_string(&sheet).unwrap();
        assert!(text.starts_with("<!doctype html>"), "{text}");
        assert!(text.contains("<h2>File</h2>"), "{text}");
        assert!(text.contains("<span>Settings</span><kbd>F6, "), "{text}");
        assert!(!text.contains("Open Keymap File"), "it has no keys");
    }
}

/// UI-6: a file that cannot be made is told in a card, with what to do.
#[test]
fn rs3_ui6_a_file_that_cannot_be_made_is_told() {
    let mut window = Window::over(TestProject::new());
    let file = window.project.paths().keymap();
    let refusal = writes::refuse(file.parent().unwrap(), 1);
    let runner = window.core().runner.clone();
    runner
        .execute_by_person(OPEN_KEYMAP_FILE.into(), Vec::new())
        .unwrap();
    wait_until(&mut window.rt, "the card", |s| {
        let told = |text: &str| {
            text.contains("cannot make the file")
                && text.contains("open the file again in a minute")
        };
        s.shell.cards.commands.iter().any(|card| told(&card.text))
    });
    assert!(!file.exists());
    drop(refusal);
}

/// UI-1, UI-6: an action without keys and settings comes to the open window with its plugin and goes with it: nothing but
/// the registry says so.
#[test]
fn rs3_ui1_ui6_the_actions_of_a_plugin_come_and_go_in_the_open_window() {
    use webcyclone_core::{
        api::manifest::StringResource,
        testing::{command, handlers, plugin},
    };
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Keymap");
    let has = |view: &SettingsWindow| {
        let rows = view.bindings();
        rows.iter().any(|row| row[0] == "Act Later")
    };
    assert!(!has(window.view()));
    let registry = window.core().registry.clone();
    let mut later = plugin("later", vec![command("later.act").into()]);
    later.handlers = handlers(|_| async { Ok(()) });
    later.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Act Later\"".into(),
    }];
    registry.register(later, TrustLevel::BuiltIn).unwrap();
    window.wait("the action comes", has);
    registry.unregister("later").unwrap();
    window.wait("the action goes", |view| !has(view));
}

/// UI-1: the keymap page lists every action with its keys, the strongest first, and where they come from.
#[test]
fn rs3_ui1_the_keymap_page_lists_the_actions_and_their_keys() {
    let project = TestProject::new();
    write_keymap(&project, &bound("f6", OPEN_SETTINGS));
    let mut window = Window::over(project);
    window.open();
    window.page("Keymap");
    let keys = window.shortcut(FIND_ACTION);
    assert_eq!(window.issue("Find Action", &keys), "");
    window.issue("Open Keymap File", "");
    let rows = window.view().bindings();
    let settings: Vec<_> = rows.iter().filter(|row| row[0] == "Settings").collect();
    assert_eq!(settings.len(), 2, "the file and the default: {rows:?}");
    assert_eq!(settings[0][1..3], ["f6", "Keymap file, line 1"]);
    assert_eq!(settings[1][2], "Default keymap");
    // Only the rows in sight are elements; the others come with the scroll.
    assert!(window.rt.find(&keymap_row_key(3)).is_some());
    assert!(window.rt.find(&keymap_row_key(rows.len() - 1)).is_none());
    let content = "settings-content-keymap";
    window
        .rt
        .update(|_, tx| tx.scroll_to_instant(content, 0., 1e6));
    settle(&mut window.rt, 5);
    assert!(window.rt.find(&keymap_row_key(rows.len() - 1)).is_some());
}

/// UI-1, UI-6: who finds the page by its name sees all the keys; words that an action has show only the ones with them. In the
/// smallest window the buttons of the page are whole.
#[test]
fn u59_ui1_the_name_of_the_page_hides_no_keys() {
    let mut window = Window::over(TestProject::new());
    window.rt.set_viewport(crate::window::MIN_SIZE, 2.);
    window.open();
    window.page("Keymap");
    let all = window.view().bindings();
    window.search("find action");
    let some = window.view().bindings();
    assert!(!some.is_empty() && some.len() < all.len(), "{some:?}");
    window.search("abbreviations");
    assert_eq!(window.view().bindings(), all, "a setting of the page");

    let card = element(&window.rt, SETTINGS_WINDOW_ID).rect;
    let (width, height) = crate::window::MIN_SIZE;
    assert!(card[0] > 0. && card[0] + card[2] < width, "{card:?}");
    assert!(card[1] > 0. && card[1] + card[3] < height, "{card:?}");
    window.search("");
    let button = format!("button-{}", crate::plugin::OPEN_KEYMAP_FILE);
    let button = element(&window.rt, &button).rect;
    assert!(button[0] + button[2] < card[0] + card[2], "{button:?}");
    window.search("@changed");
    assert!(window.view().bindings().is_empty(), "none is changed");
}

/// UI-1: a conflict is seen on both bindings and in the list of pages; only what is wrong can be shown. A row with
/// something wrong is higher by its line.
#[test]
fn rs3_ui1_a_conflict_is_seen_in_the_keymap_page() {
    let keys = "cmd-shift-a";
    let project = TestProject::new();
    write_keymap(&project, &bound(keys, OPEN_SETTINGS));
    let mut window = Window::over(project);
    let conflicts = window.core().keymap.keymap().conflicts().len();
    assert_eq!(conflicts, 1);
    // The keys of the settings window itself stay.
    window.open();
    let badge = crate::testing::element_text(&window.rt, KEYMAP_CONFLICTS_ID).unwrap();
    assert!(badge.contains("1 conflict"), "{badge}");
    window.page("Keymap");
    assert_eq!(
        window.issue("Find Action", keys),
        "Settings takes these keys where both work."
    );
    assert_eq!(
        window.issue("Settings", keys),
        "These keys run it where Find Action is bound to them too."
    );
    click(&mut window.rt, PROBLEMS_ONLY_ID);
    settle(&mut window.rt, 2);
    let rows = window.view().bindings();
    assert!(rows.iter().all(|row| !row[3].is_empty()), "{rows:?}");
    let titles = window.bindings();
    for expected in [format!("Find Action {keys}"), format!("Settings {keys}")] {
        assert!(titles.contains(&expected), "{titles:?}");
    }
    let row = rect(&window.rt, &keymap_row_key(0));
    assert_eq!(row[3], 30. + 19.);
    click(&mut window.rt, PROBLEMS_ONLY_ID);
    settle(&mut window.rt, 2);
    assert!(window.view().bindings().len() > rows.len());
}

/// UI-1: keys that the system or typing takes are seen in the keymap page.
#[test]
fn rs3_ui1_keys_of_the_system_and_of_typing_are_seen() {
    let (system, what) = match cfg!(target_os = "macos") {
        true => ("cmd-h", "Hide the application"),
        false => ("alt-f4", "Close the window"),
    };
    let project = TestProject::new();
    let file = bound(system, OPEN_SETTINGS) + &bound("q", OPEN_KEYMAP_FILE);
    write_keymap(&project, &file);
    let mut window = Window::over(project);
    window.open();
    window.page("Keymap");
    assert_eq!(
        window.issue("Settings", system),
        format!("The system takes these keys: {what}.")
    );
    assert_eq!(
        window.issue("Open Keymap File", "q"),
        "The keys type text where the binding works."
    );
}

/// UI-129: `@changed` leaves the settings that a file says and the keys of the person, other words with it find among them;
/// the command opens the window so.
#[test]
fn u59_ui129_what_is_changed_is_found() {
    let project = TestProject::new();
    write_keymap(&project, &bound("f6", OPEN_SETTINGS));
    std::fs::write(
        project.paths().settings(),
        "[ui]\ncompact-mode = true\nzoom = 110\n",
    )
    .unwrap();
    let mut window = Window::over(project);
    window.rt.update(|s, tx| {
        crate::window::run_command(s, CHANGED_SETTINGS, Vec::new(), tx).unwrap();
    });
    let shown = |window: &Window| {
        let open = window.view().open.as_ref().unwrap();
        let rows = open.settings().into_iter();
        rows.map(|row| row.key.clone()).collect::<Vec<_>>()
    };
    window.wait("the settings of the file", |view| {
        let open = view.open.as_ref().unwrap();
        open.found().len() == 2 && open.found().iter().any(|row| row.key == "ui.zoom")
    });
    settle(&mut window.rt, 5);
    let on_the_page = shown(&window);
    assert!(!on_the_page.is_empty(), "the page has what was found");
    let is_changed = |key: &String| ["ui.compact-mode", "ui.zoom"].contains(&key.as_str());
    assert!(on_the_page.iter().all(is_changed), "{on_the_page:?}");
    window.page("Keymap");
    let rows = window.view().bindings();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0][..2], ["Settings".to_owned(), "f6".to_owned()]);
    window.search("@changed compact");
    assert_eq!(shown(&window), ["ui.compact-mode"]);
}

/// UI-135: the actions are under their menus, a press on a heading folds them, a search shows the folded ones too; in one list
/// there are no headings.
#[test]
fn u59_ui135_the_actions_are_under_their_menus() {
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Keymap");
    let lines = |window: &Window| {
        let open = window.view().open.as_ref().unwrap();
        open.keymap_lines()
    };
    let is_section = |line: &KeymapLine| matches!(line, KeymapLine::Section { .. });
    let all = lines(&window);
    let KeymapLine::Section { title, .. } = &all[0] else {
        panic!("{:?}", all[0]);
    };
    assert_eq!(title, "File", "the menus have their order");
    let sections = all.iter().filter(|line| is_section(line)).count();
    assert!(sections > 5, "{sections}");
    assert_eq!(all.len() - sections, window.view().bindings().len());
    let of_the_file = all[1..].iter().take_while(|line| !is_section(line)).count();
    assert!(of_the_file > 0);

    let key = keymap_section_key(0);
    let press = |window: &mut Window, key: &str| {
        let shown = key.to_owned();
        window.rt.update(move |_, tx| tx.scroll_into_view(shown));
        settle(&mut window.rt, 3);
        click(&mut window.rt, key);
        settle(&mut window.rt, 2);
    };
    press(&mut window, &key);
    assert_eq!(lines(&window).len(), all.len() - of_the_file);
    window.search_in(KEYMAP_SEARCH_ID, "open project");
    let found = lines(&window);
    assert!(found.iter().any(|line| !is_section(line)), "{found:?}");
    window.search_in(KEYMAP_SEARCH_ID, "");
    press(&mut window, &key);
    assert_eq!(lines(&window), all);
    press(&mut window, KEYMAP_SECTIONS_ID);
    assert_eq!(lines(&window).len(), window.view().bindings().len());
    assert!(window.rt.find(&key).is_none());
}

/// UI-134: the keymap is chosen on its page, from then on its keys run the commands; the keys of the person stay over it.
#[test]
fn u59_ui134_a_ready_keymap_is_chosen_on_the_page() {
    let project = TestProject::new();
    write_keymap(&project, &bound("f1", OPEN_SETTINGS));
    std::fs::write(project.paths().settings(), "[ui]\nkeymap = \"vscode\"\n").unwrap();
    let mut window = Window::over(project);
    let keys = |window: &Window, command: &str| {
        let keymap = window.core().keymap.keymap();
        let keys = keymap.shortcuts(command).iter();
        keys.map(ToString::to_string).collect::<Vec<_>>()
    };
    let shift = if cfg!(target_os = "macos") {
        "cmd-shift-p"
    } else {
        "ctrl-shift-p"
    };
    crate::testing::wait_until(&mut window.rt, "the keys of the setting", |s| {
        let keymap = s.project.as_ref().unwrap().keymap.keymap();
        let keys = keymap.shortcuts(FIND_ACTION).iter();
        keys.map(ToString::to_string).any(|keys| keys == shift)
    });
    assert!(!keys(&window, FIND_ACTION).contains(&"f1".to_owned()));
    assert!(keys(&window, OPEN_SETTINGS).contains(&"f1".to_owned()));
    window.open();
    window.page("Keymap");
    window.wait("the row of the setting", |view| {
        let open = view.open.as_ref().unwrap();
        open.settings().iter().any(|row| row.key == "ui.keymap")
    });
    click(&mut window.rt, &reset_key("ui.keymap"));
    crate::testing::wait_until(&mut window.rt, "the default keys", |s| {
        let keymap = s.project.as_ref().unwrap().keymap.keymap();
        let mut keys = keymap.shortcuts(FIND_ACTION).iter();
        keys.all(|keys| keys.to_string() != shift)
    });
}

/// UI-1, UI-6: the keymap page finds by the action and by the keys, and so does the search of the window.
#[test]
fn rs3_ui1_ui6_the_keys_are_found_by_action_and_by_keys() {
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Keymap");
    let keys = window.shortcut(FIND_ACTION);
    let titles = |window: &Window| {
        let rows = window.view().bindings().into_iter();
        rows.map(|[title, ..]| title).collect::<Vec<_>>()
    };
    let upper = keys.replace('-', " ").to_uppercase();
    for (query, found) in [
        ("find act", &["Find Action"][..]),
        (OPEN_SETTINGS, &["Open Settings File", "Settings"]),
        (OPEN_SETTINGS_FILE, &["Open Settings File"]),
        (&keys, &["Find Action"]),
        (&upper, &["Find Action"]),
        ("⌘⇧A", &["Find Action"]),
        ("no such action", &[]),
    ] {
        window.search_in(KEYMAP_SEARCH_ID, query);
        assert_eq!(titles(&window), found, "{query}");
    }
    window.search_in(KEYMAP_SEARCH_ID, "");
    window.search("find act");
    assert_eq!(titles(&window), ["Find Action"]);
    let entry = format!("{:?}", element(&window.rt, &page_key("keymap")));
    assert!(entry.contains("Keymap (1)"), "{entry}");
    // Not the actions without keys, which the page of the keymap lists.
    window.search("open keymap file");
    assert_eq!(titles(&window), [""; 0]);
}

/// UI-1: an edit of the keymap file counts without a restart; one with an error keeps the bindings and is seen in the
/// keymap page and in a card.
#[test]
fn rs3_ui1_an_edit_of_the_keymap_file_counts_without_a_restart() {
    let mut window = Window::over(TestProject::new());
    write_keymap(&window.project, &bound("f6", OPEN_SETTINGS));
    wait_until(&mut window.rt, "the new binding", |s| {
        let keymap = s.project.as_ref().unwrap().keymap.keymap();
        keymap.shortcuts(OPEN_SETTINGS)[0].to_string() == "f6"
    });
    settle(&mut window.rt, 5);
    press_keys(&mut window.rt, "f6");
    window.wait("the new binding works", SettingsWindow::is_open);
    window.page("Keymap");
    window.issue("Settings", "f6");

    let twice = "[[bindings]]\nkeys = \"f7\"\ncommand = \"ui.open-settings\"\nkeys = \"f8\"\n";
    write_keymap(&window.project, twice);
    window.wait("the error is shown", |view| !view.problems().is_empty());
    let problems = window.view().problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("keymap.toml, line 4"), "{problems:?}");
    window.told("keymap.toml, line 4");
    window.issue("Settings", "f6");
}

/// UI-6, U45: Tab goes from the search to the tree of pages, the arrows go through it, Left and Right hide and show the
/// inner pages, Enter goes into the page shown: to the search of the keymap, to the control of the first setting.
#[test]
fn rs3_ui6_the_pages_are_chosen_by_the_keyboard() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    assert_eq!(window.view().page(), Some(&Page::FIRST));
    press_keys(&mut window.rt, "tab");
    assert_eq!(focused(&mut window.rt).as_deref(), Some(SETTINGS_PAGES_ID));
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 2);
    let field = field_key("ui.theme");
    assert_eq!(focused(&mut window.rt), Some(field));

    window.rt.update(|_, tx| tx.focus(SETTINGS_PAGES_ID, false));
    settle(&mut window.rt, 2);
    let outer = Page::Own("appearance-behavior");
    press_keys(&mut window.rt, "up");
    assert_eq!(window.view().page(), Some(&outer));
    press_keys(&mut window.rt, "up");
    assert_eq!(window.view().page(), Some(&outer), "the first one");
    let whole = window.tree();
    press_keys(&mut window.rt, "left");
    assert_eq!(window.tree().len() + 6, whole.len(), "its pages are hidden");
    press_keys(&mut window.rt, "right");
    assert_eq!(window.tree(), whole);
    press_keys(&mut window.rt, "right");
    assert_eq!(window.view().page(), Some(&Page::FIRST), "into it");
    press_keys(&mut window.rt, "left");
    assert_eq!(window.view().page(), Some(&outer), "out of it");
    for _ in 0..7 {
        press_keys(&mut window.rt, "down");
    }
    assert_eq!(window.view().page(), Some(&Page::KEYMAP));
    press_keys(&mut window.rt, "enter");
    settle(&mut window.rt, 2);
    type_text(&mut window.rt, "find act");
    let keys = window.shortcut(FIND_ACTION);
    assert_eq!(window.bindings(), [format!("Find Action {keys}")]);
    window.rt.update(|_, tx| tx.focus(SETTINGS_PAGES_ID, false));
    settle(&mut window.rt, 2);
    for _ in 0..20 {
        press_keys(&mut window.rt, "down");
    }
    let last = window.view().tree().pop().map(|(_, name)| name);
    assert_eq!(last.as_deref(), Some("Other Settings"));
    assert_eq!(window.view().page(), Some(&Page::Own("other")));
}

/// UI-6, REL-1 (docs/decisions/0047): a value the system refuses to write stays as it was, in effect and in the row, and
/// the row says why and what to do.
#[test]
fn rs3_ui6_rel1_a_value_that_cannot_be_written_stays_and_its_row_says_why() {
    let mut window = Window::at_acme("");
    std::fs::remove_file(window.project.paths().settings()).unwrap();
    let config = window.project.paths().settings();
    let refusal = writes::refuse(config.parent().unwrap(), 1);
    window.edit(SIZE, "18");
    window.wait("the row says why", |view| view.error(SIZE).is_some());
    assert_eq!(
        window.view().error(SIZE),
        Some(
            "Not written, the value stays as it was: Operation not permitted (os error 1). To fix it: a program that \
             protects this computer, or the system, did not answer in time or refused this running WebCyclone: change \
             the setting again in a minute; only if it is refused again and again, quit WebCyclone, start it again \
             and change the setting again; if that does not help either, ask the administrators of this computer to \
             allow WebCyclone."
        )
    );
    assert_eq!(window.value(SIZE), Value::from(14), "not in effect");
    click(&mut window.rt, SETTINGS_SEARCH_ID);
    window.wait("the row has the value", |view| {
        view.field(SIZE) == Some("14")
    });
    assert_eq!(window.file(), None);
    drop(refusal);
    window.edit(SIZE, "18");
    assert_eq!(window.view().error(SIZE), None);
    assert_eq!(window.value(SIZE), Value::from(18));
    window.written(Some("[acme]\nfont-size = 18\n"));
}

/// RU-6: the open window at rest draws no frames, and a change elsewhere brings the frame that shows it.
#[test]
fn rs3_ru6_the_open_window_rests() {
    let mut window = Window::at_acme("");
    // The caret of a field blinks; the list of pages has none.
    press_keys(&mut window.rt, "tab");
    window.rt.update(|_, tx| tx.focus(SETTINGS_PAGES_ID, false));
    settle(&mut window.rt, 120);
    assert_eq!(window.rt.next_wake(), None);
}

/// RS-12 (docs/decisions/0173): the settings are an opaque dialog in both themes with a cross that closes them, a line
/// under the title, beside the list of the pages and under every setting.
#[test]
fn rs12_the_settings_have_a_cross_and_lines() {
    for dark in [false, true] {
        let mut window = Window::over(TestProject::new()).with_acme();
        window
            .rt
            .update(|s, _| s.look = crate::theme::Look::standard(dark));
        window.open();
        window.page("Acme Tools");
        window
            .rt
            .update(|s, _| s.look = crate::theme::Look::standard(dark));
        settle(&mut window.rt, 60);
        let look = window.rt.state.look.clone();
        let card = element(&window.rt, SETTINGS_WINDOW_ID);
        assert_eq!(card.fill, look.editor_card(), "dark: {dark}");
        assert_eq!((card.fill.a, card.backdrop_blur), (1., 0.));
        let elements = window.rt.elements();
        let in_the_card = || {
            elements
                .iter()
                .filter(|it| it.path.contains(SETTINGS_WINDOW_ID))
        };
        let lines = in_the_card()
            .filter(|it| it.fill == look.border() && (it.rect[2] == 1. || it.rect[3] == 1.));
        assert_eq!(lines.count(), 2, "under the title, beside the pages");
        let settings = in_the_card().filter(|it| {
            let key = it.key.as_deref().unwrap_or_default();
            it.role == "group" && key.starts_with("setting-")
        });
        let borders: Vec<_> = settings.map(|setting| setting.border_color).collect();
        assert!(borders.len() > 1, "the settings of the page");
        assert!(borders.iter().all(|border| *border == Some(look.border())));
        let cross = element(&window.rt, SETTINGS_CLOSE_ID);
        let is_at_the_corner = card.rect[0] + card.rect[2] - cross.rect[0] - cross.rect[2] <= 16.
            && cross.rect[1] - card.rect[1] <= 16.;
        assert!(is_at_the_corner, "{:?} in {:?}", cross.rect, card.rect);
        click(&mut window.rt, SETTINGS_CLOSE_ID);
        window.wait("the cross closes the window", |view| !view.is_open());
    }
}

/// RS-12: the chosen page keeps its highlight under the pointer.
#[test]
fn rs12_the_chosen_page_stays_highlighted_under_the_pointer() {
    let mut window = Window::at_acme("");
    let page = page_key("plugin-acme");
    let chosen = window.rt.state.look.selected_row();
    let ground = |window: &Window| element(&window.rt, &page).effective_fill;
    settle(&mut window.rt, 60);
    assert_eq!(ground(&window), Some(chosen));
    let (x, y) = window.rt.find(&page).unwrap();
    window.rt.pointer_move(x, y);
    settle(&mut window.rt, 30);
    assert_eq!(ground(&window), Some(chosen), "under the pointer");
}

/// RS-12: in the page Keymap the shortcuts stand on plates, "Only problems" and "Open Keymap File" are buttons with a
/// border.
#[test]
fn rs12_the_page_keymap_has_plates_and_buttons() {
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Keymap");
    let look = window.rt.state.look.clone();
    let muted = look.color(webcyclone_core::api::themes::ColorRole::MutedBackground);
    let elements = window.rt.elements();
    let plates = elements.iter().filter(|element| {
        element.path.contains("keymap") && element.fill == muted && element.rect[3] == 16.
    });
    assert!(plates.count() > 3, "the plates of the shortcuts");
    let outline = look.color(webcyclone_core::api::themes::ColorRole::InputBorder);
    let open_file = format!("button-{}", crate::plugin::OPEN_KEYMAP_FILE);
    for key in [PROBLEMS_ONLY_ID, open_file.as_str()] {
        let button = element(&window.rt, key);
        assert_eq!(button.border_color, Some(outline), "{key}");
        assert_eq!(button.rect[3], 24., "{key}");
    }
}

/// U45, UI-116: the pages are a tree, as in the reference; a page has the settings of its own and not the ones of the pages
/// inside, under their headings.
#[test]
fn u45_ui116_the_pages_are_a_tree() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    let closed = [
        "Appearance & Behavior",
        ".Appearance",
        ".Menus and Toolbars",
        ".Search Everywhere",
        ".System Settings",
        ".Trusted Locations",
        ".Backup",
        "Keymap",
        "Editor",
        "Version Control",
        "Directories",
        "Build, Execution, Deployment",
        "Languages & Frameworks",
        "Tools",
        "Other Settings",
    ];
    assert_eq!(window.tree(), closed, "around the page that is shown");
    let editor = Page::Own("editor");
    window.press(&editor);
    assert_eq!(window.tree(), closed, "a press shows the page only");
    assert!(window.view().shown().is_empty());
    click(&mut window.rt, &link_key("general"));
    settle(&mut window.rt, 30);
    assert_eq!(window.view().page(), Some(&Page::Own("general")));
    let shown = window.tree();
    let general = shown.iter().position(|name| name == ".General");
    assert_eq!(shown.get(general.unwrap() + 1).unwrap(), ".Code Editing");
    window.page("Code Folding");
    assert_eq!(
        window.view().shown(),
        [
            "editor.folding-arrows",
            "editor.folding-bottom-arrows",
            "editor.fold-file-header",
            "editor.fold-imports",
            "editor.fold-documentation",
            "editor.fold-method-bodies",
            "editor.fold-custom-regions",
        ]
    );
    let headings = headings(&window);
    assert_eq!(headings, ["Code Folding", "Fold by default"]);
    // The way over the page leads out of it.
    click(&mut window.rt, &link_key("path-editor"));
    settle(&mut window.rt, 30);
    assert_eq!(window.view().page(), Some(&editor));
    window.press_in_the_tree(&chevron_key("editor"));
    assert_eq!(window.tree(), closed);
}

/// The headings of the page, its title first.
fn headings(window: &Window) -> Vec<String> {
    let elements = window.rt.elements();
    let headings = elements.iter().filter(|it| it.role == "heading");
    headings.filter_map(|it| it.text.clone()).collect()
}

/// U45: the pages inside of a page that is hidden take the page that is shown with them.
#[test]
fn u45_ui116_a_page_that_is_hidden_gives_place_to_the_one_around_it() {
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Sticky Lines");
    window.press_in_the_tree(&chevron_key("editor"));
    assert_eq!(window.view().page(), Some(&Page::Own("editor")));
    assert!(!window.tree().iter().any(|name| name == ".General"));
}

/// U45, UI-117: a setting has a short name, what it does is under it, and a name that says it all stands alone.
#[test]
fn u45_ui117_a_setting_has_a_short_name() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    let words = |window: &Window, key: &str| {
        let row = setting_key(key);
        let elements = window.rt.elements();
        let inside = elements.iter().filter(|it| it.path.contains(&row));
        inside.filter_map(|it| it.text.clone()).collect::<Vec<_>>()
    };
    window.page("Font");
    let height = words(&window, "editor.line-spacing");
    assert_eq!(height[0], "Line height");
    assert!(height[1].starts_with("The height of a line of the editor"));
    window.page("Editor Tabs");
    let icons = words(&window, "editor.tabs-icons");
    assert_eq!(icons[..2], ["Show file icon", "editor.tabs-icons"]);
    window.page("Acme Tools");
    let greeting = words(&window, GREETING);
    assert_eq!(greeting[..2], ["What the status bar says", GREETING]);
}

/// U45, UI-118: a search leaves the pages it found something on, shows the first of them when the page has nothing, and
/// marks the words; what was shown stays when the page has something, and when the query goes.
#[test]
fn u45_ui118_the_search_goes_to_the_page_and_marks_the_words() {
    let mut window = Window::over(TestProject::new()).with_acme();
    window.open();
    window.search("ligatures");
    assert_eq!(window.tree(), ["Editor", ".Font"]);
    assert_eq!(window.view().page(), Some(&Page::Own("font")));
    let shown = window.view().shown();
    assert_eq!(shown[..3], fonts::FONT_SETTINGS, "the whole page");
    let found = format!("{:?}", element(&window.rt, &page_key("font")));
    assert!(found.contains("Font (1)"), "{found}");
    let elements = window.rt.elements();
    let name = elements.iter().find(|it| {
        let is_the_name = it.text.as_deref() == Some("Enable ligatures");
        is_the_name && it.path.contains(&setting_key("editor.ligatures"))
    });
    assert!(name.is_some());

    window.search("font");
    assert_eq!(window.view().page(), Some(&Page::Own("font")), "it stays");
    // The words are on other pages before it too: the page of this name is meant.
    window.search("file types");
    assert_eq!(window.view().page(), Some(&Page::Own("file-types")));
    // So are the words about Power Save Mode, on a page before it: the page with a setting of this name is meant.
    window.search("spelling");
    let languages = Page::Own("natural-languages");
    assert_eq!(window.view().page(), Some(&languages));
    assert_eq!(window.view().shown()[0], "editor.spelling");
    // Words that are in no name are looked for in what is said of the settings.
    window.search("inlay hints, code vision, spelling.");
    assert!(window.view().shown().contains(&"ui.power-save".to_owned()));
    window.search("ligatures");
    window.search("zzz");
    assert!(window.tree().is_empty());
    assert_eq!(window.view().page(), Some(&Page::Own("font")));
    window.search("");
    assert_eq!(window.view().page(), Some(&Page::Own("font")));
    assert!(window.tree().contains(&".Font".to_owned()));
    // UI-1: it finds the keys too.
    let keys = window.shortcut(FIND_ACTION);
    window.search("find action");
    assert!(window.tree().contains(&"Keymap".to_owned()));
    window.press(&Page::KEYMAP);
    let row = format!("Find Action {keys}");
    assert!(window.bindings().contains(&row), "{:?}", window.bindings());
}

/// U45, UI-121: the window opens with the page and the tree it had, and the buttons go through the pages.
#[test]
fn u45_ui121_the_window_remembers_the_page() {
    let mut window = Window::over(TestProject::new());
    window.open();
    let page = |window: &Window| window.view().page().cloned().unwrap();
    for name in ["Font", "Keymap", "Smart Keys"] {
        window.page(name);
    }
    let tree = window.tree();
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);
    window.open();
    assert_eq!(page(&window), Page::Own("smart-keys"));
    assert_eq!(window.tree(), tree);
    let go = |window: &mut Window, button: &str| {
        click(&mut window.rt, button);
        settle(&mut window.rt, 30);
        page(window)
    };
    assert_eq!(go(&mut window, SETTINGS_BACK_ID), Page::KEYMAP);
    assert_eq!(go(&mut window, SETTINGS_BACK_ID), Page::Own("font"));
    assert_eq!(go(&mut window, SETTINGS_FORWARD_ID), Page::KEYMAP);
    window.page("General");
    let forward = element(&window.rt, SETTINGS_FORWARD_ID);
    assert!(forward.disabled, "another way was taken");
    assert_eq!(go(&mut window, SETTINGS_BACK_ID), Page::KEYMAP);
}

/// U45, UI-125: a person changes the settings of the project: they go into its file, and the file of the person stays; Reset
/// takes a value out of the file of the project only.
#[test]
fn u45_ui125_a_setting_is_written_for_the_project() {
    let mut window = Window::at_acme("[acme]\nfont-size = 20\n");
    let file = window.project.root().join(".webcyclone/settings.toml");
    let reads = |window: &mut Window, text: &str| {
        wait_until(&mut window.rt, text, |_| {
            std::fs::read_to_string(&file).is_ok_and(|read| read == text)
        });
        settle(&mut window.rt, 2);
    };
    window.change_the_ones_of(1);
    assert!(!window.is_modified(SIZE), "the value of the person");
    window.edit(SIZE, "31");
    reads(&mut window, "[acme]\nfont-size = 31\n");
    assert_eq!(window.value(SIZE), Value::from(31));
    assert_eq!(window.file().unwrap(), "[acme]\nfont-size = 20\n");
    let row = crate::testing::element_text(&window.rt, &setting_key(SIZE)).unwrap();
    assert!(row.contains("Set by the project"), "{row}");
    click(&mut window.rt, &reset_key(SIZE));
    reads(&mut window, "[acme]\n");
    assert_eq!(window.value(SIZE), Value::from(20));

    // The next time the window opens with the ones of the person.
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);
    window.open();
    window.edit(SIZE, "21");
    window.written(Some("[acme]\nfont-size = 21\n"));
}

/// U45, UI-125, SEC-2: a program and what counts for the person only are not set for a project.
#[test]
fn u45_ui125_sec2_a_project_names_no_program() {
    let mut window = Window::at_forge();
    let is_out = |window: &Window, key: &str| element(&window.rt, &field_key(key)).disabled;
    let tools = [TOOL, ARGUMENTS];
    assert!(tools.iter().all(|key| !is_out(&window, key)));
    window.change_the_ones_of(1);
    assert!(tools.iter().all(|key| is_out(&window, key)));
    assert!(!is_out(&window, LANGUAGES));
    let row = crate::testing::element_text(&window.rt, &setting_key(TOOL)).unwrap();
    assert!(row.contains("Not for a project"), "{row}");
    window.page("System Settings");
    assert!(is_out(&window, "app.reopen-projects"));
    assert!(!is_out(&window, "editor.autosave"));
    let row = row_of(&window.rt.state, "app.reopen-projects").unwrap();
    assert_eq!(row.layer(SettingsLayer::Project), SettingsLayer::User);
}

/// U45, UI-117: the program of a setting is found in a dialog of the system.
#[test]
fn u45_ui117_a_program_is_found_in_a_dialog() {
    let mut window = Window::at_forge();
    assert!(window.rt.find(&browse_key(LANGUAGES)).is_none());
    assert!(window.rt.find(&browse_key(ARGUMENTS)).is_none());
    let press = |window: &mut Window| {
        click(&mut window.rt, &browse_key(TOOL));
        settle(&mut window.rt, 2);
        assert!(window.rt.file_dialog().is_some());
    };
    press(&mut window);
    window.rt.resolve_file_dialog(None).unwrap();
    settle(&mut window.rt, 2);
    assert_eq!(window.value(TOOL), Value::from(""), "it was closed");
    press(&mut window);
    let tool = PathBuf::from("/opt/forge/bin/forge");
    window.rt.resolve_file_dialog(Some(tool)).unwrap();
    window.written(Some("[forge]\ntool = \"/opt/forge/bin/forge\"\n"));
    assert_eq!(window.view().field(TOOL), Some("/opt/forge/bin/forge"));
    press(&mut window);
    let (_, options) = window.rt.file_dialog().unwrap();
    let beside = options.directory.as_deref();
    assert_eq!(beside, Some(Path::new("/opt/forge/bin")));
    window.rt.refuse_file_dialog("no dialogs here");
    window.wait("the row says why", |view| view.error(TOOL).is_some());
    let error = window.view().error(TOOL).unwrap();
    assert!(error.contains("no dialogs here"), "{error}");
}

/// U45, UI-117: a list has an item on each line, so that an argument may have a comma; it is written when the focus leaves.
#[test]
fn u45_ui117_a_list_has_an_item_on_each_line() {
    let mut window = Window::at_forge();
    let height = |window: &Window| rect(&window.rt, &field_key(ARGUMENTS))[3];
    let one = height(&window);
    window.write(ARGUMENTS, "--types=a,b");
    press_keys(&mut window.rt, "enter");
    type_text(&mut window.rt, "--fast");
    settle(&mut window.rt, 2);
    assert!(height(&window) > one, "it grows");
    click(&mut window.rt, SETTINGS_SEARCH_ID);
    let written = "[forge]\narguments = [\"--types=a,b\", \"--fast\"]\n";
    window.written(Some(written));
    assert_eq!(window.view().field(ARGUMENTS), Some("--types=a,b\n--fast"));

    // A long list with long items stays in its field, and scrolls there.
    let items = format!("{}{}", "--a-long-argument".repeat(4), "\n-b".repeat(8));
    window.write(ARGUMENTS, &items);
    settle(&mut window.rt, 2);
    let row = rect(&window.rt, &setting_key(ARGUMENTS));
    let place = rect(&window.rt, &format!("{}-lines", field_key(ARGUMENTS)));
    assert!(place[1] >= row[1] && place[1] + place[3] <= row[1] + row[3]);
    assert!(place[0] >= row[0] && place[0] + place[2] <= row[0] + row[2]);
    let list = element(&window.rt, &field_key(ARGUMENTS));
    let seen = list.visible;
    for at in [0, 1] {
        let (from, to) = (place[at] - 1., place[at] + place[at + 2] + 1.);
        assert!(
            seen[at] >= from && seen[at] + seen[at + 2] <= to,
            "{seen:?}"
        );
    }
}

/// U45: the name of a setting is whole whatever its standard value is: a long value goes under it.
#[test]
fn u45_the_name_of_a_setting_is_whole() {
    const LONG: &str = "long.a-setting-with-a-rather-long-name";
    let default = Value::Texts(vec!["an-item-of-a-long-list".into(); 12]);
    let setting = Setting {
        key: LONG.into(),
        kind: default.kind(),
        default,
        description_key: "words".into(),
        choices: Vec::new(),
        program: false,
    };
    let mut plugin = core_testing::plugin("long", vec![setting.into()]);
    plugin.manifest.name_key = "name".into();
    plugin.manifest.strings[0].toml = "name = \"Long\"\nwords = \"A long list\"\n".into();
    plugin.handlers = core_testing::handlers(|_| std::future::ready(Ok(())));
    let mut window = Window::over(TestProject::new());
    let registry = window.core().registry.clone();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    settle(&mut window.rt, 2);
    window.open();
    window.page("Long");
    let elements = window.rt.elements();
    let place_of = |words: &str| {
        let mut texts = elements.iter().filter(|it| it.text.is_some());
        let found = texts.find(|it| it.text.as_deref().unwrap().starts_with(words));
        found.unwrap_or_else(|| panic!("no {words}")).rect
    };
    let (name, value) = (place_of(LONG), place_of("Default: "));
    let field = rect(&window.rt, &field_key(LONG));
    assert!(value[1] >= name[1] + name[3], "{name:?} {value:?}");
    assert!(name[0] + name[2] <= field[0] && value[0] + value[2] <= field[0]);
}

/// U45, UI-121: a page comes back to the place it was scrolled to, in the open window and in the one that opens again.
#[test]
fn u45_ui121_a_page_comes_back_where_it_was() {
    let mut window = Window::over(TestProject::new());
    window.open();
    window.page("Editor Tabs");
    let content = content_key("editor-tabs");
    let place = |window: &Window| window.rt.scroll_offset_f64(&content).map(|(_, y)| y);
    assert_eq!(place(&window), Some(0.));
    window.rt.update({
        let content = content.clone();
        move |_, tx| tx.scroll_to_instant(content, 0., 120.)
    });
    settle(&mut window.rt, 5);
    assert_eq!(place(&window), Some(120.));
    window.page("Font");
    window.page("Editor Tabs");
    settle(&mut window.rt, 30);
    assert_eq!(place(&window), Some(120.), "the page was shown again");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 30);
    window.open();
    assert_eq!(place(&window), Some(120.), "the window opened again");
    // What a search finds is shown whatever the place was.
    window.page("Font");
    window.search("double-click hides");
    settle(&mut window.rt, 30);
    assert_eq!(window.view().page(), Some(&Page::Own("editor-tabs")));
    let key = setting_key("editor.tabs-double-click-hides-tool-windows");
    let row = element(&window.rt, &key);
    let hidden = row.rect[3] - row.visible[3];
    assert!(hidden <= 1., "all of it is in sight but {hidden}");
}

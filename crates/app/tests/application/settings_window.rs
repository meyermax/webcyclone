//! UI-6 and UI-1: the settings window in the application. Its settings come from the registry; a change is
//! written into the file of the user as text; an edit of a file elsewhere is seen without a restart; the
//! keymap page shows the bindings with their conflicts and clashes.

use gpui_kit::{
    Role, TestAppContext,
    test::{ClickOptions, ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_core::{
    TrustLevel, WATCH_INTERVAL,
    api::{
        Plugin,
        settings::{Setting, SettingChoice},
        values::Value,
    },
    testing,
};
use webcyclone_ui::{
    FIND_ACTION, OPEN_SETTINGS,
    search::{FIND_IN_FILES, GO_TO_FILE, GO_TO_SYMBOL, SEARCH_EVERYWHERE},
    settings_window::{
        KEYMAP_CONFLICTS_ID, KEYMAP_SEARCH_ID, SETTING_FIELD_ID, SETTING_RESET_ID,
        SETTINGS_PROBLEM_ID, SETTINGS_SEARCH_ID, SETTINGS_WINDOW_ID,
    },
};

use crate::support::{Profile, Running, user_binding};

const SIZE: &str = "acme.font-size";
const WRAP: &str = "acme.wrap";
const GREETING: &str = "acme.greeting";
const FORMATTER: &str = "acme.formatter";
const INTERVAL: &str = "ui.double-tap-interval";
/// What selects all text in a field.
const SELECT_ALL: &str = if cfg!(target_os = "macos") {
    "cmd-a"
} else {
    "ctrl-a"
};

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
        setting("acme.ratio", 1.5.into(), "ratio").into(),
        setting(GREETING, "hello".into(), "greeting").into(),
        Setting {
            choices: vec![choice("server", "server"), choice("prettier", "prettier")],
            ..setting(FORMATTER, "server".into(), "formatter")
        }
        .into(),
    ];
    let mut plugin = testing::plugin("acme", contributions);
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
    plugin.handlers = testing::handlers(|_| std::future::ready(Ok(())));
    plugin
}

impl Running {
    fn with_acme(self) -> Self {
        let registry = &self.app.registry;
        registry.register(acme(), TrustLevel::BuiltIn).unwrap();
        self.settle();
        self
    }

    fn open_settings(&self) {
        self.press_shortcut(OPEN_SETTINGS);
        assert!(self.settings_page().is_some(), "the settings window opens");
    }

    /// Long enough for the watch of the files to look at them.
    fn let_the_files_be_looked_at(&self) {
        let executor = self.cx.borrow().executor();
        executor.advance_clock(WATCH_INTERVAL * 2);
        self.settle();
    }

    fn in_settings<R>(&self, find: impl FnOnce(&mut gpui_kit::test::ScopedWindow<'_>) -> R) -> R {
        self.update(|window, _| find(&mut window.within(SETTINGS_WINDOW_ID)))
    }

    /// The names of the pages, in order.
    fn pages(&self) -> Vec<String> {
        let pages = self.in_settings(|window| window.find_all_by_role(Role::Tab));
        let pages = pages.iter().map(|page| page.label().unwrap().to_owned());
        pages.collect()
    }

    fn click_page(&self, name: &str) {
        let pages = self.in_settings(|window| window.find_all_by_role(Role::Tab));
        let page = pages.iter().find(|page| page.label() == Some(name));
        self.click_at_element(page.unwrap_or_else(|| panic!("no page {name}")));
    }

    fn click_at_element(&self, element: &ElementSnapshot) {
        let center = element.bounds().center();
        self.update(|window, cx| {
            let origin = window.find(SETTINGS_WINDOW_ID).bounds().origin;
            let options = ClickOptions::new().with_offset(center - origin);
            window.click_with_options(SETTINGS_WINDOW_ID, options, cx);
        });
        self.settle();
    }

    /// The keys of the settings that are shown.
    fn shown_settings(&self) -> Vec<String> {
        let rows = self.in_settings(|window| window.find_all_by_role(Role::Group));
        let rows = rows.iter().filter(|row| row.visible());
        rows.map(|row| row.label().unwrap().to_owned()).collect()
    }

    /// The settings of the page with keys that begin with `prefix`, also the ones below what the page shows: the page
    /// of the editor is longer than the window of the tests (UI-15).
    fn settings_of_page(&self, prefix: &str) -> Vec<String> {
        let rows = self.in_settings(|window| window.find_all_by_role(Role::Group));
        let labels = rows.iter().filter_map(|row| row.label());
        let labels = labels.filter(|label| label.starts_with(prefix));
        labels.map(str::to_owned).collect()
    }

    fn row(&self, key: &str) -> ElementSnapshot {
        self.in_settings(|window| window.find(format!("setting:{key}")))
    }

    /// The text in the field of a setting, as the field shows it.
    fn field_text(&self, key: &str) -> Option<String> {
        let row = format!("setting:{key}");
        let fields =
            self.in_settings(|window| window.within(row).find_all_by_role(Role::TextInput));
        Some(fields.first()?.value()?.to_owned())
    }

    fn is_modified(&self, key: &str) -> bool {
        let id = format!("setting:{key}");
        self.in_settings(|window| window.within(id).try_find(SETTING_RESET_ID).is_some())
    }

    fn search(&self, query: &str) {
        self.in_settings_click(SETTINGS_SEARCH_ID);
        self.press(SELECT_ALL);
        self.press("backspace");
        if !query.is_empty() {
            self.type_text(query);
        }
    }

    fn in_settings_click(&self, id: &str) {
        self.update(|window, cx| window.within(SETTINGS_WINDOW_ID).click(id.to_owned(), cx));
        self.settle();
    }

    /// Clicks something in the row of a setting.
    fn click_in_row(&self, key: &str, id: &str) {
        let row = format!("setting:{key}");
        self.update(|window, cx| {
            let mut settings = window.within(SETTINGS_WINDOW_ID);
            settings.within(row).click(id.to_owned(), cx);
        });
        self.settle();
    }

    /// Replaces the text of the field of a setting and presses Enter.
    fn edit(&self, key: &str, text: &str) {
        self.click_in_row(key, SETTING_FIELD_ID);
        self.press(SELECT_ALL);
        self.type_text(text);
        self.press("enter");
    }

    /// What the row of a setting says is wrong.
    fn row_error(&self, key: &str) -> Option<String> {
        let row = format!("setting:{key}");
        let alerts = self.in_settings(|window| window.within(row).find_all_by_role(Role::Alert));
        Some(alerts.first()?.label()?.to_owned())
    }

    fn problems(&self) -> Vec<String> {
        let problems = self.in_settings(|window| window.find_all(SETTINGS_PROBLEM_ID));
        let problems = problems.iter();
        problems
            .map(|problem| problem.label().unwrap().to_owned())
            .collect()
    }

    /// The rows of the keymap page: the action, the keys, what is wrong.
    fn keymap_rows(&self) -> Vec<(String, String, String)> {
        let rows = self.in_settings(|window| window.find_all_by_role(Role::Row));
        let rows = rows.iter().map(|row| {
            let text = |text: Option<&str>| text.unwrap_or_default().to_owned();
            (
                text(row.label()),
                text(row.value()),
                text(row.description()),
            )
        });
        rows.collect()
    }

    fn keymap_row(&self, action: &str, keys: &str) -> (String, String, String) {
        let rows = self.keymap_rows();
        let row = rows
            .iter()
            .find(|(title, shown, _)| title == action && shown == keys);
        row.unwrap_or_else(|| panic!("no row {action} {keys}: {rows:?}"))
            .clone()
    }

    fn search_keymap(&self, query: &str) {
        self.in_settings_click(KEYMAP_SEARCH_ID);
        self.press(SELECT_ALL);
        self.press("backspace");
        if !query.is_empty() {
            self.type_text(query);
        }
    }
}

fn settings_file(profile: &Profile, text: &str) {
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    std::fs::write(profile.settings(), text).unwrap();
}

/// The window opens by its shortcut and from Find Action, and Escape closes it.
#[gpui_kit::test]
fn ui6_the_settings_window_opens_by_its_shortcut_and_from_find_action(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_settings();
    assert_eq!(running.settings_page().as_deref(), Some("Plugin(\"ui\")"));
    running.press("escape");
    assert_eq!(running.settings_page(), None);

    running.run_from_palette("Settings");
    assert!(running.settings_page().is_some());
    assert!(!running.is_palette_open());
    // Again: the same window keeps the focus.
    running.press_shortcut(OPEN_SETTINGS);
    let windows = running.update(|window, _| window.find_all(SETTINGS_WINDOW_ID));
    assert_eq!(windows.len(), 1);
    assert_eq!(running.messages(), [""; 0]);
}

/// A page for every plugin with settings, by the name of the plugin; a field for every setting.
#[gpui_kit::test]
fn ui6_the_window_has_a_page_of_each_plugin_with_its_settings(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx).with_acme();
    running.open_settings();
    assert_eq!(
        running.pages(),
        pages_with(&["Keymap", "Interface", "Editor", "Application", "Acme Tools"])
    );
    assert_eq!(running.shown_settings(), ["ui.theme", INTERVAL]);
    let interval = running.row(INTERVAL);
    assert_eq!(interval.value(), Some("500"));
    let description = interval.description().unwrap();
    assert!(description.contains("Shift Shift"), "{description}");

    // ED-5: the documents save themselves unless the user says otherwise.
    running.click_page("Editor");
    // NAV-2: the list of completions while typing, unless the user says otherwise.
    assert_eq!(
        running.settings_of_page("editor."),
        [
            "editor.autosave",
            // UI-15: the font of the code, the standard one unless the user says otherwise.
            "editor.font-family",
            "editor.font-size",
            "editor.line-spacing",
            "editor.complete-while-typing",
            "editor.format-on-save",
            // NAV-8: the marks of inheritance, unless the user says otherwise.
            "editor.inheritance-marks",
            // UI-22: who last changed the line of the caret, unless the user says otherwise.
            "editor.inline-annotations"
        ]
    );

    running.click_page("Acme Tools");
    assert_eq!(
        running.shown_settings(),
        [SIZE, WRAP, "acme.ratio", GREETING, FORMATTER]
    );
    assert_eq!(running.row(FORMATTER).value(), Some("server"));

    // A plugin that goes takes its page with it.
    running.app.registry.unregister("acme").unwrap();
    running.settle();
    assert_eq!(
        running.pages(),
        pages_with(&["Keymap", "Interface", "Editor", "Application"])
    );
}

/// UI-6: the search finds a setting by its description, its key and the name of its plugin.
#[gpui_kit::test]
fn ui6_the_search_finds_settings_by_description_key_and_plugin(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx).with_acme();
    running.open_settings();
    // The settings of the agent name Claude Code in their descriptions (docs/decisions/0112).
    let claude: &[&str] = match crate::support::HAS_AGENT {
        true => &["agent.claude-path", "agent.claude-arguments"],
        false => &[],
    };
    // The threshold of a suggested port speaks of the own code of a plugin (docs/decisions/0128).
    let own_code: &[&str] = match crate::support::HAS_PLUGINS {
        true => &["plugins.port-threshold"],
        false => &[],
    };
    for (query, found) in [
        ("letters", &[SIZE][..]),
        ("LETTERS editor", &[SIZE]),
        // The terminal has a `font-size` too.
        ("font-size acme", &[SIZE]),
        ("acme.wrap", &[WRAP]),
        (
            "acme tools",
            &[SIZE, WRAP, "acme.ratio", GREETING, FORMATTER],
        ),
        ("theme", &["ui.theme"]),
        ("shift", &[INTERVAL]),
        ("claude code", claude),
        ("formats the code", &[FORMATTER]),
        ("own code", own_code),
        ("loses the focus", &["editor.autosave"]),
        ("nothing like it", &[]),
    ] {
        running.search(query);
        assert_eq!(running.shown_settings(), found, "{query}");
    }
    // The pages say how many of theirs are found.
    running.search("line");
    let pages = running.pages();
    assert_eq!(
        pages,
        pages_with(&["Keymap", "Interface", "Editor", "Application", "Acme Tools"])
    );
    running.search("");
    assert_eq!(running.shown_settings(), ["ui.theme", INTERVAL]);
}

/// UI-6 (step 11 of stage 3, docs/decisions/0061): the settings of the terminal and the path of `git` are on the
/// pages of their plugins and found by the search; a change works without a restart (`terminal.rs`,
/// `builtin/git/run.rs`).
#[gpui_kit::test]
fn ui6_run1_git1_the_settings_of_the_terminal_and_of_git_are_on_their_pages(
    cx: &mut TestAppContext,
) {
    if !crate::support::HAS_TERMINAL || !crate::support::HAS_GIT {
        return;
    }
    let running = Profile::new().start(cx);
    running.open_settings();
    running.click_page("Terminal");
    let terminal = [
        "terminal.shell-path",
        "terminal.shell-arguments",
        "terminal.font-family",
        "terminal.font-size",
        "terminal.option-as-meta",
        // Finding 3 of the review B of stage 3 (docs/decisions/0063).
        "terminal.programs-write-the-clipboard",
    ];
    assert_eq!(running.shown_settings(), terminal);
    let row = running.row("terminal.option-as-meta");
    let description = row.description().unwrap();
    assert!(description.contains("Option is Meta"), "{description}");
    running.click_page("Git");
    assert_eq!(running.shown_settings(), ["git.path"]);
    for (query, found) in [
        ("shell of a new tab", &terminal[..2]),
        ("font terminal", &terminal[2..4]),
        ("meta", &terminal[4..5]),
        ("osc 52", &terminal[5..]),
        ("git.path", &["git.path"][..]),
    ] {
        running.search(query);
        assert_eq!(running.shown_settings(), found, "{query}");
    }
}

/// UI-6: a change in the window is written into the file as text: comments and order stay.
#[gpui_kit::test]
fn ui6_a_change_is_written_into_the_file_with_its_comments(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let text = "# My settings.\n\n[acme]\n# Bigger letters.\nfont-size = 16 # for the evening\ngreeting = 'hi'\n";
    settings_file(&profile, text);
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    assert_eq!(running.row(SIZE).value(), Some("16"));
    assert!(running.is_modified(SIZE));
    assert!(!running.is_modified(WRAP));

    running.edit(SIZE, "18");
    assert_eq!(running.setting(SIZE), Value::from(18));
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(written, text.replace("16", "18"));

    running.click_in_row(WRAP, SETTING_FIELD_ID);
    assert_eq!(running.setting(WRAP), Value::from(true));
    assert!(running.is_modified(WRAP));
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(written, text.replace("16", "18") + "wrap = true\n");
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-6: a reset removes the line of the value; the default counts again.
#[gpui_kit::test]
fn ui6_a_reset_removes_the_value_from_the_file(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let text = "[acme]\n# Bigger letters.\nfont-size = 16 # for the evening\ngreeting = 'hi'\n";
    settings_file(&profile, text);
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    running.click_in_row(SIZE, SETTING_RESET_ID);
    assert_eq!(running.setting(SIZE), Value::from(14));
    assert_eq!(running.row(SIZE).value(), Some("14"));
    assert!(!running.is_modified(SIZE));
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(written, "[acme]\n# Bigger letters.\ngreeting = 'hi'\n");
}

/// A choice is picked from the list of the choices of the setting.
#[gpui_kit::test]
fn ui6_a_choice_is_picked_from_its_list(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    running.click_in_row(FORMATTER, SETTING_FIELD_ID);
    let items = running.update(|window, _| window.find_all_by_role(Role::MenuItem));
    let labels: Vec<_> = items
        .iter()
        .map(|item| item.label().unwrap_or_default())
        .collect();
    assert_eq!(labels, ["Language server", "Prettier"]);
    let prettier = items
        .iter()
        .find(|item| item.label() == Some("Prettier"))
        .unwrap();
    running.click_at_element(prettier);
    assert_eq!(running.setting(FORMATTER), Value::from("prettier"));
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(written, "[acme]\nformatter = \"prettier\"\n");
}

/// AG-6: a text that is not a value of the kind of the setting is named in its row and not written.
#[gpui_kit::test]
fn ag6_a_text_that_does_not_fit_is_named_in_its_row(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    running.edit(SIZE, "big");
    assert_eq!(running.setting(SIZE), Value::from(14));
    assert_eq!(
        running.row_error(SIZE).as_deref(),
        Some("Write a whole number")
    );
    assert!(!profile.settings().exists());

    running.edit(SIZE, "15");
    assert_eq!(running.row_error(SIZE), None);
    assert_eq!(running.setting(SIZE), Value::from(15));
}

/// UI-6: an edit of the file in another editor is seen in the window and used without a restart.
#[gpui_kit::test]
fn ui6_an_edit_of_the_file_elsewhere_is_seen_and_used(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    settings_file(&profile, "[acme]\nfont-size = 20\ngreeting = \"hey\"\n");
    running.let_the_files_be_looked_at();
    assert_eq!(running.setting(SIZE), Value::from(20));
    assert_eq!(running.row(SIZE).value(), Some("20"));
    assert_eq!(running.field_text(SIZE).as_deref(), Some("20"));
    assert_eq!(running.field_text(GREETING).as_deref(), Some("hey"));
    assert!(running.is_modified(SIZE));

    std::fs::remove_file(profile.settings()).unwrap();
    running.let_the_files_be_looked_at();
    assert_eq!(running.setting(SIZE), Value::from(14));
    assert_eq!(running.field_text(SIZE).as_deref(), Some("14"));
}

/// A value of the file of the project counts over the one of the user; the row says so, and a change and a
/// reset go to the file of the project.
#[gpui_kit::test]
fn ui6_a_value_of_the_project_is_changed_and_reset_in_its_file(cx: &mut TestAppContext) {
    let profile = Profile::new();
    settings_file(&profile, "[acme]\nfont-size = 20\n");
    let project = profile.project().join(".webcyclone/settings.toml");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(&project, "# The project.\nacme.font-size = 30\n").unwrap();
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    assert_eq!(running.field_text(SIZE).as_deref(), Some("30"));
    assert!(running.is_modified(SIZE));

    running.edit(SIZE, "31");
    assert_eq!(running.setting(SIZE), Value::from(31));
    let project_text = std::fs::read_to_string(&project).unwrap();
    assert_eq!(project_text, "# The project.\nacme.font-size = 31\n");
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        "[acme]\nfont-size = 20\n"
    );

    running.click_in_row(SIZE, SETTING_RESET_ID);
    assert_eq!(
        running.setting(SIZE),
        Value::from(20),
        "the user's value again"
    );
    assert_eq!(
        std::fs::read_to_string(&project).unwrap(),
        "# The project.\n"
    );
    assert!(
        running.is_modified(SIZE),
        "the file of the user still has it"
    );
}

/// AG-6: an error in the file is shown in the window and in a message; the values from before stay.
#[gpui_kit::test]
fn ag6_an_error_in_the_file_is_shown_and_the_values_stay(cx: &mut TestAppContext) {
    let profile = Profile::new();
    settings_file(&profile, "[acme]\nfont-size = 20\n");
    let running = profile.start(cx).with_acme();
    running.open_settings();
    running.click_page("Acme Tools");
    assert_eq!(running.problems(), [""; 0]);

    settings_file(&profile, "[acme]\nfont-size = = 21\n");
    running.let_the_files_be_looked_at();
    assert_eq!(running.setting(SIZE), Value::from(20));
    let problems = running.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("settings.toml, line 2"),
        "{problems:?}"
    );
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("settings.toml, line 2"),
        "{messages:?}"
    );

    settings_file(&profile, "[acme]\nfont-size = 21\n");
    running.let_the_files_be_looked_at();
    assert_eq!(running.setting(SIZE), Value::from(21));
    assert_eq!(running.problems(), [""; 0]);
}

/// UI-15: a value of the font of the code that its check refuses is a problem of the file in the window, in its own
/// words, and the row says the value of the next layer is used.
#[gpui_kit::test]
fn ui15_a_refused_value_of_the_font_is_a_problem_of_the_file_in_the_window(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    settings_file(&profile, "[editor]\nfont-size = 200\n");
    let running = profile.start(cx);
    running.open_settings();
    let problems = running.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains(
            "settings.toml, line 2, setting editor.font-size: the size is 200, the editor takes a number from 6 to 72, \
             or 0 for the standard size."
        ),
        "{problems:?}"
    );
    assert_eq!(running.setting("editor.font-size"), Value::Number(0.));

    settings_file(&profile, "[editor]\nfont-size = 14\n");
    running.let_the_files_be_looked_at();
    assert_eq!(running.problems(), [""; 0]);
    assert_eq!(running.setting("editor.font-size"), Value::Number(14.));
}

/// The window opens the files of the user; one that is not there is made with comments that explain it.
#[gpui_kit::test]
fn ui1_the_window_opens_the_keymap_file_and_makes_it_first(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_settings();
    running.click_page("Keymap");
    running.in_settings_click("ui.open-keymap-file");
    assert_eq!(running.opened(), ["keymap.toml"]);
    let text = std::fs::read_to_string(profile.keymap()).unwrap();
    let keys = running.shortcut(FIND_ACTION).to_string();
    assert!(text.contains(&format!("# keys = \"{keys}\"")), "{text}");
    let table: toml::Table = text.parse().unwrap();
    assert!(table.is_empty(), "only comments: {text}");

    // A file that is there stays as it is.
    std::fs::write(profile.keymap(), "# mine\n").unwrap();
    running.run_from_palette("Open Keymap File");
    assert_eq!(running.opened(), ["keymap.toml", "keymap.toml"]);
    assert_eq!(
        std::fs::read_to_string(profile.keymap()).unwrap(),
        "# mine\n"
    );

    running.run_from_palette("Open Settings File");
    assert_eq!(
        running.opened(),
        ["keymap.toml", "keymap.toml", "settings.toml"]
    );
    let text = std::fs::read_to_string(profile.settings()).unwrap();
    let table: toml::Table = text.parse().unwrap();
    assert!(table.is_empty() && text.starts_with('#'), "{text}");
    running.read_files_again();
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-1: the keymap page lists every action with its keys and where they come from.
#[gpui_kit::test]
fn ui1_the_keymap_page_lists_the_actions_and_their_keys(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.keymap(), user_binding("f6", OPEN_SETTINGS)).unwrap();
    let running = profile.start(cx);
    running.open_settings();
    running.click_page("Keymap");
    let find_action = running.shortcut(FIND_ACTION).to_string();
    assert_eq!(
        running.keymap_row("Find Action", &find_action),
        ("Find Action".to_owned(), find_action.clone(), String::new())
    );
    running.keymap_row("Settings", "f6");
    running.keymap_row("Open Keymap File", "");
    let rows = running.keymap_rows();
    let settings: Vec<_> = rows
        .iter()
        .filter(|(title, ..)| title == "Settings")
        .collect();
    assert_eq!(
        settings.len(),
        2,
        "the file of the user and the default: {rows:?}"
    );
    assert_eq!(settings[0].1, "f6", "the strongest first");
}

/// UI-1, ED-5: the actions of the documents are on the keymap page with the keys of the keymap of the core,
/// and nothing is wrong with them.
#[gpui_kit::test]
fn ui1_the_keymap_page_lists_the_actions_of_the_documents(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_settings();
    running.click_page("Keymap");
    for (query, title, command) in [
        ("save", "Save All", Some("editor.save-all")),
        ("save", "Save", None),
        ("close tab", "Close Tab", Some("editor.close-tab")),
        (
            "reload",
            "Reload from Disk",
            Some("editor.reload-from-disk"),
        ),
        ("unsaved", "Keep Unsaved Changes", None),
    ] {
        running.search_keymap(query);
        let keys = command.map(|command| running.shortcut(command).to_string());
        let keys = keys.unwrap_or_default();
        let (_, _, issue) = running.keymap_row(title, &keys);
        assert_eq!(issue, "", "{title}");
    }
}

/// UI-1, NAV-6, NAV-7: the commands of search (step 8) are on the keymap page with the keys of the keymaps of
/// the core, and nothing is wrong with them.
#[gpui_kit::test]
fn ui1_the_keymap_page_lists_the_commands_of_search(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_settings();
    running.click_page("Keymap");
    for (query, title, command) in [
        ("everywhere", "Search Everywhere", SEARCH_EVERYWHERE),
        ("go to", "Go to File", GO_TO_FILE),
        ("go to", "Go to Symbol", GO_TO_SYMBOL),
        ("files", "Find in Files", FIND_IN_FILES),
    ] {
        running.search_keymap(query);
        let keys = running.shortcut(command).to_string();
        let (_, _, issue) = running.keymap_row(title, &keys);
        assert_eq!(issue, "", "{title}");
    }
}

/// UI-1: a conflict is seen in the keymap page on both bindings.
#[gpui_kit::test]
fn ui1_a_conflict_is_seen_in_the_keymap_page(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let keys = running.shortcut(FIND_ACTION).to_string();
    drop(running);
    std::fs::write(profile.keymap(), user_binding(&keys, OPEN_SETTINGS)).unwrap();
    let running = profile.start(cx);
    assert_eq!(running.app.keymap.keymap().conflicts().len(), 1);
    running.open_settings();
    running.click_page("Keymap");
    let (_, _, find_action) = running.keymap_row("Find Action", &keys);
    assert_eq!(find_action, "Settings takes these keys where both work.");
    let (_, _, settings) = running.keymap_row("Settings", &keys);
    assert_eq!(
        settings,
        "These keys run it where Find Action is bound to them too."
    );

    // Only what is wrong.
    running.in_settings_click("problems-only");
    let rows = running.keymap_rows();
    let titles: Vec<_> = rows
        .iter()
        .map(|(title, keys, _)| format!("{title} {keys}"))
        .collect();
    // The keys of the reference that the system takes stay (docs/decisions/0031, 0033).
    let mut expected = vec![format!("Find Action {keys}"), format!("Settings {keys}")];
    expected.extend(match webcyclone_core::current_platform() {
        webcyclone_core::api::keymap::Platform::Macos => vec![
            "Show Context Actions alt-enter".to_owned(),
            "Select Next Tab ctrl-right".to_owned(),
            "Select Previous Tab ctrl-left".to_owned(),
            // The same keys in the tabs of a tool window (UI-25).
            "Next Tab of Tool Window ctrl-right".to_owned(),
            "Previous Tab of Tool Window ctrl-left".to_owned(),
        ],
        webcyclone_core::api::keymap::Platform::Linux => vec![
            "Show Usages ctrl-alt-f7".to_owned(),
            "Reformat Code ctrl-alt-l".to_owned(),
        ],
        webcyclone_core::api::keymap::Platform::Windows => Vec::new(),
    });
    let mut titles = titles;
    titles.sort();
    expected.sort();
    assert_eq!(titles, expected);
}

/// UI-1: keys that the system or typing takes are seen in the keymap page.
#[gpui_kit::test]
fn ui1_keys_of_the_system_and_of_typing_are_seen_in_the_keymap_page(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let system = if cfg!(target_os = "macos") {
        "cmd-h"
    } else {
        "alt-f4"
    };
    let file = user_binding(system, OPEN_SETTINGS) + &user_binding("q", "ui.open-keymap-file");
    std::fs::write(profile.keymap(), file).unwrap();
    let running = profile.start(cx);
    running.open_settings();
    running.click_page("Keymap");
    let (_, _, issue) = running.keymap_row("Settings", system);
    let what = if cfg!(target_os = "macos") {
        "Hide the application"
    } else {
        "Close the window"
    };
    assert_eq!(issue, format!("The system takes these keys: {what}."));
    let (_, _, issue) = running.keymap_row("Open Keymap File", "q");
    assert_eq!(issue, "The keys type text where the binding works.");
}

/// UI-1: the keymap page finds by the action and by the keys.
#[gpui_kit::test]
fn ui1_the_keymap_page_finds_by_action_and_by_keys(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_settings();
    running.click_page("Keymap");
    let find_action = running.shortcut(FIND_ACTION).to_string();
    let titles = |running: &Running| {
        let rows = running.keymap_rows();
        rows.into_iter()
            .map(|(title, ..)| title)
            .collect::<Vec<_>>()
    };
    running.search_keymap("find act");
    assert_eq!(titles(&running), ["Find Action"]);
    running.search_keymap("ui.open-settings");
    assert_eq!(titles(&running), ["Open Settings File", "Settings"]);
    running.search_keymap("ui.open-settings-file");
    assert_eq!(titles(&running), ["Open Settings File"]);
    running.search_keymap(&find_action);
    assert_eq!(titles(&running), ["Find Action"]);
    running.search_keymap(&find_action.replace('-', " ").to_uppercase());
    assert_eq!(titles(&running), ["Find Action"]);
    if cfg!(target_os = "macos") {
        running.search_keymap("⌘⇧A");
        assert_eq!(titles(&running), ["Find Action"]);
    }
    running.search_keymap("no such action");
    assert_eq!(titles(&running), [""; 0]);
}

/// UI-1: an edit of the keymap file counts without a restart; one with an error keeps the bindings and is
/// seen in the keymap page and in a message.
#[gpui_kit::test]
fn ui1_an_edit_of_the_keymap_file_counts_without_a_restart(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    std::fs::write(profile.keymap(), user_binding("f6", OPEN_SETTINGS)).unwrap();
    running.let_the_files_be_looked_at();
    running.press("f6");
    assert!(running.settings_page().is_some(), "the new binding works");
    running.click_page("Keymap");
    running.keymap_row("Settings", "f6");

    std::fs::write(
        profile.keymap(),
        "[[bindings]]\nkeys = \"f7\"\ncommand = \"ui.open-settings\"\nkeys = \"f8\"\n",
    )
    .unwrap();
    running.let_the_files_be_looked_at();
    let problems = running.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("keymap.toml, line 4"), "{problems:?}");
    running.keymap_row("Settings", "f6");
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("keymap.toml, line 4"), "{messages:?}");
    running.press("escape");
    running.press("f6");
    assert!(
        running.settings_page().is_some(),
        "the bindings in force stay"
    );
}

/// The pages of the window: the plugin `lsp` has one of its own (`lsp.node`).
fn pages_with(pages: &[&str]) -> Vec<String> {
    let mut pages: Vec<String> = pages.iter().map(|page| (*page).to_owned()).collect();
    // After the plugins of the core and of the application, in the order of the build: the ones that draw views
    // of their own after the others (`git`, docs/decisions/0052).
    let at = pages
        .iter()
        .position(|page| page == "Application")
        .map_or(0, |at| at + 1);
    let built_in = [
        (crate::support::HAS_LSP, "TypeScript Language Server"),
        // The threshold of a suggested port to Rust (docs/decisions/0128).
        (crate::support::HAS_PLUGINS, "Plugins"),
        // Claude Code in a tab of the terminal (docs/decisions/0112): its program and its arguments.
        (crate::support::HAS_AGENT, "Agent"),
        (crate::support::HAS_GIT, "Git"),
        (crate::support::HAS_TERMINAL, "Terminal"),
    ];
    let built_in = built_in.into_iter().filter(|(has, _)| *has);
    let built_in = built_in.map(|(_, page)| page.to_owned());
    pages.splice(at..at, built_in);
    pages
}

/// UI-6 (finding 6 of the review of stage 2): Tab goes from the search to the list of pages, the arrows go
/// through the pages, Enter goes into the page shown: on the keymap page, its search.
#[gpui_kit::test]
fn ui6_the_pages_of_the_window_are_chosen_by_the_keyboard(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx).with_acme();
    running.open_settings();
    let first = running.settings_page();
    assert_ne!(
        first.as_deref(),
        Some("Keymap"),
        "the settings of a plugin first"
    );
    running.press("tab");
    running.press("up");
    assert_eq!(running.settings_page().as_deref(), Some("Keymap"));
    running.press("up");
    assert_eq!(
        running.settings_page().as_deref(),
        Some("Keymap"),
        "the first one"
    );
    running.press("down");
    assert_eq!(running.settings_page(), first);
    running.press("down");
    assert_ne!(running.settings_page(), first, "the next plugin");
    running.press("up up");
    running.press("enter");
    running.type_text("find act");
    let rows = running.keymap_rows();
    let titles: Vec<_> = rows.into_iter().map(|(title, ..)| title).collect();
    assert_eq!(titles, ["Find Action"], "typed in the search of the keymap");
}

/// UI-1, UI-6 (finding 6 of the review of stage 2): the entry of the keymap counts its conflicts, and the
/// search of the window finds the keys by the action and by the keys, with what is wrong with them.
#[gpui_kit::test]
fn ui1_ui6_the_search_of_the_window_finds_keys_and_the_keymap_counts_conflicts(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let keys = running.shortcut(FIND_ACTION).to_string();
    drop(running);
    std::fs::write(profile.keymap(), user_binding(&keys, OPEN_SETTINGS)).unwrap();
    let running = profile.start(cx);
    running.open_settings();
    let conflicts = running.in_settings(|window| window.find(KEYMAP_CONFLICTS_ID));
    assert_eq!(conflicts.label(), Some("1 conflict"));
    running.search(&keys);
    let rows = running.keymap_rows();
    let found: Vec<_> = rows
        .iter()
        .map(|(title, keys, _)| (title.as_str(), keys.as_str()))
        .collect();
    assert_eq!(
        found,
        [("Find Action", keys.as_str()), ("Settings", keys.as_str())]
    );
    assert_eq!(rows[0].2, "Settings takes these keys where both work.");
    assert!(running.pages().contains(&"Keymap".to_owned()));
    let keymap = running.in_settings(|window| window.find_all_by_role(Role::Tab));
    let keymap = keymap
        .iter()
        .find(|page| page.label() == Some("Keymap"))
        .unwrap();
    assert_eq!(keymap.description(), Some("Keymap (2)"));
    running.search("find act");
    let rows = running.keymap_rows();
    assert_eq!(
        rows.iter()
            .map(|(title, ..)| title.as_str())
            .collect::<Vec<_>>(),
        ["Find Action"]
    );
}

/// UI-6, REL-1 (docs/decisions/0047): a value the system refuses to write stays as it was, in effect and in
/// the row, and the row says why and what to do.
#[gpui_kit::test]
fn ui6_rel1_a_value_that_cannot_be_written_stays_as_it_was_and_its_row_says_why(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx).with_acme();
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    let refusal = webcyclone_core::writes::refuse(&config, 1);
    running.open_settings();
    running.click_page("Acme Tools");
    running.edit(SIZE, "18");
    assert_eq!(running.setting(SIZE), Value::from(14), "not in effect");
    assert_eq!(running.row(SIZE).value(), Some("14"));
    assert_eq!(
        running.row_error(SIZE).as_deref(),
        Some(
            "Not written, the value stays as it was: Operation not permitted (os error 1). To fix it: \
             a program that protects this computer, or the system, did not answer in time or refused this running \
             WebCyclone: change the setting again in a minute; only if it is refused again and again, quit \
             WebCyclone, start it again and change the setting again; if that does not help either, ask the \
             administrators of this computer to allow WebCyclone."
        )
    );
    assert!(!profile.settings().exists());
    drop(refusal);
    running.edit(SIZE, "18");
    assert_eq!(running.row_error(SIZE), None);
    assert_eq!(running.setting(SIZE), Value::from(18));
}

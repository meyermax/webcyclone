//! The headless test kit of the window (docs/decisions/0155): one for every station. A test puts a project together
//! on a temporary directory with a temporary configuration of its own — never the person's —, builds the runtime of
//! the window with Rune's `App::headless_runtime` (no window, no screen, a virtual clock), drives it with clicks and
//! keys, waits for the core, which works on real threads, and compares what the window shows with golden texts.
//!
//! ```ignore
//! let project = TestProject::new().file("src/a.ts", "let a = 1;\n");
//! let mut rt = headless(State::opening(project.startup(), None), false);
//! wait_until(&mut rt, "the shell shows the project", |s| s.project.is_some());
//! golden(env!("CARGO_MANIFEST_DIR"), "r0-window", &tree_text(&rt));
//! ```
//!
//! Golden texts are files `tests/golden/<name>.txt` of the crate of the test; `WEBCYCLONE_BLESS=1` writes them instead
//! of comparing, and the diff is reviewed before the commit.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use tempfile::TempDir;
use webcyclone_core::{Fetch, Keys, Paths, SystemService, UserPath, testing::secrets_in_memory};

use crate::{
    menus::Line,
    project::{RegisterPlugins, RegisterPluginsWithViews, Startup},
    window::{self, State},
};

/// How long [`wait_until`] waits for the core before the test fails: the threads of the core are real.
pub const WAIT: Duration = Duration::from_secs(20);

/// Where the system has its programs.
const USER_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// A project on a temporary directory, with a temporary directory for the configuration and the data of the person.
/// Both go when it is dropped.
pub struct TestProject {
    project: TempDir,
    config: TempDir,
    register_plugins: RegisterPlugins,
    register_plugins_with_views: RegisterPluginsWithViews,
    /// What `editor.reveal-file` would show in the file manager.
    revealed: Arc<Mutex<Vec<PathBuf>>>,
    /// What would open in the applications of the system.
    opened: Arc<Mutex<Vec<PathBuf>>>,
    links: Arc<Mutex<Vec<String>>>,
    user_path: String,
}

impl Default for TestProject {
    fn default() -> Self {
        Self::new()
    }
}

impl TestProject {
    /// An empty project with the plugins of the core only.
    pub fn new() -> Self {
        Self {
            project: tempfile::Builder::new()
                .prefix("project-")
                .tempdir()
                .expect("a temporary project"),
            config: tempfile::Builder::new()
                .prefix("config-")
                .tempdir()
                .expect("a temporary configuration"),
            register_plugins: |_, _| Vec::new(),
            register_plugins_with_views: |_, _| (Vec::new(), Vec::new()),
            revealed: Arc::default(),
            opened: Arc::default(),
            links: Arc::default(),
            user_path: USER_PATH.into(),
        }
    }

    /// The files that the windows of the project showed in the file manager; the tests open none.
    pub fn revealed(&self) -> Vec<PathBuf> {
        let revealed = self.revealed.lock();
        revealed.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What the window opened in the applications of the system so far.
    pub fn opened_outside(&self) -> Vec<PathBuf> {
        let opened = self.opened.lock();
        opened.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The links that the plugins opened in the browser so far; the tests open none.
    pub fn links(&self) -> Vec<String> {
        let links = self.links.lock();
        links.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// With the plugins of a build: `webcyclone_app::register_builtin_plugins` in the tests of the application.
    pub fn with_plugins(
        mut self,
        plugins: RegisterPlugins,
        with_views: RegisterPluginsWithViews,
    ) -> Self {
        self.register_plugins = plugins;
        self.register_plugins_with_views = with_views;
        self
    }

    /// The `PATH` of the shell of the person, instead of the one of the system.
    pub fn with_user_path(mut self, path: String) -> Self {
        self.user_path = path;
        self
    }

    /// A file of the project with its text; the directories are made.
    pub fn file(self, path: &str, text: &str) -> Self {
        let file = self.project.path().join(path);
        fs::create_dir_all(file.parent().expect("a file in a directory"))
            .expect("the directory is made");
        fs::write(&file, text).expect("the file is written");
        self
    }

    /// The settings file of the person (`settings.toml` of the configuration).
    pub fn settings(self, toml: &str) -> Self {
        fs::write(self.paths().settings(), toml).expect("the settings are written");
        self
    }

    /// The root of the project.
    pub fn root(&self) -> &Path {
        self.project.path()
    }

    /// The files of the person: the temporary configuration, the data with it.
    pub fn paths(&self) -> Paths {
        Paths::new(self.config.path())
    }

    /// What the window opens the project with: no network, the secrets in memory, a `PATH` of the system only, the
    /// pool of the process.
    pub fn startup(&self) -> Startup {
        let (revealed, opened) = (self.revealed.clone(), self.opened.clone());
        let links = self.links.clone();
        let reveal = move |file: &Path| {
            let mut revealed = revealed.lock().unwrap_or_else(PoisonError::into_inner);
            revealed.push(file.to_owned());
            Ok(())
        };
        Startup {
            project: self.project.path().to_owned(),
            paths: Ok(self.paths()),
            register_plugins: self.register_plugins,
            register_plugins_with_views: self.register_plugins_with_views,
            fetch: Arc::new(NoNetwork),
            watch_the_disk: true,
            secrets: secrets_in_memory(),
            user_path: Some(UserPath::given(self.user_path.as_str())),
            runtime: None,
            reveal: Some(Arc::new(reveal)),
            open_file: Arc::new(move |file, _| {
                let mut opened = opened.lock().unwrap_or_else(PoisonError::into_inner);
                opened.push(file.to_owned());
            }),
            signal: Arc::new(|_| {}),
            system: Some(SystemService::with_opener(move |link| {
                let mut links = links.lock().unwrap_or_else(PoisonError::into_inner);
                links.push(link.to_owned());
                Ok(())
            })),
            shared: None,
        }
    }
}

/// A fetcher that never reaches the network.
struct NoNetwork;

impl Fetch for NoNetwork {
    fn fetch(&self, _url: &str, _file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        Err("the tests do not use the network".into())
    }

    fn refuses(&self, _url: &str) -> Option<String> {
        Some("the tests do not use the network".into())
    }
}

/// The runtime of the window over `state`, as a headless render builds it: its poll, its keys, its scenes; the size of
/// a new window at scale 2. `dark` is the appearance of the system, not the theme.
pub fn headless(state: State, dark: bool) -> Runtime<State> {
    let mut rt = window::app(state).headless_runtime(window::SIZE, Env::new(dark, 2.));
    rt.frame(0.);
    rt
}

/// `frames` frames of 1/60 s of the virtual clock.
pub fn settle(rt: &mut Runtime<State>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1. / 60.);
    }
}

/// Frames until `condition` holds of the state: the core works on its own threads in real time, so the test waits a
/// little between frames. Fails the test with `what` after [`WAIT`].
pub fn wait_until(rt: &mut Runtime<State>, what: &str, condition: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        rt.frame(1. / 60.);
        if condition(&rt.state) {
            return;
        }
        assert!(Instant::now() < deadline, "waited {WAIT:?} in vain: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Frames until the project of the window is open and the files of the person are read (`Project::configuration_read`):
/// until then every setting and every key is the default one, and a test that writes them would now and then run without.
pub fn until_open(rt: &mut Runtime<State>) {
    wait_until(
        rt,
        "the project is open and the files of the person are read",
        |s| {
            let project = s.project.as_ref();
            project.is_some_and(|project| project.configuration_read.is_closed())
        },
    );
}

/// Opens a file of the project as a person does, and waits for its tab in front and for the focus: a file that is in front
/// already gets it from the tool window a moment later, and till then the commands are about that window.
pub fn open_file(rt: &mut Runtime<State>, path: &str) {
    until_open(rt);
    let project = rt.state.project.as_ref().expect("a project");
    let arguments = vec![webcyclone_core::api::commands::Argument::new("path", path)];
    project
        .runner
        .execute_by_person("editor.open-file".into(), arguments)
        .unwrap_or_else(|error| panic!("{path}: {error}"));
    wait_until(rt, &format!("the tab of {path} is in front"), |s| {
        s.editor.front().is_some_and(|tab| tab.name == path)
            && crate::tool_windows::focused_context_keys(s).is_none()
    });
    settle(rt, 2);
}

/// Selects a range of bytes of the document in front, its end the caret, and lets the core hear of it.
pub fn select(rt: &mut Runtime<State>, range: std::ops::Range<usize>) {
    let id = rt.state.editor.front().expect("a tab in front").id;
    let editor = &mut rt.state.editor;
    let tab = editor.tab_mut(id).expect("the tab in front");
    tab.edit.set_selection(range.start, range.end);
    editor.touched();
    settle(rt, 2);
}

/// A press and a release in the middle of the element with the key, and a frame.
pub fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key:?}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

/// Before an item of an open menu is pressed: the pointer goes to the line of the submenu that has the item, when the menu
/// itself has not. `submenu_key` is the key of the line of a submenu, by its name (U8, docs/decisions/0189).
pub fn open_the_submenu_of(
    rt: &mut Runtime<State>,
    lines: &[Line],
    command: &str,
    submenu_key: impl Fn(&str) -> String,
) {
    let is_it = |line: &Line| matches!(line, Line::Item(item) if item.command == command);
    let submenu = lines.iter().find_map(|line| match line {
        Line::Submenu { name, lines, .. } if lines.iter().any(is_it) => Some(name),
        _ => None,
    });
    let Some(name) = submenu else {
        return;
    };
    let (x, y) = rt
        .find(&submenu_key(name))
        .expect("the line of the submenu");
    rt.pointer_move(x, y);
    settle(rt, 2);
}

/// The titles of a menu, `—` between the groups and `off` at what cannot be chosen; `Open In ▸ Finder, Terminal` is a
/// submenu.
pub fn shown_in_menu(lines: &[Line]) -> Vec<String> {
    let lines = lines.iter().map(|line| match line {
        Line::Separator => "—".to_owned(),
        Line::Item(item) if item.is_available => item.title.clone(),
        Line::Item(item) => format!("{} (off)", item.title),
        Line::Submenu { title, lines, .. } => {
            format!("{title} ▸ {}", shown_in_menu(lines).join(", "))
        }
    });
    lines.collect()
}

/// Every text that is painted once the pointer has rested on the element `key`: its tooltip is among them.
pub fn words_under_pointer(rt: &mut Runtime<State>, key: &str) -> Vec<String> {
    let [x, y, width, height] = element(rt, key).rect;
    // An element that was pressed has no tooltip until the pointer has left it for another place of the window.
    let aside = if x > 4. { x - 2. } else { x + width + 2. };
    rt.pointer_move(aside, y + height / 2.);
    rt.frame(1. / 60.);
    rt.pointer_move(x + width / 2., y + height / 2.);
    for _ in 0..120 {
        rt.frame(1. / 60.);
    }
    let painted = rt.frame_snapshot(1. / 60.).snapshot;
    let texts = painted.commands.iter().filter_map(|command| match command {
        rune::PaintCommand::Text(run) => Some(run.display.to_string()),
        _ => None,
    });
    texts.collect()
}

/// The end of the program, as when the person quits: the program behind the window ends and the project closes. Waits for
/// both, as the process does.
pub fn quit(s: &mut State) {
    crate::leaving::end(s);
    if let Some(ending) = s.ending.take() {
        futures_lite::future::block_on(ending);
    }
}

/// What a screen reader is given of the window, as a text that does not depend on the screen: the accessibility tree
/// of Rune without the bounds, the scroll offsets, the selections and the shortcuts (as rune-kit compares its own).
pub fn tree_text(rt: &Runtime<State>) -> String {
    let mut tree = rt.accessibility_json();
    strip(&mut tree);
    rune::rune_json::to_string_pretty(&tree).expect("the tree is JSON") + "\n"
}

fn strip(value: &mut rune::rune_json::Value) {
    if !value.is_object() {
        return;
    }
    for key in ["bounds", "scroll", "selection", "shortcut"] {
        value.remove(key);
    }
    if let Some(children) = value
        .get_mut("children")
        .and_then(|children| children.as_array_mut())
    {
        for child in children {
            strip(child);
        }
    }
}

/// Compares `actual` with the golden text `<crate>/tests/golden/<name>.txt`; with `WEBCYCLONE_BLESS=1` writes it
/// instead. `crate_dir` is `env!("CARGO_MANIFEST_DIR")` of the test.
pub fn golden(crate_dir: &str, name: &str, actual: &str) {
    let path = Path::new(crate_dir)
        .join("tests/golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("WEBCYCLONE_BLESS").is_some_and(|value| value != "0") {
        fs::create_dir_all(path.parent().expect("a directory"))
            .expect("the directory of the goldens");
        fs::write(&path, actual).expect("the golden is written");
        return;
    }
    let want = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "no golden {}: run the test with WEBCYCLONE_BLESS=1",
            path.display()
        )
    });
    if want != actual {
        let fresh = std::env::temp_dir().join(format!("webcyclone-golden-{name}.txt"));
        let _ = fs::write(&fresh, actual);
        let line = want.lines().zip(actual.lines()).position(|(a, b)| a != b);
        let line = line.unwrap_or_else(|| want.lines().count().min(actual.lines().count()));
        panic!(
            "the golden {name} differs at line {}\n  golden: {}\n  fresh:  {}\n  accept with WEBCYCLONE_BLESS=1 after a review of the diff",
            line + 1,
            path.display(),
            fresh.display(),
        );
    }
}

/// The id of the tool window of [`sample_plugin`], its title and the command that shows it.
pub const SAMPLE_WINDOW: &str = "sample.window";
pub const SAMPLE_TITLE: &str = "Sample";
pub const SAMPLE_TOGGLE: &str = "sample.toggle";

/// A built-in plugin of the tests: a tool window at the left, shown at the start, whose content is a native view
/// ([`sample_views`]), and the command that toggles it. Register it with [`TestProject::with_plugins`].
pub fn sample_plugin(host: webcyclone_core::api::Host) -> webcyclone_core::api::Plugin {
    use webcyclone_core::api::{
        Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    };

    struct Toggle(webcyclone_core::api::Host);

    impl CommandHandler for Toggle {
        fn run(
            &self,
            _command: String,
            _args: Vec<Argument>,
        ) -> webcyclone_core::api::BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move { self.0.tool_windows.toggle(SAMPLE_WINDOW.into()) })
        }
    }

    let manifest = Manifest {
        id: "sample".into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions: vec![
            Command {
                id: SAMPLE_TOGGLE.into(),
                title_key: "title".into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into(),
            ToolWindow {
                id: SAMPLE_WINDOW.into(),
                title_key: "title".into(),
                location: Dock::Left,
                icon: None,
                toggle_command: SAMPLE_TOGGLE.into(),
                content: ContentKind::Native(NativeContent { key_context: None }),
                open_at_start: true,
                actions: Vec::new(),
            }
            .into(),
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: format!("name = \"Sample\"\ntitle = \"{SAMPLE_TITLE}\""),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    Plugin {
        manifest,
        handlers: Handlers {
            command_handler: Some(Arc::new(Toggle(host))),
            ..Handlers::default()
        },
    }
}

/// Registers [`sample_plugin`]: a `RegisterPlugins` for [`TestProject::with_plugins`].
pub fn register_sample(
    registry: &webcyclone_core::Registry,
    host: &webcyclone_core::api::Host,
) -> Vec<webcyclone_core::api::errors::ApiError> {
    let registered = registry.register_created(
        "sample",
        || sample_plugin(registry.host_of(host, "sample")),
        webcyclone_core::TrustLevel::BuiltIn,
    );
    registered.err().into_iter().collect()
}

/// The native views of [`sample_plugin`]: one factory for its window, whose view says its title.
pub fn sample_views(
    _registry: &webcyclone_core::Registry,
    _host: &webcyclone_core::api::Host,
) -> (
    Vec<webcyclone_view_api::NativeViews>,
    Vec<webcyclone_core::api::errors::ApiError>,
) {
    struct Sample;

    impl webcyclone_view_api::NativeView for Sample {
        fn title(&self) -> String {
            SAMPLE_TITLE.into()
        }

        /// A word without a color of its own.
        fn view(&self, _look: &webcyclone_view_api::Look) -> rune::El {
            rune::text(SAMPLE_TITLE).key("sample-view")
        }
    }

    let mut views = webcyclone_view_api::NativeViews::new();
    views.add(SAMPLE_WINDOW, |_key: &str| {
        Box::new(Sample) as Box<dyn webcyclone_view_api::NativeView>
    });
    (vec![views], Vec::new())
}

/// The key event Rune gives for a keystroke as a keymap of the core writes it, on macOS.
pub fn key_event(keystroke: &webcyclone_core::Keystroke) -> KeyEvent {
    let modifiers = keystroke.modifiers;
    // A character that Shift types on a US layout comes with Shift held: `cmd-}` is Cmd+Shift+] on the keyboard.
    let shifted =
        keystroke.key.len() == 1 && "~!@#$%^&*()_+{}|:\"<>?".contains(keystroke.key.as_str());
    let mods = Mods {
        shift: modifiers.shift || shifted,
        cmd: modifiers.cmd,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        logo: modifiers.cmd,
    };
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "home" => Key::Home,
        "end" => Key::End,
        "space" => Key::Text(" ".into()),
        name if name.len() > 1 && name.starts_with('f') => {
            Key::Function(name[1..].parse().expect("a function key"))
        }
        character if modifiers.cmd => Key::Command(character.chars().next().unwrap()),
        character if modifiers.shift => Key::Text(character.to_uppercase()),
        character => Key::Text(character.into()),
    };
    KeyEvent { key, mods }
}

/// Presses keys as a keymap writes them, `ctrl-k ctrl-s`, a frame after each.
pub fn press_keys(rt: &mut Runtime<State>, keys: &str) {
    let keys = Keys::parse(keys).expect("keys");
    for keystroke in keys.keystrokes() {
        rt.key(key_event(keystroke));
        rt.frame(1. / 60.);
    }
}

/// Types text into what has the focus, a frame after each character.
pub fn type_text(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(character.to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1. / 60.);
    }
}

/// What a screen reader is given of the element with the key and what is in it, as [`tree_text`] writes it; `None`
/// without such an element in the accessibility tree.
pub fn element_text(rt: &Runtime<State>, key: &str) -> Option<String> {
    fn find(value: &rune::rune_json::Value, key: &str) -> Option<rune::rune_json::Value> {
        if value.get("key").and_then(|found| found.as_str()) == Some(key) {
            return Some(value.clone());
        }
        let children = value.get("children")?.as_array()?;
        children.iter().find_map(|child| find(child, key))
    }
    let mut found = find(&rt.accessibility_json(), key)?;
    strip(&mut found);
    Some(rune::rune_json::to_string_pretty(&found).expect("the tree is JSON"))
}

/// A project at `path` with the plugins of the core only and without files of the person: how the desk of the windows
/// (`crate::projects::desk`) opens a project before it gives it the ones of its test.
pub fn startup_without_person(path: std::path::PathBuf) -> Startup {
    Startup {
        project: path,
        // As a person without a home: nothing of theirs is read or written.
        paths: Err(webcyclone_core::ErrorCode::PathsNoConfigDirectory.error(
            "the test",
            "the test has no files of the person",
            "nothing",
            "nothing",
        )),
        register_plugins: |_, _| Vec::new(),
        register_plugins_with_views: |_, _| (Vec::new(), Vec::new()),
        fetch: Arc::new(NoNetwork),
        watch_the_disk: false,
        secrets: secrets_in_memory(),
        user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
        runtime: None,
        reveal: Some(Arc::new(|_: &Path| Ok(()))),
        open_file: Arc::new(|_, _| {}),
        signal: Arc::new(|_| {}),
        system: Some(SystemService::with_opener(|_| Ok(()))),
        shared: None,
    }
}

/// The station R1: the rectangle `[x, y, w, h]` an element is presented at, after its springs.
pub fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("no element keyed {key:?}"))
        .0
}

/// The station R1: what Rune knows of the element with the key: its fill, its border, whether it clips, its focus.
pub fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key:?}"))
}

/// The key of the control in the view of [`sample_views_with_focus`] that takes the focus.
pub const SAMPLE_FOCUS: &str = "sample-focus";

/// The native views of [`sample_plugin`] with a control that takes the focus, for the tests of where the focus goes
/// back (the station R4): register them with [`register_sample`] in [`TestProject::with_plugins`].
pub fn sample_views_with_focus(
    _registry: &webcyclone_core::Registry,
    _host: &webcyclone_core::api::Host,
) -> (
    Vec<webcyclone_view_api::NativeViews>,
    Vec<webcyclone_core::api::errors::ApiError>,
) {
    struct Focusable;

    impl webcyclone_view_api::NativeView for Focusable {
        fn title(&self) -> String {
            SAMPLE_TITLE.into()
        }

        fn view(&self, look: &webcyclone_view_api::Look) -> rune::El {
            rune::col().key("sample-view").child(
                rune::el()
                    .key(SAMPLE_FOCUS)
                    .role("button")
                    .label(SAMPLE_TITLE)
                    .focusable(true)
                    .w(40.)
                    .h(20.)
                    .fill(look.hover()),
            )
        }
    }

    let mut views = webcyclone_view_api::NativeViews::new();
    views.add(SAMPLE_WINDOW, |_key: &str| {
        Box::new(Focusable) as Box<dyn webcyclone_view_api::NativeView>
    });
    (vec![views], Vec::new())
}

/// The key of the element with the focus.
pub fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = seen.clone();
    rt.update(move |_, tx| *into.borrow_mut() = tx.focused().map(str::to_owned));
    seen.take()
}

//! The whole application in a headless window: the real built-in plugins, a project and a configuration
//! directory of the test.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

use crate::sample_vcs::SampleVcs;
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, Hsla, Keystroke, Modifiers, Pixels, Role,
    TestAppContext, Window,
    component::Theme as KitTheme,
    test::{ElementSnapshot, TestEventExt as _, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{
    Application, Opened, Startup, open_project, project_list, start, welcome_window,
};
use webcyclone_core::{
    ContextKeys, Keys, Paths, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Commands as _},
        errors::ApiError,
        keymap::KeyBinding,
        manifest::{Contribution, Manifest, StringResource},
        settings::{Setting, Settings as _},
        tool_windows::{Dock, ToolWindow},
        values::Value,
    },
};
use webcyclone_editor::{
    CLOSE_QUESTION_ID, EditorTab, QUIT_QUESTION_ID, QUIT_QUESTION_TITLE_ID, ShownChange, TabState,
};
use webcyclone_ui::{
    ACTION_SHORTCUT_ID, FIND_ACTION, FIND_ACTION_ID, MESSAGE_ID,
    commands::context_keys,
    navigation::{self, inspect::OpenPalette},
    search::inspect,
    settings_window::{self, SETTINGS_WINDOW_ID},
    tool_window_element_id,
};

pub const TOGGLE_TREE: &str = "project-tree.toggle";
pub const TREE: &str = "project-tree.project";
pub const TOGGLE_THEME: &str = "themes.toggle";
pub const FILE: &str = "src/main.ts";
/// The other file of the project.
pub const OTHER_FILE: &str = "src/other.ts";
/// The document beside [`FILE`] in the places with tabs ([`Place::start`]). Plain text, as [`THIRD_FILE`]:
/// a TypeScript document costs a highlighter (~30 ms) at every start of such a place, and the scenario
/// starts hundreds of them.
pub const NOTES_FILE: &str = "src/notes.txt";
/// The file in the split on the right.
pub const THIRD_FILE: &str = "src/third.txt";
/// The documents on both sides of [`FILE`] in its split, so that the next tab and the previous one are
/// others than [`NOTES_FILE`], where Forward goes.
pub const BEFORE_FILE: &str = "src/before.txt";
pub const AFTER_FILE: &str = "src/after.txt";
/// The document that was closed in every place: Reopen Closed Tab opens it.
pub const CLOSED_FILE: &str = "src/closed.txt";

/// The built-in plugins of this build. A test that cannot do without one of them is ignored in a build
/// without it, the others leave out a part (AR-1).
pub const HAS_TREE: bool = cfg!(feature = "builtin-project-tree");
pub const HAS_THEMES: bool = cfg!(feature = "builtin-themes");
pub const HAS_LSP: bool = cfg!(feature = "builtin-lsp");
pub const HAS_SEARCH: bool = cfg!(feature = "builtin-search");
pub const HAS_GIT: bool = cfg!(feature = "builtin-git");
pub const HAS_TERMINAL: bool = cfg!(feature = "builtin-terminal");
pub const HAS_NPM: bool = cfg!(feature = "builtin-npm");
pub const HAS_PLUGINS: bool = cfg!(feature = "builtin-plugins");
pub const HAS_AGENT: bool = cfg!(feature = "builtin-agent");

/// How many plugins have an action, at least: `ui`, `app`, `editor` and the built-in ones but `plugins` (the
/// window Plugins, docs/decisions/0081). The palette of Find Action has nine rows in sight, as many as these.
pub fn plugins_with_actions() -> usize {
    3 + usize::from(HAS_TREE)
        + usize::from(HAS_THEMES)
        + usize::from(HAS_LSP)
        + usize::from(HAS_GIT)
        + usize::from(HAS_TERMINAL)
        + usize::from(HAS_NPM)
}

/// The tool window of the terminal and the command that shows it (`builtin/terminal`).
pub const TERMINAL: &str = "terminal.window";
pub const TOGGLE_TERMINAL: &str = "terminal.toggle";

/// The tests of the application do not use the network.
pub struct NoNetwork;

impl webcyclone_core::Fetch for NoNetwork {
    fn fetch(&self, url: &str, _file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        Err(self.refuses(url).unwrap_or_default())
    }

    fn refuses(&self, url: &str) -> Option<String> {
        Some(format!(
            "the tests of the application do not download {url}"
        ))
    }
}

/// Where the user may be when they run an action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Window,
    ToolWindow,
    Editor,
    /// A tab of the difference of [`OTHER_FILE`] against HEAD, with the focus; [`FILE`] in the editor beside
    /// it (GIT-3, step 5 of stage 3).
    Diff,
    /// The focus in the terminal: its shell takes the keys without Cmd (docs/decisions/0055).
    Terminal,
    /// The focus in the window of scripts of package.json (docs/decisions/0060).
    Npm,
}

impl Place {
    /// The tree is the only tool window, so a build without it has no such place; without `git` there is no
    /// difference, without the terminal no terminal.
    pub fn all() -> impl Iterator<Item = Self> {
        let all = [
            Self::Window,
            Self::ToolWindow,
            Self::Editor,
            Self::Diff,
            Self::Terminal,
            Self::Npm,
        ];
        all.into_iter()
            .filter(|place| HAS_TREE || !matches!(place, Self::ToolWindow))
            .filter(|place| HAS_GIT || !matches!(place, Self::Diff))
            .filter(|place| HAS_TERMINAL || !matches!(place, Self::Terminal))
            .filter(|place| HAS_NPM && HAS_TERMINAL || !matches!(place, Self::Npm))
    }

    /// Starts an application and goes there. Where there are tabs, two documents have changes that are not
    /// saved, and the file of the one in front changed on the disk meanwhile: every action of the editor
    /// changes something then. A third one is in a split on the right: `[notes main*] | [third*]`, so
    /// that the actions of the splits do too. The user jumped to the other document and went back, so Back
    /// and Forward have somewhere to go. The documents do not save themselves, else leaving a tab would
    /// save it. The window itself has the focus only without tabs: the editor in front takes it.
    ///
    /// The document in front has [`PROGRAM`] and a state where every action of the editor changes
    /// something else (docs/decisions/0029): an edit to redo, a text on the clipboard, a search that was
    /// made and closed, folded regions and a selection that was extended once.
    ///
    /// In every place a document was closed, [`CLOSED_FILE`], and two tool windows are shown: the project
    /// tree on the left and Problems at the bottom, which had the focus last before the place, so that the
    /// actions of the tool windows that were not the last change something else than the ones of the
    /// tree. Where there are tabs, [`FILE`] is between [`BEFORE_FILE`] and [`AFTER_FILE`] in its split.
    ///
    /// The scenario starts a place for every check of every action: each step here costs as many times
    /// (`scenario.rs`), so the steps draw no frames of their own ([`Running::without_frames`]).
    /// What the project needs before the start for [`Place::go`] to get there: the place `Diff` a repository
    /// (Show Diff without one is a notification and no tab, docs/decisions/0061).
    pub fn prepare(self, profile: &Profile, cx: &TestAppContext) {
        #[cfg(feature = "builtin-git")]
        if self == Self::Diff {
            // Once for a profile that starts again and again: the objects of git are read-only.
            if !profile.project().join(".git").exists() {
                crate::diff::make_the_repository_of_the_place(profile);
            }
            // The plugin git reads the repository on threads of its own (docs/decisions/0053).
            cx.executor().allow_parking();
        }
        let _ = (profile, cx);
    }

    pub fn start(self, profile: &Rc<Profile>, cx: &TestAppContext) -> Running {
        std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
        std::fs::write(profile.project().join(FILE), PROGRAM).unwrap();
        for file in [BEFORE_FILE, AFTER_FILE, CLOSED_FILE] {
            std::fs::write(profile.project().join(file), "let x;\n").unwrap();
        }
        if self == Self::Npm {
            std::fs::write(profile.project().join(PACKAGE_JSON), SCRIPTS_BEFORE).unwrap();
        }
        self.prepare(profile, cx);
        let running = profile.start(cx);
        running.without_frames(|| {
            // Version control (GIT-1, GIT-6): the text in front differs from its base at the line of the caret
            // and below it, besides `// mine` above; the lines of the base have annotations.
            let vcs = SampleVcs::new();
            vcs.set_base(FILE, BASE_OF_PROGRAM);
            vcs.set_annotations(FILE, &[(0, 22, "Ann", 1_735_819_200)]);
            vcs.register(&running, true);
            running.open_file(CLOSED_FILE);
            let closed = vec![Argument::new("path", CLOSED_FILE)];
            running.execute(webcyclone_editor::CLOSE_TAB, closed);
            // The place of a difference has its own documents (`go`).
            if !matches!(self, Self::Window | Self::Diff) {
                running.open_file(NOTES_FILE);
                running.input_at_once("// other\n");
                running.open_file(BEFORE_FILE);
                running.open_file(FILE);
                // Two steps to undo, as when it is typed: the text and the new line.
                running.input_at_once("// mine");
                running.type_text("\n");
                running.write(FILE, "let b;\n");
                running.open_file(AFTER_FILE);
                running.open_file(THIRD_FILE);
                running.execute(webcyclone_ui::SPLIT_AND_MOVE_RIGHT, Vec::new());
                running.open_file(FILE);
                // Back goes to the start of the other document, Forward to its second line: not where the
                // split on the right is.
                running.open_place(NOTES_FILE, 0, 0);
                running.open_file(FILE);
                running.open_place(NOTES_FILE, 1, 0);
                running.execute(navigation::BACK, Vec::new());
                assert_eq!(
                    running.layout(),
                    "[src/notes.txt src/before.txt src/main.ts*! src/after.txt] | [src/third.txt*]"
                );
                running.prepare_the_editor();
            }
            // Shown with the focus, which goes back: to the window itself, where there is no editor.
            running.execute(webcyclone_editor::TOGGLE_PROBLEMS, Vec::new());
            running.execute(webcyclone_ui::FOCUS_EDITOR, Vec::new());
            // At the bottom, where Problems was.
            if self == Self::Terminal {
                running.prepare_the_terminal();
            }
            self.go(&running);
            if self == Self::ToolWindow {
                // `src`, below the root of the project, is selected: Expand Selected has what to expand (UI-13).
                running.press("down down");
            }
        });
        if self == Self::Npm {
            // With frames: the row is clicked.
            running.prepare_the_scripts();
        }
        running
    }

    pub fn go(self, running: &Running) {
        match self {
            Self::Window => {}
            Self::ToolWindow => running.focus_tool_window(TREE),
            Self::Editor => running.open_file(FILE),
            Self::Diff => {
                running.open_file(FILE);
                #[cfg(feature = "builtin-git")]
                crate::diff::show_the_difference(running, OTHER_FILE);
            }
            Self::Terminal => running.focus_tool_window(TERMINAL),
            Self::Npm => running.focus_tool_window(SCRIPTS),
        }
    }
}

/// The window of scripts of package.json and the command that shows it (`builtin/npm`).
pub const SCRIPTS: &str = "npm.scripts";
pub const TOGGLE_SCRIPTS: &str = "npm.toggle";
pub const PACKAGE_JSON: &str = "package.json";
/// The `package.json` of [`Place::Npm`], and what it has on the disk when the place is there.
const SCRIPTS_BEFORE: &str =
    r#"{"name": "shop", "scripts": {"build": "tsc -b", "test": "vitest"}}"#;
const SCRIPTS_AFTER: &str =
    r#"{"name": "shop", "scripts": {"build": "tsc -b", "test": "vitest", "lint": "eslint ."}}"#;

/// The text of [`FILE`] in the places with tabs: functions in a function, a statement before them, classes,
/// and a name three times.
pub const PROGRAM: &str = "\
function a() {
  let q = 1;
  function bee() {
    if (bee) {
      bee();
    }
  }
  if (q) {
    q++;
  }
}
class C {
  m() {
    return 1;
  }
}
class D {
  n() {
    return 2;
  }
}
let a;
";

/// The base of [`FILE`] in version control: [`PROGRAM`] with another name of `bee` and another last line.
pub const BASE_OF_PROGRAM: &str = "\
function a() {
  let q = 1;
  function b() {
    if (bee) {
      bee();
    }
  }
  if (q) {
    q++;
  }
}
class C {
  m() {
    return 1;
  }
}
class D {
  n() {
    return 2;
  }
}
let z;
";

/// The first lines of the regions [`Place::start`] folds, with `// mine` above [`PROGRAM`]: the function
/// `bee`, the `if` in it, and the class `D`.
const FOLDED: [usize; 3] = [3, 4, 17];

/// What the clipboard has in the places with tabs.
pub const CLIPBOARD: &str = "zz-clip";

/// The files of a user and of a project.
pub struct Profile {
    /// The same for the projects of one user ([`Profile::of_the_same_user`]).
    config: Rc<TempDir>,
    project: TempDir,
    /// The names of the files of the user that the application opened for editing.
    opened: Rc<RefCell<Vec<String>>>,
    /// What the application showed in the Finder (UI-23).
    revealed: Arc<Mutex<Vec<PathBuf>>>,
}

impl Profile {
    /// The project has one file, [`FILE`].
    pub fn new() -> Rc<Self> {
        Self::with_config(Rc::new(tempfile::tempdir().unwrap()))
    }

    /// Another project of the user of this one: the same files of the user (UI-8).
    pub fn of_the_same_user(&self) -> Rc<Self> {
        Self::with_config(self.config.clone())
    }

    fn with_config(config: Rc<TempDir>) -> Rc<Self> {
        let this = Self {
            config,
            project: tempfile::tempdir().unwrap(),
            opened: Rc::default(),
            revealed: Arc::default(),
        };
        let file = this.project().join(FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "let a;\n").unwrap();
        std::fs::write(this.project().join(OTHER_FILE), "let o;\n").unwrap();
        std::fs::write(this.project().join(NOTES_FILE), "let o;\n").unwrap();
        std::fs::write(this.project().join(THIRD_FILE), "let t;\n").unwrap();
        Rc::new(this)
    }

    pub fn project(&self) -> &Path {
        self.project.path()
    }

    /// The first row of the project tree: the name of the directory of the project (UI-13).
    pub fn root_row(&self) -> String {
        let name = self.project().file_name().unwrap();
        name.to_string_lossy().into_owned()
    }

    /// The folder of the global third-party plugins of the user (PL-20).
    pub fn plugins(&self) -> PathBuf {
        Paths::new(self.config.path()).plugins()
    }

    pub fn settings(&self) -> PathBuf {
        Paths::new(self.config.path()).settings()
    }

    pub fn keymap(&self) -> PathBuf {
        Paths::new(self.config.path()).keymap()
    }

    /// The list of recent projects of the user (UI-8).
    pub fn recent_file(&self) -> PathBuf {
        Paths::new(self.config.path())
            .data_dir()
            .join("recent-projects.toml")
    }

    pub fn startup(&self) -> Startup {
        let opened = self.opened.clone();
        let revealed = self.revealed.clone();
        let mut startup = Startup {
            paths: Ok(Paths::new(self.config.path())),
            fetch: Arc::new(NoNetwork),
            // What changes on the disk the tests say themselves.
            watch_the_disk: false,
            // The shells of the terminal are played: a real one is read by a thread of the system.
            register_plugins_with_views: crate::played_shells::views_with_played_shells,
            // The test platform cannot open a file with the system.
            open_file: Rc::new(move |path, _, _| {
                let name = path.file_name().unwrap_or_default();
                opened
                    .borrow_mut()
                    .push(name.to_string_lossy().into_owned());
            }),
            ..Startup::new(self.project().to_owned())
        };
        // The test platform shows nothing in the Finder: what it would show is kept (UI-23).
        startup.plugins.reveal = Some(Arc::new(move |path: &Path| {
            revealed.lock().unwrap().push(path.to_owned());
        }));
        startup
    }

    /// A text with the directory of the project, as the system writes it or as it was given, as `<project>`.
    pub fn without_root(&self, text: &str) -> String {
        let given = self.project().to_string_lossy().into_owned();
        let real = self.project().canonicalize().unwrap();
        let real = real.to_string_lossy().into_owned();
        text.replace(&real, "<project>")
            .replace(&given, "<project>")
    }

    /// What the application showed in the Finder, one after another.
    pub fn revealed(&self) -> Vec<PathBuf> {
        self.revealed.lock().unwrap().clone()
    }

    /// The names of the files of the user that were opened for editing, one after another.
    pub fn opened(&self) -> Vec<String> {
        self.opened.borrow().clone()
    }

    /// Starts an application of its own and lets it do all it has to do.
    pub fn start(self: &Rc<Self>, cx: &TestAppContext) -> Running {
        self.start_with(self.startup(), cx)
    }

    pub fn start_with(self: &Rc<Self>, startup: Startup, cx: &TestAppContext) -> Running {
        let running = self.start_and_look(startup, cx);
        running.settle();
        running
    }

    /// Right after the start: no task has run yet.
    pub fn start_and_look(self: &Rc<Self>, startup: Startup, cx: &TestAppContext) -> Running {
        let cx = cx.new_app();
        let quits = Rc::new(Cell::new(0));
        let counted = quits.clone();
        let file_at_quit = Rc::new(RefCell::new(None));
        let (seen, file) = (file_at_quit.clone(), self.project().join(FILE));
        let quit = move |_: &App| {
            counted.set(counted.get() + 1);
            *seen.borrow_mut() = std::fs::read_to_string(&file).ok();
        };
        let app = cx.update(|cx| start(startup, quit, cx));
        Running {
            app: app.expect("the application starts"),
            quits,
            file_at_quit,
            cx: RefCell::new(cx),
            profile: self.clone(),
            without_frames: Cell::new(false),
            owns_the_application: true,
        }
    }

    /// Opens this project as one more project of the application of `running`, the way the product does
    /// (`open_project`), and lets it do all it has to do (UI-8). Quitting is counted by `running`.
    pub fn open_in(self: &Rc<Self>, running: &Running) -> Running {
        self.open_with_in(self.startup(), running)
    }

    pub fn open_with_in(self: &Rc<Self>, startup: Startup, running: &Running) -> Running {
        let app = match open(startup, running) {
            Opened::New(app) => app,
            Opened::AlreadyOpen(_) => panic!("the project was open already"),
        };
        let other = Running {
            app,
            quits: running.quits.clone(),
            file_at_quit: running.file_at_quit.clone(),
            cx: RefCell::new(running.cx.borrow().clone()),
            profile: self.clone(),
            without_frames: Cell::new(false),
            owns_the_application: false,
        };
        other.settle();
        other
    }
}

impl Profile {
    /// The project of this profile that the application opened itself — by a command, from Recent Projects,
    /// by the system (UI-8) — as one more project of the application of `running`.
    pub fn opened_by_the_application(
        self: &Rc<Self>,
        app: Application,
        running: &Running,
    ) -> Running {
        let other = Running {
            app,
            quits: running.quits.clone(),
            file_at_quit: running.file_at_quit.clone(),
            cx: RefCell::new(running.cx.borrow().clone()),
            profile: self.clone(),
            without_frames: Cell::new(false),
            owns_the_application: false,
        };
        other.settle();
        other
    }
}

impl Profile {
    /// The application started by the system with nothing to open — the window without a project (UI-8) —, `between`
    /// done after its start has run, then this project opened in it the way the product opens one.
    pub fn start_empty_then_open(
        self: &Rc<Self>,
        cx: &TestAppContext,
        between: impl FnOnce(),
    ) -> Running {
        let cx = cx.new_app();
        let startup = self.startup();
        let paths = startup.paths.clone();
        let this = self.clone();
        let opening = move |project: PathBuf| Startup {
            project,
            ..this.startup()
        };
        cx.update(|cx| webcyclone_app::start_without_project(paths, opening, |_| {}, cx));
        cx.run_until_parked();
        between();
        let task = cx.update(|cx| open_project(startup, cx));
        let opened = Rc::new(RefCell::new(None));
        let put = opened.clone();
        cx.update(|cx| {
            cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
                .detach();
        });
        cx.run_until_parked();
        let opened = opened
            .borrow_mut()
            .take()
            .expect("opened in the background");
        let app = match opened.expect("the project opens") {
            Opened::New(app) => app,
            Opened::AlreadyOpen(_) => panic!("the project was open already"),
        };
        let running = Running {
            app,
            quits: Rc::default(),
            file_at_quit: Rc::default(),
            cx: RefCell::new(cx),
            profile: self.clone(),
            without_frames: Cell::new(false),
            owns_the_application: true,
        };
        running.settle();
        running
    }
}

/// Opens a project in the application of `running` with `open_project` and waits for it.
pub fn open(startup: Startup, running: &Running) -> Opened {
    let cx = running.cx.borrow().clone();
    let opened = Rc::new(RefCell::new(None));
    let task = cx.update(|cx| open_project(startup, cx));
    let put = opened.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
            .detach();
    });
    cx.run_until_parked();
    let opened = opened
        .borrow_mut()
        .take()
        .expect("opened in the background");
    opened.expect("the project opens")
}

pub struct Running {
    pub app: Application,
    /// How many times the application was asked to quit.
    pub quits: Rc<Cell<usize>>,
    /// What [`FILE`] had on the disk when the application was asked to quit the last time.
    pub file_at_quit: Rc<RefCell<Option<String>>>,
    pub cx: RefCell<TestAppContext>,
    /// The files are there as long as the application works with them.
    profile: Rc<Profile>,
    /// Inside [`Running::without_frames`].
    without_frames: Cell<bool>,
    /// The first project of the application quits it when the test is done with it; another one does not.
    owns_the_application: bool,
}

impl Running {
    /// The clock of the test moves second by second: each pause of the tries of a write the system refused starts when
    /// the one before ended, as with the real clock (docs/decisions/0114).
    pub fn wait_seconds(&self, time: std::time::Duration) {
        for _ in 0..time.as_secs() {
            let cx = self.cx.borrow();
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        }
        self.settle();
    }

    /// Runs everything that can run and draws a frame.
    pub fn settle(&self) {
        if self.without_frames.get() {
            self.cx.borrow().run_until_parked();
            #[cfg(feature = "builtin-git")]
            crate::diff::wait_for_the_differences(self);
            return;
        }
        for _ in 0..2 {
            self.cx.borrow().run_until_parked();
            // Close Project closes it (UI-8).
            if !self.window_is_open() {
                return;
            }
            #[cfg(feature = "builtin-git")]
            crate::diff::wait_for_the_differences(self);
            self.update(|window, cx| window.render_frame(cx));
        }
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.app.window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    /// Presses keystrokes one after another.
    pub fn press(&self, keys: &str) {
        for key in keys.split(' ') {
            self.update(|window, cx| window.press(key, cx));
        }
        self.settle();
    }

    /// A modifier written twice (`shift shift`) is pressed and released twice, as the user does it.
    pub fn press_keys(&self, keys: &Keys) {
        match keys.doubled_modifier() {
            Some(modifier) => self.tap_twice(modifier),
            None => self.press(&keys.to_string()),
        }
    }

    /// A double tap of a modifier (docs/decisions/0026).
    pub fn tap_twice(&self, modifier: &str) {
        let pressed = Modifiers {
            shift: modifier == "shift",
            control: modifier == "ctrl",
            alt: modifier == "alt",
            platform: modifier == "cmd",
            function: false,
        };
        for _ in 0..2 {
            for modifiers in [pressed, Modifiers::default()] {
                self.update(|window, cx| window.change_modifiers(modifiers, cx));
                self.settle();
                let executor = self.cx.borrow().executor();
                executor.advance_clock(std::time::Duration::from_millis(50));
                self.settle();
            }
        }
    }

    /// Presses the strongest shortcut of a command.
    pub fn press_shortcut(&self, command: &str) {
        self.press_keys(&self.shortcut(command));
    }

    pub fn shortcut(&self, command: &str) -> Keys {
        let keymap = self.app.keymap.keymap();
        let keys = keymap.shortcuts(command).first();
        keys.unwrap_or_else(|| panic!("{command} has no shortcut"))
            .clone()
    }

    pub fn type_text(&self, text: &str) {
        if !self.without_frames.get() {
            self.update(|window, cx| window.input(text, cx));
        } else {
            // As `input` does it, without a frame after every key.
            self.update(|window, cx| {
                window.render_frame(cx);
                for character in text.chars() {
                    let text = character.to_string();
                    let key = Keystroke::parse_with_os(&text, cx.platform_info().os);
                    let mut key = key.expect("a character is a keystroke");
                    key.key_char = Some(text);
                    window.dispatch_keystroke(key, cx);
                }
            });
        }
        self.settle();
    }

    /// Puts a text into the focus as one input, as an input method or a paste does: one change and one frame,
    /// where [`Running::type_text`] makes a change and a frame for every key.
    pub fn input_at_once(&self, text: &str) {
        self.update(|window, cx| {
            // The focus takes the input with the handler of the last frame.
            window.render_frame(cx);
            let first = text.chars().next().expect("a text").to_string();
            let key = Keystroke::parse_with_os(&first, cx.platform_info().os);
            let mut key = key.expect("a character is a keystroke");
            key.key_char = Some(text.to_owned());
            window.dispatch_keystroke(key, cx);
        });
        self.settle();
    }

    /// Does the steps without the frames that only a test draws: [`Running::settle`] runs the tasks and
    /// draws nothing, [`Running::type_text`] draws nothing between the keys; one settles at the end. A window
    /// that changed is drawn anyway when a task ends (the test platform of GPUI does that), so the state is
    /// the same, the frames are a half fewer (docs/plans/stage-2/report-step-4-scenario-speed.md).
    pub fn without_frames<R>(&self, steps: impl FnOnce() -> R) -> R {
        let was = self.without_frames.replace(true);
        let result = steps();
        self.without_frames.set(was);
        self.settle();
        result
    }

    /// Runs a command as a plugin does.
    pub fn execute(&self, command: &str, args: Vec<Argument>) {
        self.app.runner.execute(command.into(), args).unwrap();
        self.settle();
    }

    pub fn open_file(&self, path: &str) {
        self.execute("editor.open-file", vec![Argument::new("path", path)]);
    }

    /// Opens a file with the caret at a place, as a search does.
    pub fn open_place(&self, path: &str, line: i64, character: i64) {
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("line", line),
            Argument::new("character", character),
        ];
        self.execute("editor.open-file", arguments);
    }

    /// The document where the user is, and the offset of its caret.
    pub fn place(&self) -> Option<(String, usize)> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let document = self.app.tabs.read(cx).active_document()?;
            let document = document.read(cx);
            let caret = document.editor().read(cx).cursor();
            Some((document.name().to_owned(), caret))
        })
    }

    /// The palette of navigation that is open: Recent Files or File Structure.
    pub fn navigation_palette(&self) -> Option<OpenPalette> {
        let cx = self.cx.borrow();
        cx.read(|cx| navigation::inspect::palette(&self.app.main_window, cx))
    }

    /// Where the focus is.
    pub fn context(&self) -> ContextKeys {
        self.update(|window, _| context_keys(window))
    }

    /// Writes a file of the project, as another program does, and lets the watcher see it.
    pub fn write(&self, path: &str, text: &str) {
        let file = self.profile.project().join(path);
        std::fs::write(&file, text).unwrap();
        self.app.watcher.saw(&file, false);
        self.settle();
    }

    pub fn focus_tool_window(&self, id: &str) {
        self.update(|window, cx| {
            let panel = self.app.main_window.read(cx).tool_window(id, cx);
            let focus = panel.expect(id).read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        self.settle();
    }

    /// The labels of the rows of a tool window that is shown.
    pub fn rows(&self, id: &str) -> Option<Vec<String>> {
        let rows = self.row_elements(id)?;
        let labels = rows.iter().map(|row| row.label().unwrap().to_owned());
        Some(labels.collect())
    }

    /// The labels of the rows of a tool window that is shown, with what a reader of the screen hears after
    /// them: the state of the file in version control (GIT-1).
    pub fn row_descriptions(&self, id: &str) -> Option<Vec<(String, Option<String>)>> {
        let rows = self.row_elements(id)?.into_iter();
        let rows = rows.map(|row| {
            let label = row.label().unwrap().to_owned();
            (label, row.description().map(str::to_owned))
        });
        Some(rows.collect())
    }

    fn row_elements(&self, id: &str) -> Option<Vec<ElementSnapshot>> {
        let id = tool_window_element_id(id);
        self.update(|window, _| {
            window
                .try_find(id.clone())
                .filter(|panel| panel.visible())?;
            Some(window.within(id).find_all_by_role(Role::TreeItem))
        })
    }

    /// The selected row of a tool window that is shown, if it is drawn and in sight.
    pub fn selected_row(&self, id: &str) -> Option<String> {
        let rows = self.row_elements(id)?;
        let row = rows.iter().find(|row| row.selected() == Some(true))?;
        row.visible().then(|| row.label().unwrap().to_owned())
    }

    pub fn click_row(&self, window_id: &str, label: &str, clicks: usize) {
        let rows = self.row_elements(window_id);
        let rows = rows.expect("the window is shown");
        let row = rows.into_iter().find(|row| row.label() == Some(label));
        let row = row.expect(label).bounds().center();
        self.update(|window, cx| {
            let at = row
                - window
                    .find(tool_window_element_id(window_id))
                    .bounds()
                    .origin;
            let options = gpui_kit::test::ClickOptions::new();
            let options = options.with_offset(at).with_count(clicks);
            window.click_with_options(tool_window_element_id(window_id), options, cx);
        });
        self.settle();
    }

    /// The terminal of [`Place::Terminal`]: shown with three tabs, the second one in front with output above its
    /// prompt and a selection on its screen, a text on the clipboard. So every command of the terminal changes
    /// something of its own: a new tab, one less, the third one, the first one, the clipboard, the screen, the
    /// output that Clear takes.
    fn prepare_the_terminal(&self) {
        self.execute(TOGGLE_TERMINAL, Vec::new());
        self.execute("terminal.new-tab", Vec::new());
        crate::played_shells::played().say("make\r\nok\r\n$ ");
        for command in ["terminal.new-tab", "terminal.previous-tab"] {
            self.execute(command, Vec::new());
        }
        #[cfg(feature = "builtin-terminal")]
        self.with_terminal(|terminal, cx| terminal.select_cells((0, 0), (0, 0), cx));
        self.update(|_, cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CLIPBOARD.into()))
        });
        self.settle();
    }

    /// The window of scripts of [`Place::Npm`]: the script `build` selected and running in a tab of the terminal,
    /// started while the project was trusted, which it is not any more; its `package.json` changed on the disk
    /// without an event. So Run says that it does not run here (SEC-2), Stop ends it, Reload Scripts finds a
    /// script more, the window hides, and Trust Project asks.
    fn prepare_the_scripts(&self) {
        self.app.trust.set(true);
        self.execute(TOGGLE_SCRIPTS, Vec::new());
        self.focus_tool_window(SCRIPTS);
        self.click_row(SCRIPTS, "build", 1);
        self.press("enter");
        self.app.trust.set(false);
        let file = self.profile.project().join(PACKAGE_JSON);
        std::fs::write(file, SCRIPTS_AFTER).unwrap();
        self.focus_tool_window(SCRIPTS);
    }

    /// The view of the window of the terminal, once it was shown.
    #[cfg(feature = "builtin-terminal")]
    pub fn terminal_view(
        &self,
    ) -> Option<Entity<webcyclone_builtin_terminal::views::TerminalWindow>> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let panel = self.app.main_window.read(cx).tool_window(TERMINAL, cx)?;
            let view = panel.read(cx).native_view()?.view().clone();
            view.downcast().ok()
        })
    }

    /// Does something with the view of the terminal, as the user does it in it.
    #[cfg(feature = "builtin-terminal")]
    pub fn with_terminal<R>(
        &self,
        act: impl FnOnce(
            &mut webcyclone_builtin_terminal::views::TerminalWindow,
            &mut gpui_kit::Context<webcyclone_builtin_terminal::views::TerminalWindow>,
        ) -> R,
    ) -> R {
        let view = self.terminal_view().expect("the terminal is shown");
        let result = self.cx.borrow_mut().update(|cx| view.update(cx, act));
        self.settle();
        result
    }

    /// The tabs of the terminal and the screen of the one in front, while its window is shown.
    #[cfg(feature = "builtin-terminal")]
    pub fn terminal(&self) -> Option<String> {
        let id = tool_window_element_id(TERMINAL);
        let shown =
            self.update(|window, _| window.try_find(id).is_some_and(|panel| panel.visible()));
        let view = self.terminal_view().filter(|_| shown)?;
        let cx = self.cx.borrow();
        Some(cx.read(|cx| view.read(cx).describe()))
    }

    #[cfg(not(feature = "builtin-terminal"))]
    pub fn terminal(&self) -> Option<String> {
        None
    }

    /// The state of the editor in front that [`Place::start`] makes, by what a user does.
    fn prepare_the_editor(&self) {
        // An edit that redo makes again.
        self.execute("editor.duplicate-line", Vec::new());
        self.execute("editor.undo", Vec::new());
        self.update(|_, cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CLIPBOARD.into()));
        });
        // A search for `bee` with the replacement `zz`, closed.
        let bee = PROGRAM.find("bee").unwrap() + "// mine\n".len();
        self.select(bee..bee + 3);
        self.execute("editor.replace", Vec::new());
        self.update(|window, cx| window.click(webcyclone_editor::REPLACE_FIELD_ID, cx));
        self.settle();
        self.input_at_once("zz");
        self.press("escape");
        // The caret in `bee`, and the selection extended to the name.
        self.select(bee + 1..bee + 1);
        self.execute("editor.extend-selection", Vec::new());
        let editor = self.tab(FILE).unwrap();
        let editor = self.update(|_, cx| editor.read(cx).editor().clone());
        self.update(|_, cx| {
            editor.update(cx, |editor, cx| {
                for line in FOLDED {
                    assert!(editor.set_folded(line, true, cx), "line {line} folds");
                }
            })
        });
        self.settle();
    }

    /// Selects a range of the editor of [`FILE`].
    pub fn select(&self, range: std::ops::Range<usize>) {
        let tab = self.tab(FILE).unwrap();
        self.update(|_, cx| {
            let editor = tab.read(cx).editor().clone();
            editor.update(cx, |editor, cx| editor.set_selected_range(range, cx));
        });
        self.settle();
    }

    /// What the editor of the tab in front looks like.
    pub fn editor_state(&self) -> Option<TabState> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let document = self.app.tabs.read(cx).active_document()?;
            let name = document.read(cx).name().to_owned();
            let tab = self.app.tabs.read(cx).tab(&name)?;
            Some(tab.read(cx).state(cx))
        })
    }

    pub fn clipboard(&self) -> Option<String> {
        self.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    pub fn project(&self) -> &Path {
        self.profile.project()
    }

    /// The question whether to save a document that is closed, if it is open.
    /// The title of the field that asks for a text (`dialogs.ask-text`), while it is open.
    pub fn text_prompt_title(&self) -> Option<String> {
        self.update(|_, cx| {
            let prompt = self.app.main_window.read(cx).text_prompt()?;
            let prompt = prompt.read(cx);
            prompt.is_open().then(|| prompt.title().to_owned())
        })
    }

    pub fn dialog(&self) -> Option<String> {
        self.update(|window, _| {
            // Or the question of Delete… of the window Project (UI-23).
            let question = window
                .try_find(CLOSE_QUESTION_ID)
                .or_else(|| window.try_find(webcyclone_editor::DELETE_QUESTION_ID))?;
            Some(question.label().unwrap_or_default().to_owned())
        })
    }

    /// The question whether the project is trusted, if it is open.
    pub fn trust_question(&self) -> Option<String> {
        self.update(|window, _| {
            let question = window.try_find(webcyclone_app::TRUST_QUESTION_ID)?;
            Some(question.label().unwrap_or_default().to_owned())
        })
    }

    /// The question before quitting, if it is open: the documents it names, one on a line.
    pub fn quit_question(&self) -> Option<String> {
        self.update(|window, _| {
            let question = window.try_find(QUIT_QUESTION_ID)?;
            Some(question.label().unwrap_or_default().to_owned())
        })
    }

    /// The title of the question before quitting or closing the project, if it is open.
    pub fn quit_title(&self) -> Option<String> {
        self.update(|window, _| {
            let title = window.try_find(QUIT_QUESTION_TITLE_ID)?;
            Some(title.label().unwrap_or_default().to_owned())
        })
    }

    /// Whether the window of the project is still there.
    pub fn window_is_open(&self) -> bool {
        let mut cx = self.cx.borrow_mut();
        gpui_kit::AppContext::update_window(&mut *cx, self.app.window, |_, _, _| ()).is_ok()
    }

    /// Whether the window without a project is there (UI-8).
    pub fn welcome_is_open(&self) -> bool {
        self.cx.borrow().update(|cx| welcome_window(cx).is_some())
    }

    /// Whether the system was asked for a directory and has not answered (Open Project…).
    pub fn picks_a_directory(&self) -> bool {
        self.cx.borrow().did_prompt_for_paths()
    }

    /// The rows of the list of projects over the window of the project (UI-9), if it is open there; the
    /// directory of the project of the test is `<project>`, wherever it is.
    pub fn recent_projects(&self) -> Option<Vec<String>> {
        let rows = {
            let cx = self.cx.borrow();
            let here = self.app.window.window_id();
            cx.read(|cx| Some(project_list(here, cx)?.read(cx).rows()))?
        };
        let real = self.project().canonicalize().unwrap();
        let name = real.file_name().unwrap().to_string_lossy().into_owned();
        let path = real.to_string_lossy().into_owned();
        let rows = rows.into_iter().map(|row| {
            let row = row.replace(&path, "<path>");
            row.replace(&name, "<project>")
        });
        Some(rows.collect())
    }

    /// The splits and the tabs, see `EditorLayout::shape`.
    pub fn layout(&self) -> String {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let area = self.app.main_window.read(cx).editor_area().read(cx);
            area.shape(cx)
        })
    }

    /// The places around the editors: whether each one is open and how big it is.
    pub fn places(&self) -> Vec<(bool, Option<Pixels>)> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let main_window = self.app.main_window.read(cx);
            let places = [Dock::Left, Dock::Right, Dock::Bottom].into_iter();
            let places = places.map(|location| {
                let size = main_window.place_size(location, cx);
                (main_window.is_place_open(location, cx), size)
            });
            places.collect()
        })
    }

    pub fn tab(&self, path: &str) -> Option<Entity<EditorTab>> {
        let cx = self.cx.borrow();
        cx.read(|cx| self.app.tabs.read(cx).tab(path).cloned())
    }

    /// What the user is told in the window; nothing when it is closed.
    pub fn messages(&self) -> Vec<String> {
        if !self.window_is_open() {
            return Vec::new();
        }
        let messages = self.update(|window, _| window.find_all(MESSAGE_ID));
        let texts = messages.iter().map(|message| message.label().unwrap());
        texts.map(str::to_owned).collect()
    }

    /// The only message there is.
    pub fn the_message(&self) -> String {
        let mut messages = self.messages();
        assert_eq!(messages.len(), 1, "{messages:?}");
        messages.remove(0)
    }

    pub fn theme(&self) -> KitTheme {
        self.cx.borrow().read(|cx| KitTheme::global(cx).clone())
    }

    pub fn setting(&self, key: &str) -> Value {
        self.app.settings.get(key.into()).unwrap()
    }

    pub fn read_files_again(&self) {
        self.app.settings.reload().detach();
        self.app.keymap.reload().detach();
        self.settle();
    }

    // The palette.

    /// The page that the settings window shows, if it is open.
    pub fn settings_page(&self) -> Option<String> {
        self.update(|window, cx| {
            let view = settings_window::settings_view(window, cx)?;
            window.try_find(SETTINGS_WINDOW_ID)?;
            Some(format!("{:?}", view.read(cx).page()))
        })
    }

    /// The names of the files of the user that were opened for editing.
    pub fn opened(&self) -> Vec<String> {
        self.profile.opened()
    }

    pub fn is_palette_open(&self) -> bool {
        self.update(|window, _| window.try_find(FIND_ACTION_ID).is_some())
    }

    pub fn open_palette(&self) {
        // In the terminal the keys without Cmd are its shell's (docs/decisions/0055): a shortcut with Cmd, or
        // the command itself where there is none.
        let in_terminal = self.context().contains("terminal");
        let keys = {
            let keymap = self.app.keymap.keymap();
            let shortcuts = keymap.shortcuts(FIND_ACTION).iter();
            let mut shortcuts = shortcuts.filter(|keys| {
                !in_terminal
                    || keys
                        .keystrokes()
                        .first()
                        .is_some_and(|key| key.modifiers.cmd)
            });
            shortcuts.next().cloned()
        };
        match keys {
            Some(keys) => self.press_keys(&keys),
            None => self.execute(FIND_ACTION, Vec::new()),
        }
        assert!(self.is_palette_open(), "the palette opens");
    }

    fn palette_rows(&self) -> Vec<ElementSnapshot> {
        self.update(|window, _| {
            if window.try_find(FIND_ACTION_ID).is_none() {
                return Vec::new();
            }
            let palette = window.within(FIND_ACTION_ID);
            let mut rows = palette.find_all_by_role(Role::ListBoxOption);
            rows.retain(ElementSnapshot::visible);
            rows
        })
    }

    /// The titles in the palette.
    pub fn found(&self) -> Vec<String> {
        let rows = self.palette_rows();
        let titles = rows.iter().map(|row| row.label().unwrap().to_owned());
        titles.collect()
    }

    /// The titles in the palette from its first row, as a user sees them after scrolling the list up. The
    /// list keeps where it was scrolled to when the query changes: when it opened, it scrolled to the first
    /// action that can run, and a best match that cannot run may be above the rows in sight then.
    pub fn found_from_the_top(&self) -> Vec<String> {
        let at = self.update(|window, _| window.find(FIND_ACTION_ID).bounds().center());
        self.update(|window, cx| {
            let up = gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    gpui_kit::px(0.),
                    gpui_kit::px(100_000.),
                )),
                modifiers: gpui_kit::Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
            };
            window.dispatch_event(gpui_kit::InputEvent::to_platform_input(up), cx);
        });
        self.settle();
        self.found()
    }

    pub fn highlighted(&self) -> Option<String> {
        let rows = self.palette_rows();
        let row = rows.iter().find(|row| row.selected() == Some(true))?;
        Some(row.label().unwrap().to_owned())
    }

    /// The shortcut next to an action in the palette.
    pub fn shown_shortcut(&self, title: &str) -> Option<String> {
        let rows = self.palette_rows();
        let row = rows.iter().find(|row| row.label() == Some(title));
        let row = row.unwrap_or_else(|| panic!("`{title}` is not in the palette"));
        let row = row.bounds();
        let shortcuts = self.update(|window, _| {
            let palette = window.within(FIND_ACTION_ID);
            palette.find_all(ACTION_SHORTCUT_ID)
        });
        let mut shortcuts = shortcuts.iter().filter(|shortcut| {
            let center = shortcut.bounds().center();
            shortcut.visible() && row.contains(&center)
        });
        Some(shortcuts.next()?.label().unwrap().to_owned())
    }

    pub fn click_in_palette(&self, title: &str) {
        let rows = self.palette_rows();
        let row = rows.iter().find(|row| row.label() == Some(title));
        let at = row.expect(title).bounds().center();
        self.update(|window, cx| {
            let origin = window.find(FIND_ACTION_ID).bounds().origin;
            window.click_at(FIND_ACTION_ID, at - origin, cx);
        });
        self.settle();
    }

    /// Opens the palette, finds an action and runs it.
    pub fn run_from_palette(&self, query: &str) {
        self.open_palette();
        self.type_text(query);
        self.press("enter");
    }

    /// The palette of search that is open.
    pub fn search_palette(&self) -> Option<String> {
        let cx = self.cx.borrow();
        let main_window = &self.app.main_window;
        cx.read(|cx| {
            if let Some(tab) = inspect::search_everywhere_tab(main_window, cx) {
                return Some(format!("Search Everywhere: {}", tab.title()));
            }
            // With the directory of its scope: Find in Directory… of the window Project gives it (UI-23).
            inspect::find_in_files_options(main_window, cx).map(|options| match options.directory {
                Some(directory) => format!("Find in Files: {directory}"),
                None => "Find in Files".into(),
            })
        })
    }

    /// All that a user can see of the application. Without the window of the project, what is there instead.
    pub fn state(&self) -> State {
        if !self.window_is_open() {
            return State {
                window: false,
                welcome: self.welcome_is_open(),
                picks_a_directory: self.picks_a_directory(),
                quits: self.quits.get(),
                files: [FILE, OTHER_FILE, NOTES_FILE]
                    .map(|path| std::fs::read_to_string(self.profile.project().join(path)).ok())
                    .to_vec(),
                opened: self.opened(),
                ..State::default()
            };
        }
        let windows = self.app.registry.all::<ToolWindow>();
        let windows = windows.iter().map(|window| window.value.id.clone());
        let settings = self.app.registry.all::<Setting>();
        let settings = settings.iter().map(|setting| setting.value.key.clone());
        let theme = self.theme();
        // Not inside the record: its temporaries live until its end, and others borrow the context too.
        let asks = self.trust_question().is_some() || self.cx.borrow().has_pending_prompt();
        let tools = self.tools();
        State {
            window: true,
            welcome: self.welcome_is_open(),
            picks_a_directory: self.picks_a_directory(),
            recent_projects: self.recent_projects(),
            quit_title: self.quit_title(),
            context: self.context(),
            palette: self.is_palette_open().then(|| self.found()),
            search: self.search_palette(),
            tool_windows: windows.filter(|id| self.rows(id).is_some()).collect(),
            tree: self.row_descriptions(TREE).map(|rows| {
                // The root is the temporary directory of the profile, another one in each run.
                let root = self.profile.root_row();
                let same = |row: String| {
                    if row == root {
                        "<root>".to_owned()
                    } else {
                        row
                    }
                };
                // With what a reader hears after a row: the row Cut took says so (UI-23).
                let rows = rows
                    .into_iter()
                    .map(|(row, description)| match description {
                        Some(description) => format!("{} ({description})", same(row)),
                        None => same(row),
                    });
                (rows.collect(), self.selected_row(TREE).map(same))
            }),
            tabs: {
                let cx = self.cx.borrow();
                cx.read(|cx| self.app.main_window.read(cx).tab_count(cx))
            },
            colors: [theme.background, theme.foreground],
            settings: settings
                .map(|key| (key.clone(), self.setting(&key)))
                .collect(),
            messages: self.messages(),
            quits: self.quits.get(),
            asks,
            trusted: self.app.trust.is_trusted(),
            status_bar: {
                let items = self.app.services.status_items.items("en").into_iter();
                items.map(|item| item.text).collect()
            },
            notifications: {
                // Sorted: which of two plugins told its notification first depends on the load of the machine
                // (`lsp.missing` and `git.missing` came in the other order once at a load of 60), and the order
                // is nothing an action changes.
                let shown = self.app.services.notifications.shown("en").into_iter();
                let mut shown: Vec<String> = shown.map(|shown| shown.id).collect();
                shown.sort();
                shown
            },
            documents: self.documents(),
            files: [FILE, OTHER_FILE, NOTES_FILE]
                .map(|path| std::fs::read_to_string(self.profile.project().join(path)).ok())
                .to_vec(),
            dialog: self.dialog(),
            text_prompt: self.text_prompt_title(),
            quit_question: self.quit_question(),
            layout: self.layout(),
            places: self.places(),
            settings_window: self.settings_page(),
            opened: self.opened(),
            editor: self.editor_state(),
            // The project is another temporary directory in each run: the paths Copy Path puts there are from it.
            clipboard: self
                .clipboard()
                .map(|text| self.profile.without_root(&text)),
            place: self.place(),
            navigation: self.navigation_palette(),
            tools,
            vcs: self.vcs(),
            differences: self.differences(),
            terminal: self.terminal(),
            commit: self.commit_window(),
            scripts: self.row_descriptions(SCRIPTS),
            revealed: self
                .profile
                .revealed()
                .iter()
                .map(|path| self.profile.without_root(&path.to_string_lossy()))
                .collect(),
        }
    }

    /// What the window Commit shows, while it is shown (GIT-2).
    pub fn commit_window(&self) -> Option<String> {
        #[cfg(feature = "builtin-git")]
        return crate::commit::summary(self);
        #[cfg(not(feature = "builtin-git"))]
        None
    }

    /// What the strip of the margin of the editor in front shows of version control.
    pub fn vcs(&self) -> Option<(Vec<ShownChange>, Option<usize>, Vec<usize>)> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let tabs = self.app.tabs.read(cx);
            let document = tabs.active_document()?;
            let tab = tabs.tab(document.read(cx).name())?;
            let changes = tab.read(cx).changes().read(cx);
            let panel = changes.open_panel().map(|(change, _)| change.lines.start);
            let drawn = tab.read(cx).gutter_drawn().annotations.into_iter();
            let annotated = match changes.annotations_on() {
                true => drawn.map(|annotation| annotation.row).collect(),
                false => Vec::new(),
            };
            Some((changes.shown(), panel, annotated))
        })
    }

    /// What the tabs of differences show (GIT-3).
    pub fn differences(&self) -> Vec<String> {
        #[cfg(feature = "builtin-git")]
        return crate::diff::summaries(self);
        #[cfg(not(feature = "builtin-git"))]
        Vec::new()
    }

    /// What the tools of the language show at the caret of the open documents (step 7): what they said,
    /// a list to choose from, the field of a new name.
    pub fn tools(&self) -> Vec<String> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let tabs = self.app.tabs.read(cx);
            let documents = [FILE, OTHER_FILE].into_iter();
            let assists = documents
                .filter_map(|path| tabs.document(path))
                .filter_map(|document| webcyclone_editor::assist_of(document, cx));
            let mut tools = Vec::new();
            for assist in assists {
                let assist = assist.read(cx);
                tools.extend(assist.note());
                tools.extend(assist.pick_rows());
                tools.extend(assist.rename_value(cx));
            }
            tools
        })
    }

    /// The open documents: name, text, whether they have changes and a conflict with the disk.
    pub fn documents(&self) -> Vec<(String, String, bool, bool)> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let tabs = self.app.tabs.read(cx);
            let documents = tabs.documents().into_iter().map(|(name, document)| {
                let document = document.read(cx);
                let text = document.editor().read(cx).text().to_string();
                let state = (document.is_modified(), document.has_conflict());
                (name.to_owned(), text, state.0, state.1)
            });
            documents.collect()
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.owns_the_application && !std::thread::panicking() {
            self.cx.borrow().quit();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The window of the project is there (UI-8): Close Project closes it.
    window: bool,
    /// What Reveal in Finder showed (UI-23), the project as `<project>`.
    revealed: Vec<String>,
    /// The window without a project is there.
    welcome: bool,
    /// The system was asked for a directory (Open Project…).
    picks_a_directory: bool,
    /// The rows of Recent Projects.
    recent_projects: Option<Vec<String>>,
    /// The title of the question before quitting or closing the project.
    quit_title: Option<String>,
    context: ContextKeys,
    palette: Option<Vec<String>>,
    /// Search Everywhere and its tab, or Find in Files.
    search: Option<String>,
    tool_windows: Vec<String>,
    /// The rows of the project tree and its selected one, while it is shown: what Expand Selected, Collapse All
    /// and Select Opened File change (UI-13).
    tree: Option<(Vec<String>, Option<String>)>,
    tabs: usize,
    colors: [Hsla; 2],
    settings: BTreeMap<String, Value>,
    messages: Vec<String>,
    quits: usize,
    /// The application asks the user a question.
    asks: bool,
    trusted: bool,
    status_bar: Vec<String>,
    notifications: Vec<String>,
    documents: Vec<(String, String, bool, bool)>,
    files: Vec<Option<String>>,
    /// The question whether to save a document that is closed.
    dialog: Option<String>,
    /// The title of the field that asks for a text, while it is open: New Branch and New File or Directory… both
    /// open one (UI-13).
    text_prompt: Option<String>,
    /// The question whether to save the documents before quitting.
    quit_question: Option<String>,
    /// The splits of the editors and their tabs.
    layout: String,
    /// The places of the tool windows.
    places: Vec<(bool, Option<Pixels>)>,
    /// The page of the settings window.
    settings_window: Option<String>,
    /// The files of the user opened for editing.
    opened: Vec<String>,
    /// The selections, folds, the find panel and the modes of the editor in front.
    editor: Option<TabState>,
    clipboard: Option<String>,
    /// The document where the user is and the caret in it.
    place: Option<(String, usize)>,
    /// Recent Files or File Structure.
    navigation: Option<OpenPalette>,
    /// The list, the note or the field of a tool of the language at the caret.
    tools: Vec<String>,
    /// The changes against the base of the editor in front, the line of its open panel and the rows of its
    /// annotations (GIT-1, GIT-6).
    vcs: Option<(Vec<ShownChange>, Option<usize>, Vec<usize>)>,
    /// The tabs of differences: the sides, the layout, the current group (GIT-3).
    differences: Vec<String>,
    /// The tabs of the terminal and the screen of the active one, while its window is shown.
    terminal: Option<String>,
    /// What the window Commit shows, while it is shown (GIT-2).
    commit: Option<String>,
    /// The rows of the window of scripts and what a reader of the screen hears after them, such as that a
    /// script runs, while it is shown (docs/decisions/0060).
    scripts: Option<Vec<(String, Option<String>)>>,
}

// A plugin of the test.

/// The commands that were run.
pub type Log = Arc<Mutex<Vec<String>>>;

pub fn command(id: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: id.replace('.', "_"),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    }
    .into()
}

pub fn binding(keys: &str, command: &str, context: Option<&str>) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: context.map(str::to_owned),
    }
    .into()
}

pub fn user_binding(keys: &str, command: &str) -> String {
    format!("[[bindings]]\nkeys = \"{keys}\"\ncommand = \"{command}\"\n")
}

/// The plugin `test`. The title of `test.one` is `Test.one`; commands write their ids to the log, the
/// one that is called `test.hang` never ends. `test.later` may be contributed later.
pub fn test_plugin(contributions: Vec<Contribution>, log: &Log) -> Plugin {
    struct Handler(Log);

    impl CommandHandler for Handler {
        fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            self.0.lock().unwrap().push(command.clone());
            match command.as_str() {
                "test.hang" => Box::pin(std::future::pending()),
                _ => Box::pin(std::future::ready(Ok(()))),
            }
        }
    }

    let of_commands = contributions.iter().filter_map(|contribution| {
        let Contribution::Command(command) = contribution else {
            return None;
        };
        Some(command.id.as_str())
    });
    let ids: BTreeSet<&str> = of_commands.chain(["test.later"]).collect();
    let name = String::from("name = \"Test\"\n");
    let titles = ids.into_iter().map(|id| {
        let title = id.replacen("test", "Test", 1);
        format!("{} = \"{title}\"\n", id.replace('.', "_"))
    });
    let texts: String = [name].into_iter().chain(titles).collect();
    Plugin {
        manifest: Manifest {
            id: "test".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: texts,
            }],
            contributions,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Handler(log.clone()))),
            ..Handlers::default()
        },
    }
}

impl Running {
    pub fn register(&self, contributions: Vec<Contribution>) -> Log {
        let log = Log::default();
        let plugin = test_plugin(contributions, &log);
        let registry = &self.app.registry;
        // What a test adds is not about trust: the points are open to third-party plugins (`core`, `ar5_…`).
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        self.settle();
        log
    }
}

pub fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut log.lock().unwrap())
}

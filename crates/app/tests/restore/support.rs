//! Runs of the application one after another for one user.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Pixels, Point, TestAppContext, Window, WindowBounds,
    component::WindowExt as _, point, px, test::TestWindowExt as _,
};
use tempfile::TempDir;
use webcyclone_app::{
    Application, Opened, ProjectWindow, QUIT, Reports, Startup, WAITING_ID, close_project, launch,
    open_project, project_windows,
};
use webcyclone_core::{
    Paths,
    api::{
        commands::{Argument, Commands as _},
        text::Position,
    },
};
use webcyclone_editor::TabPlace;
use webcyclone_ui::{MESSAGE_ID, PlaceState};

/// The tests of the application do not use the network.
pub struct NoNetwork;

impl webcyclone_core::Fetch for NoNetwork {
    fn fetch(&self, url: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
        Err(format!(
            "the tests of the application do not download {url}"
        ))
    }
}

/// The name of the file of the set in the directory of the user.
pub const SESSION: &str = "session.toml";

/// The files of a user, and a directory that stands for the current one of the process.
pub struct User {
    config: TempDir,
    current: Project,
    /// The plugins every run registers.
    pub register_plugins: fn(
        &webcyclone_core::Registry,
        &webcyclone_core::api::Host,
    ) -> Vec<webcyclone_core::api::errors::ApiError>,
}

/// A directory of a project with its files.
pub struct Project {
    dir: Option<TempDir>,
    pub root: PathBuf,
}

impl Project {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        Self {
            dir: Some(dir),
            root,
        }
    }

    /// The directory is not there any more.
    pub fn remove(&mut self) {
        self.dir.take().unwrap().close().unwrap();
    }

    pub fn write(&self, path: &str, text: &str) {
        std::fs::write(self.root.join(path), text).unwrap();
    }
}

/// A file of `count` lines, so that it can be scrolled.
pub fn lines(count: usize) -> String {
    (0..count)
        .map(|line| format!("let line{line} = {line};\n"))
        .collect()
}

impl User {
    pub fn new() -> Self {
        Self {
            config: tempfile::tempdir().unwrap(),
            current: Project::new(&[("here.txt", "here\n")]),
            register_plugins: webcyclone_app::register_builtin_plugins,
        }
    }

    pub fn config(&self) -> &Path {
        self.config.path()
    }

    pub fn session(&self) -> PathBuf {
        self.config().join(SESSION)
    }

    /// The directory that the application opens when it is not given one and has nothing to open again.
    pub fn current(&self) -> &Path {
        &self.current.root
    }

    pub fn write_settings(&self, text: &str) {
        std::fs::write(Paths::new(self.config()).settings(), text).unwrap();
    }

    pub fn trust(&self, roots: &[&Path]) {
        let roots: Vec<_> = roots
            .iter()
            .map(|root| format!("{:?}", root.to_str().unwrap()))
            .collect();
        let file = Paths::new(self.config()).trusted_projects();
        std::fs::write(file, format!("projects = [{}]\n", roots.join(", "))).unwrap();
    }

    pub fn startup(&self, project: &Path, named: bool) -> Startup {
        Startup {
            paths: Ok(Paths::new(self.config())),
            fetch: Arc::new(NoNetwork),
            // What changes on the disk the tests say themselves.
            watch_the_disk: false,
            open_file: Rc::new(|_, _, _| {}),
            register_plugins: self.register_plugins,
            named,
            another,
            ..Startup::new(project.to_owned())
        }
    }

    /// Starts the application as `webcyclone` does, with the directory or without one, and lets it do what it
    /// has to.
    pub fn launch(&self, named: Option<&Path>, cx: &TestAppContext) -> Run {
        let cx = cx.new_app();
        let quits = Rc::new(Cell::new(0));
        let counted = quits.clone();
        let startup = self.startup(named.unwrap_or(self.current()), named.is_some());
        let quit = move |_: &App| counted.set(counted.get() + 1);
        cx.update(|cx| launch(startup, Reports::default(), quit, cx));
        let run = Run { cx, quits };
        run.settle();
        run
    }
}

/// How the tests start the other projects of the user: without the network, as this one.
fn another(this: &Startup, project: PathBuf) -> Startup {
    Startup {
        fetch: Arc::new(NoNetwork),
        open_file: Rc::new(|_, _, _| {}),
        ..this.of_the_same_user(project)
    }
}

/// One run of the application.
pub struct Run {
    pub cx: TestAppContext,
    pub quits: Rc<Cell<usize>>,
}

impl Run {
    /// Runs what can run and draws a frame in every window.
    pub fn settle(&self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            for window in self.cx.read(|cx| cx.windows()) {
                let mut cx = self.cx.clone();
                let _ = cx.update_window(window, |_, window, cx| window.render_frame(cx));
            }
        }
        self.cx.run_until_parked();
    }

    /// The windows of the projects in their order, also of the ones that wait.
    pub fn windows(&self) -> Vec<ProjectWindow> {
        self.cx.read(project_windows)
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        self.windows().into_iter().map(|shown| shown.root).collect()
    }

    /// Which projects are put together.
    pub fn built(&self) -> Vec<bool> {
        let windows = self.windows();
        windows
            .iter()
            .map(|shown| shown.application.is_some())
            .collect()
    }

    pub fn window_of(&self, root: &Path) -> AnyWindowHandle {
        let windows = self.windows();
        let shown = windows.iter().find(|shown| shown.root == root);
        shown.expect("the project is open").window
    }

    /// The project, put together.
    pub fn app(&self, root: &Path) -> Application {
        let windows = self.windows();
        let shown = windows.into_iter().find(|shown| shown.root == root);
        let shown = shown.expect("the project is open");
        shown.application.expect("the project is put together")
    }

    /// The root of the project whose window is active.
    pub fn active(&self) -> Option<PathBuf> {
        let active = self.cx.read(|cx| cx.active_window())?;
        let windows = self.windows();
        let shown = windows.into_iter().find(|shown| shown.window == active)?;
        Some(shown.root)
    }

    /// The user brings the window of the project to the front.
    pub fn show(&self, root: &Path) {
        let window = self.window_of(root);
        self.update(window, |window, _| window.activate_window());
        self.settle();
    }

    pub fn update<R>(
        &self,
        window: AnyWindowHandle,
        update: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let mut cx = self.cx.clone();
        cx.update_window(window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    pub fn execute(&self, app: &Application, command: &str, args: Vec<Argument>) {
        app.runner.execute(command.into(), args).unwrap();
        self.settle();
    }

    /// Opens a file of the project with the caret at a place, from 0.
    pub fn open(&self, app: &Application, path: &str, line: i64, character: i64) {
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("line", line),
            Argument::new("character", character),
        ];
        self.execute(app, "editor.open-file", arguments);
    }

    /// Scrolls the editor of a file that is open, as the wheel does.
    pub fn scroll(&self, app: &Application, path: &str, y: f32) {
        let editor = self.cx.read(|cx| {
            let tabs = app.tabs.read(cx);
            tabs.document(path).unwrap().read(cx).editor().clone()
        });
        self.cx.update(|cx| {
            editor.update(cx, |editor, cx| {
                editor.set_scroll_offset(point(px(0.), px(y)), cx)
            });
        });
        self.settle();
    }

    /// The scroll of the editor of a file, as it draws it.
    pub fn scroll_of(&self, app: &Application, path: &str) -> Point<Pixels> {
        self.cx.read(|cx| {
            let tabs = app.tabs.read(cx);
            let document = tabs.document(path).unwrap().read(cx);
            document.editor().read(cx).scroll_offset()
        })
    }

    /// The splits and the tabs, the one in front of each marked `*`, the current one `!`.
    pub fn layout(&self, app: &Application) -> String {
        self.cx.read(|cx| {
            let area = app.main_window.read(cx).editor_area().read(cx);
            area.shape(cx)
        })
    }

    /// The tabs as the editor has them: path, caret and scroll.
    pub fn tabs(&self, app: &Application) -> Vec<TabPlace> {
        self.cx.read(|cx| app.tabs.read(cx).places(cx).tabs)
    }

    /// The carets of the tabs, as the editor has them.
    pub fn carets(&self, app: &Application) -> Vec<(String, Position)> {
        let tabs = self.tabs(app);
        tabs.into_iter().map(|tab| (tab.path, tab.caret)).collect()
    }

    /// The document of the editor that has the focus or had it last.
    pub fn active_tab(&self, app: &Application) -> Option<String> {
        self.cx.read(|cx| {
            let document = app.tabs.read(cx).active_document()?;
            Some(document.read(cx).name().to_owned())
        })
    }

    pub fn places(&self, app: &Application) -> Vec<PlaceState> {
        self.cx.read(|cx| app.main_window.read(cx).place_states(cx))
    }

    pub fn bounds(&self, window: AnyWindowHandle) -> WindowBounds {
        self.update(window, |window, _| window.window_bounds())
    }

    /// The messages in a window.
    pub fn messages(&self, window: AnyWindowHandle) -> Vec<String> {
        self.update(window, |window, _| {
            let messages = window.find_all(MESSAGE_ID);
            let texts = messages
                .iter()
                .map(|message| message.label().unwrap_or_default());
            texts.map(str::to_owned).collect()
        })
    }

    /// What a window of a project that waits says, if it is one.
    pub fn waiting(&self, window: AnyWindowHandle) -> Option<String> {
        self.update(window, |window, _| {
            let line = window.try_find(WAITING_ID)?;
            Some(line.label().unwrap_or_default().to_owned())
        })
    }

    /// Whether a dialog asks the user something in a window.
    pub fn asks(&self, window: AnyWindowHandle) -> bool {
        self.update(window, |window, cx| window.has_active_dialog(cx))
    }

    /// Opens another project in this run, as Open Project does.
    pub fn open_project(&self, user: &User, root: &Path) -> Application {
        let task = self
            .cx
            .update(|cx| open_project(user.startup(root, true), cx));
        let opened = Rc::new(std::cell::RefCell::new(None));
        let put = opened.clone();
        self.cx.update(|cx| {
            cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
                .detach();
        });
        self.settle();
        let opened = opened.borrow_mut().take().expect("opened");
        match opened.expect("the project opens") {
            Opened::New(app) | Opened::AlreadyOpen(app) => app,
        }
    }

    /// Closes a project as Close Project does.
    pub fn close(&self, root: &Path) {
        let window = self.window_of(root);
        self.update(window, close_project);
        self.settle();
    }

    /// Quits by the command, in the window of a project.
    pub fn quit(&self, app: &Application) {
        self.execute(app, QUIT, Vec::new());
        assert_eq!(self.quits.get(), 1, "the application quits");
    }

    /// Lets the time go by, so that the application writes what changed as it does while it runs.
    pub fn wait(&self, seconds: u64) {
        self.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(seconds));
        self.settle();
    }
}

//! The window of a project on Rune (docs/decisions/0155): its state, its view, its `poll` and its keys. This file is the
//! station R0's and the stations of the wave do not edit it: each has its module and its places here, where the root
//! calls it (the section «Швы» of `docs/plans/stage-r.md`):
//!
//! - [`view`]: the shell (R1) draws the whole frame — underlay, title bar, stripes, places, status bar — around the
//!   editors (R3) it is given, and asks the tool windows (R2) for the content of each place; the overlays of the shell
//!   (cards) and of the palettes (R4) lie on top;
//! - [`poll`]: the theme first, then each station drains what the core said to it;
//! - [`on_key`]: the palettes and the keymap (R4) first, then the editor (R3), the terminal (R5), the tool windows (R2)
//!   and the shell (R1);
//! - the commands of the plugin `ui` that the window does: each station takes its own ([`run_command`]);
//! - [`scenes`]: the scenes of R0 and of each station, from the constant `SCENES` of its module.

use std::{path::PathBuf, sync::OnceLock, time::Duration};

use rune::{App, AppSpec, ColorScheme, Cx, El, KeyEvent, Titlebar, Tx, WindowOptions, col};
use webcyclone_core::{
    ClipboardRequest, PickRequest,
    api::{commands::Argument, errors::ApiError},
};
use webcyclone_view_api::MainThreadRequest;

use crate::{
    bell::{Bell, Inbox, forward},
    editor, fonts, look,
    messages::Message,
    palettes,
    project::{Project, Requests, Startup},
    shell, terminal,
    theme::{self, Look, ThemeChanges},
    tool_windows::{self, Pending},
};

/// How a project opens from the window, such as the button "Open Project" of the window without one: the program
/// gives [`Startup`] with its built-in plugins.
pub type Opening = fn(PathBuf) -> Startup;

/// The state of the window. Each station keeps its own in its field; the fields of the root are R0's.
pub struct State {
    /// The project of the window; `None`: the window without a project (RU-2).
    pub project: Option<Project>,
    /// The colors of the theme of the project (UI-5).
    pub look: Look,
    /// The underlay is the system material `Sidebar` with the tint of the theme as a layer above it (RU-3); without it
    /// the underlay is the flat color of the theme (the scene `flat`).
    pub material: bool,
    /// The appearance last asked of the window (`Tx::set_color_scheme`); `None` before the first poll.
    pub scheme_dark: Option<bool>,
    /// Rings the window from the threads of the core (`crate::bell`).
    pub bell: Bell,
    /// How a project opens in this window.
    pub opening: Option<Opening>,
    /// The error of the last project that did not open, for the window without a project.
    pub open_error: Option<ApiError>,
    inboxes: Option<Inboxes>,
    theme: Option<ThemeChanges>,
    /// The station R1: title bar, stripes, places, status bar, notifications.
    pub shell: shell::Shell,
    /// The station R2: the content of the tool windows and the native views of plugins.
    pub tool_windows: tool_windows::ToolWindows,
    /// The station R3: the editor tabs.
    pub editor: editor::Editor,
    /// The station R4: commands, keys and palettes.
    pub palettes: palettes::Palettes,
    /// The station R5: the terminal.
    pub terminal: terminal::Terminal,
}

/// What the core said to the window since the last poll.
struct Inboxes {
    messages: Inbox<Message>,
    tool_windows: Inbox<Pending>,
    main_thread: Inbox<MainThreadRequest>,
    pick_lists: Inbox<Vec<PickRequest>>,
    clipboard: Inbox<ClipboardRequest>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            project: None,
            look: Look::standard(false),
            material: true,
            scheme_dark: None,
            bell: Bell::default(),
            opening: None,
            open_error: None,
            inboxes: None,
            theme: None,
            shell: shell::Shell::default(),
            tool_windows: tool_windows::ToolWindows::default(),
            editor: editor::Editor::default(),
            palettes: palettes::Palettes::default(),
            terminal: terminal::Terminal::default(),
        }
    }
}

impl State {
    /// The window without a project; `opening` opens the one the person chooses.
    pub fn without_project(opening: Option<Opening>) -> Self {
        Self {
            opening,
            ..Self::default()
        }
    }

    /// The window of a project that opens with `startup`; when it cannot open, the window without a project that says
    /// why.
    pub fn opening(startup: Startup, opening: Option<Opening>) -> Self {
        let mut state = Self::without_project(opening);
        state.open(startup);
        state
    }

    /// Opens a project in this window, in place of the one it has.
    pub fn open(&mut self, startup: Startup) {
        match crate::project::open(startup) {
            Ok((project, requests)) => self.connect(project, requests),
            Err(error) => self.open_error = Some(error),
        }
    }

    /// Gives the window a project that is put together: the core speaks to it from now on.
    pub fn connect(&mut self, project: Project, requests: Requests) {
        if let Some(old) = self.project.take() {
            old.close();
        }
        let runtime = project.runtime.clone();
        let bell = self.bell.clone();
        let Requests {
            messages,
            tool_windows,
            main_thread,
            pick_lists,
            clipboard,
            native_views,
        } = requests;
        self.inboxes = Some(Inboxes {
            messages: forward(&*runtime, &bell, messages, |messages| {
                Box::pin(messages.next())
            }),
            tool_windows: forward(&*runtime, &bell, tool_windows, |requests| {
                Box::pin(requests.next())
            }),
            main_thread: forward(&*runtime, &bell, main_thread, |requests| {
                Box::pin(requests.next())
            }),
            pick_lists: forward(&*runtime, &bell, pick_lists, |requests| {
                Box::pin(requests.next())
            }),
            clipboard: forward(&*runtime, &bell, clipboard, |requests| {
                Box::pin(requests.next())
            }),
        });
        self.theme = Some(ThemeChanges::follow(
            &project.registry,
            &project.settings,
            &*runtime,
            &bell,
        ));
        self.look = theme::current(&project.registry, &project.settings);
        self.open_error = None;
        self.shell = shell::Shell::of(&project, &bell);
        self.tool_windows = tool_windows::ToolWindows::of(&project, native_views, &bell);
        self.editor = editor::Editor::of(&project, &bell);
        self.palettes = palettes::Palettes::of(&project, &bell);
        self.terminal = terminal::Terminal::of(&project, &bell);
        self.project = Some(project);
    }

    /// The name of the project in the title of the window: the name of its directory.
    pub fn title(&self) -> String {
        let name = self
            .project
            .as_ref()
            .and_then(|project| project.root.file_name());
        match name {
            Some(name) => name.to_string_lossy().into_owned(),
            None => crate::t_app_name(),
        }
    }
}

/// The view of the window.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let editors = editor::view(s, cx);
    let mut root = shell::window(s, cx, editors);
    if let Some(cards) = shell::overlay(s, cx) {
        root = root.child(cards);
    }
    if let Some(palette) = palettes::overlay(s, cx) {
        root = root.child(palette);
    }
    root
}

/// The start of every frame: what the core said reaches the stations. Returns whether the view has to be built again.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = follow_theme(s, tx);
    if let Some(inboxes) = &s.inboxes {
        let messages = inboxes.messages.drain();
        let pending = inboxes.tool_windows.drain();
        let requests = inboxes.main_thread.drain();
        let picks: Vec<PickRequest> = inboxes.pick_lists.drain().into_iter().flatten().collect();
        let clipboard = inboxes.clipboard.drain();
        if !messages.is_empty() {
            changed |= shell::messages(s, messages, tx);
        }
        for pending in pending {
            changed |= shell::tool_window_moves(s, &pending.moves, tx);
            changed |= tool_windows::requests(s, pending, tx);
        }
        for request in requests {
            let (command, args, answer) = request.into_parts();
            answer.send(run_command(s, &command, args, tx));
            changed = true;
        }
        if !picks.is_empty() {
            changed |= palettes::pick_lists(s, picks, tx);
        }
        for request in clipboard {
            shell::clipboard(s, request, tx);
        }
    }
    changed |= shell::poll(s, now, tx);
    changed |= tool_windows::poll(s, now, tx);
    changed |= editor::poll(s, now, tx);
    changed |= palettes::poll(s, now, tx);
    changed |= terminal::poll(s, now, tx);
    changed
}

/// The theme of the project, and the appearance of the window that follows it: a system material follows the
/// appearance of the window, not the theme of the application, so a light theme would lie on dark glass otherwise.
fn follow_theme(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let (Some(theme), Some(project)) = (&s.theme, &s.project)
        && theme.changed()
    {
        let look = theme::current(&project.registry, &project.settings);
        if look != s.look {
            s.look = look;
            changed = true;
        }
    }
    if s.scheme_dark != Some(s.look.dark) {
        tx.set_color_scheme(if s.look.dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        });
        s.scheme_dark = Some(s.look.dark);
        changed = true;
    }
    changed
}

/// A key the focused element did not take: the palettes and the keymap first.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    palettes::on_key(s, event, tx)
        || editor::on_key(s, event, tx)
        || terminal::on_key(s, event, tx)
        || tool_windows::on_key(s, event, tx)
        || shell::on_key(s, event, tx)
}

/// A command of the plugin `ui` that the window does (`ui.find-action`, `ui.hide-all-tool-windows`…): the station whose
/// command it is does it. A command no station does yet is refused, and the plugin that ran it hears why.
pub fn run_command(
    s: &mut State,
    command: &str,
    args: Vec<Argument>,
    tx: &mut Tx,
) -> Result<(), ApiError> {
    let args = match shell::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match tool_windows::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match editor::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match palettes::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    match terminal::run(s, command, args, tx) {
        Done::Did(result) => result,
        Done::NotMine(_) => Err(not_yet(command)),
    }
}

/// What a station did with a command of the window.
pub enum Done {
    Did(Result<(), ApiError>),
    /// Not a command of this station: the arguments go on to the next.
    NotMine(Vec<Argument>),
}

/// The error of a command of the window that the window on Rune does not do yet.
pub fn not_yet(command: &str) -> ApiError {
    ApiError {
        code: "ui.no-window".into(),
        place: format!("command {command}"),
        message: "the window of the project does not do this command yet".into(),
        expected: "a window that does the command".into(),
        fix: "use the command in the release on GPUI".into(),
        source: None,
    }
}

/// A scene for `--scene`: its name and what it does to the state of the window as it opened.
pub type Scene = (&'static str, fn(&mut State));

/// The scenes of R0: the window as the project opens it, in both themes, with and without the material.
const SCENES: &[Scene] = &[
    ("default", |_| {}),
    ("light", |s| set_dark(s, false)),
    ("dark", |s| set_dark(s, true)),
    ("flat", |s| s.material = false),
    ("flat-dark", |s| {
        s.material = false;
        set_dark(s, true);
    }),
];

/// The theme of the scene: the built-in theme of that appearance when the project has it, the standard look otherwise.
pub fn set_dark(s: &mut State, dark: bool) {
    let id = if dark { "themes.dark" } else { "themes.light" };
    let found = s.project.as_ref().and_then(|project| {
        project
            .registry
            .find::<webcyclone_core::api::themes::Theme>(id)
    });
    s.look = match found {
        Some(entry) => Look::of(&entry.value),
        None => Look::standard(dark),
    };
}

/// Every scene of the window: R0's, then the ones of each station, in the order of the stations.
pub fn scenes() -> &'static [Scene] {
    static SCENES_OF_ALL: OnceLock<&'static [Scene]> = OnceLock::new();
    SCENES_OF_ALL.get_or_init(|| {
        let all: Vec<_> = [
            SCENES,
            shell::SCENES,
            tool_windows::SCENES,
            editor::SCENES,
            palettes::SCENES,
            terminal::SCENES,
        ]
        .concat();
        Box::leak(all.into_boxed_slice())
    })
}

/// The size of a new window, and the smallest one.
pub const SIZE: (f32, f32) = (1280., 820.);
pub const MIN_SIZE: (f32, f32) = (960., 600.);

/// The app of Rune of the window: its view, its poll, its keys, its fonts and scenes. The program runs it
/// (`webcyclone-app`), the tests build a headless runtime of it (`crate::testing`).
pub fn app(state: State) -> App<State> {
    let spec = AppSpec {
        min_size: Some(MIN_SIZE),
        scenes: scenes(),
        fonts: fonts::FONTS,
        families: fonts::FAMILIES,
        setup: Some(|s: &mut State, waker| s.bell.connect(waker)),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init("WebCyclone", SIZE, view)
    };
    spec.with_state(state)
        // The title bar is drawn by the window, with the controls of the system over it (RU-3).
        .titlebar(Titlebar::new(look::TITLE_BAR_HEIGHT))
        // System materials are native in transparent windows only.
        .window_options(WindowOptions::default().transparent(true))
        // What the input method composes for a caret a native view draws itself, such as the terminal (R2 hosts the
        // views, R5 draws the terminal; docs/decisions/0157).
        .on_ime(tool_windows::ime)
        // A modifier pressed and released alone reaches the keys: a double tap of Shift is Search Everywhere (R4,
        // docs/decisions/0159).
        .modifier_keys()
}

/// The root element of the window: the whole window, its children in a column.
pub fn root() -> El {
    col().key("window").w_full().h_full()
}

/// How long a frame of a headless test is: 60 frames a second.
pub const FRAME: Duration = Duration::from_micros(16_667);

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

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use rune::{
    App, AppSpec, CloseResponse, ColorScheme, Cx, El, Key, KeyEvent, QuitReason, QuitResponse, Tx,
    WindowOptions, col, el,
};
use webcyclone_core::{
    ClipboardRequest, ContextKeys, PickRequest,
    api::{BoxFuture, commands::Argument, errors::ApiError},
};
use webcyclone_view_api::MainThreadRequest;

use crate::{
    assign_keys,
    bell::{Bell, Inbox, forward},
    code_preview, color_schemes, editor, find_in_files, find_window, fonts,
    jobs::{self, Jobs, MainThread},
    leaving::{self, After},
    messages::Message,
    navigation, navigation_bar, palettes,
    program::Program,
    project::{Project, Requests, Startup},
    projects, schemes, scratches, settings_window, shell, switcher, terminal,
    theme::{self, Look, ThemeChanges},
    tool_windows::{self, Pending},
    view_modes,
};

/// How a project opens in a window of the program ([`projects::Setup`]): the program gives [`Startup`] with its built-in
/// plugins.
pub type Opening = fn(PathBuf) -> Startup;

/// The state of the window. Each station keeps its own in its field; the fields of the root are R0's.
pub struct State {
    /// The project of the window; `None`: the window without a project (RU-2).
    pub project: Option<Project>,
    /// The colors of the theme of the project (UI-5).
    pub look: Look,
    /// The appearance last asked of the window (`Tx::set_color_scheme`); `None` before the first poll.
    pub scheme_dark: Option<bool>,
    /// Whether the system is dark, as the last view of the window saw it (`Cx::system_dark`; Rune tells `poll` nothing of
    /// it); `None` before the first view. Without a theme in the settings the window has the theme of it.
    pub system_dark: Cell<Option<bool>>,
    /// The appearance of the system the look was chosen for.
    themed_for: bool,
    /// The look is the one of a scene (`--scene`): neither the settings nor the system change it.
    scene_look: bool,
    /// Rings the window from the threads of the core (`crate::bell`).
    pub bell: Bell,
    /// The window as one of the program: its project among the others (UI-8).
    pub projects: projects::Here,
    /// The error of the last project that did not open.
    pub open_error: Option<ApiError>,
    inboxes: Option<Inboxes>,
    pub(crate) theme: Option<ThemeChanges>,
    /// The font of the code (UI-15): the one of the settings of the project.
    pub code_font: fonts::CodeFont,
    /// The family of the font of the interface (U58).
    pub interface_family: String,
    font: Option<fonts::FontChanges>,
    /// What the window does once its documents are saved ([`crate::leaving`]).
    pub(crate) leaving: Option<leaving::Leaving>,
    /// The window has the focus of the system: keys come to it.
    pub(crate) has_focus: bool,
    /// What the program waits for at its end ([`leaving::end`]).
    pub(crate) ending: Option<BoxFuture<'static, ()>>,
    /// The font of the settings is not in the window yet.
    font_to_put: bool,
    /// The station R1: title bar, stripes, places, status bar, notifications.
    pub shell: shell::Shell,
    /// The station R2: the content of the tool windows and the native views of plugins.
    pub tool_windows: tool_windows::ToolWindows,
    /// The station R3: the editor tabs.
    pub editor: editor::Editor,
    /// Recent Files, the Switcher, File Structure and the window Structure (S1).
    pub navigation: navigation::Navigation,
    /// The station R4: commands, keys and palettes.
    pub palettes: palettes::Palettes,
    /// The station R5: the terminal.
    pub terminal: terminal::Terminal,
    /// The list of projects (UI-9).
    pub switcher: switcher::Switcher,
    /// Quick Switch Scheme and the zoom of the window (U43).
    pub schemes: schemes::Schemes,
    /// Distraction-Free, Zen and Presentation Mode (U58).
    pub view_modes: view_modes::ViewModes,
    /// The color schemes of the code (U44).
    pub color_schemes: color_schemes::ColorSchemes,
    /// The window that gives a command its keys (U15).
    pub assign_keys: assign_keys::AssignKeys,
    /// The way to the file in front (U38).
    pub navigation_bar: navigation_bar::NavigationBar,
    /// The settings window (UI-6).
    pub settings_window: settings_window::SettingsWindow,
    /// Find in Files (N9), and what the tool window Find needs of the window (N6).
    pub find_in_files: find_in_files::FindInFiles,
    /// The code beside the lists of the tool windows (N7).
    pub beside: code_preview::beside::Beside,
    pub find_window: find_window::FindWindow,
    /// What other threads ask of the main thread (`crate::jobs`, docs/decisions/0165).
    pub(crate) jobs: Jobs,
    /// The keys of the place with the focus, as the conditions of commands read them, when the last jobs ran.
    pub place_keys: ContextKeys,
    /// What the program keeps for its windows — the control API, the plugins of the process —: the window does not know
    /// it (AR-1, docs/decisions/0165).
    pub program: Option<Arc<dyn Program>>,
    first_frame: FirstFrame,
    /// The window has the focus, the screen draws it: as the program was last told.
    on_the_screen: Option<(bool, bool)>,
}

/// How far the window is with the first frame of its project: the code of third-party plugins waits for it (PL-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirstFrame {
    /// No poll saw the project yet.
    Waits,
    /// The frame is being drawn: the next poll comes after it.
    Drawing,
    /// The screen does not draw the window, since then.
    Unseen(Instant),
    /// The plugins may run.
    Told,
}

/// How long a window that the screen does not draw waits for its first frame before the plugins of its project may run
/// (docs/decisions/0104): there is no frame to delay.
pub const UNSEEN_AFTER: Duration = Duration::from_secs(1);

/// What the core said to the window since the last poll.
struct Inboxes {
    messages: Inbox<Message>,
    tool_windows: Inbox<Pending>,
    main_thread: Inbox<MainThreadRequest>,
    pick_lists: Inbox<Vec<PickRequest>>,
    clipboard: Inbox<ClipboardRequest>,
    application: Inbox<MainThreadRequest>,
}

impl Default for State {
    fn default() -> Self {
        let bell = Bell::default();
        Self {
            project: None,
            jobs: Jobs::new(bell.clone()),
            place_keys: ContextKeys::new(),
            program: None,
            first_frame: FirstFrame::Waits,
            on_the_screen: None,
            look: Look::standard(false),
            scheme_dark: None,
            system_dark: Cell::new(None),
            themed_for: false,
            scene_look: false,
            bell,
            projects: projects::Here::default(),
            open_error: None,
            inboxes: None,
            theme: None,
            code_font: fonts::CodeFont::default(),
            interface_family: fonts::FAMILIES.0.to_owned(),
            font: None,
            leaving: None,
            has_focus: true,
            ending: None,
            font_to_put: false,
            shell: shell::Shell::default(),
            tool_windows: tool_windows::ToolWindows::default(),
            editor: editor::Editor::default(),
            navigation: navigation::Navigation::default(),
            palettes: palettes::Palettes::default(),
            terminal: terminal::Terminal::default(),
            switcher: switcher::Switcher::default(),
            schemes: schemes::Schemes::default(),
            view_modes: view_modes::ViewModes::default(),
            color_schemes: color_schemes::ColorSchemes::default(),
            assign_keys: assign_keys::AssignKeys::default(),
            navigation_bar: navigation_bar::NavigationBar::default(),
            settings_window: settings_window::SettingsWindow::default(),
            find_in_files: find_in_files::FindInFiles::default(),
            beside: code_preview::beside::Beside::default(),
            find_window: find_window::FindWindow::default(),
        }
    }
}

impl State {
    /// A window without a project put together; `here`: as one of the windows of a program, `None` in the tests of the
    /// stations, which have one window.
    pub fn without_project(here: Option<projects::Here>) -> Self {
        Self {
            projects: here.unwrap_or_default(),
            ..Self::default()
        }
    }

    /// The window of a project that opens with `startup`; [`State::open_error`] says why it did not.
    pub fn opening(startup: Startup, here: Option<projects::Here>) -> Self {
        let mut state = Self::without_project(here);
        state.open(startup);
        state
    }

    /// Opens a project in this window, in place of the one it has.
    pub fn open(&mut self, startup: Startup) {
        match crate::project::open(startup, self.program.clone()) {
            Ok((project, requests)) => self.connect(project, requests),
            Err(error) => self.open_error = Some(error),
        }
    }

    /// Gives the window a project that is put together: the core speaks to it from now on.
    pub fn connect(&mut self, project: Project, requests: Requests) {
        if let Some(old) = self.project.take() {
            // Nobody waits here: the program goes on, and so do the threads that end them.
            drop(old.close());
        }
        let runtime = project.runtime.clone();
        let bell = self.bell.clone();
        let Requests {
            messages,
            tool_windows,
            main_thread,
            pick_lists,
            clipboard,
            application,
            mut native_views,
            view_tabs,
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
            application: forward(&*runtime, &bell, application, |requests| {
                Box::pin(requests.next())
            }),
        });
        self.theme = Some(ThemeChanges::follow(
            &project.registry,
            &project.settings,
            &*runtime,
            &bell,
        ));
        self.themed_for = self.system_dark.get().unwrap_or_default();
        self.look = theme::current(&project.registry, &project.settings, self.themed_for);
        let font = fonts::FontChanges::follow(&project.settings, &*runtime, &bell);
        self.font = Some(font);
        self.code_font = fonts::CodeFont::read(&project.settings);
        self.interface_family = fonts::interface_family(&project.settings);
        fonts::choose_dates(&project.settings);
        self.font_to_put = true;
        self.open_error = None;
        self.shell = shell::Shell::of(&project, &bell);
        native_views.push(shell::history::views(&self.shell.history));
        self.tool_windows = tool_windows::ToolWindows::of(&project, native_views, &bell);
        self.editor = editor::Editor::of(&project, view_tabs, &bell);
        self.navigation = navigation::Navigation::of(&project, &bell);
        self.palettes = palettes::Palettes::of(&project, &bell);
        self.terminal = terminal::Terminal::of(&project, &bell);
        self.settings_window = settings_window::SettingsWindow::of(&project, &bell);
        self.find_in_files = find_in_files::FindInFiles::default();
        self.beside = code_preview::beside::Beside::default();
        self.find_window = find_window::FindWindow::default();
        self.project = Some(project);
        self.first_frame = FirstFrame::Waits;
        self.on_the_screen = None;
        projects::put_together(self);
    }

    /// The main thread of the window for the other threads of the program.
    pub fn main_thread(&self) -> MainThread {
        self.jobs.main_thread()
    }

    /// The name of the project in the title of the window: the name of its directory, with as much of its path as tells
    /// it from another open project of the same name.
    pub fn title(&self) -> String {
        if let Some(title) = self.projects.title() {
            return title;
        }
        let project = self.project.as_ref().map(|project| project.root.as_path());
        let name = project
            .or(self.projects.waiting_root())
            .and_then(Path::file_name);
        match name {
            Some(name) => name.to_string_lossy().into_owned(),
            None => crate::t_app_name(),
        }
    }
}

/// The view of the window.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // The size of the whole window (U43).
    schemes::put_zoom(s, cx);
    s.view_modes.look(cx);
    // What nobody gave a color: without it such words are white in a light theme too.
    cx.foreground(s.look.text());
    let dark = cx.system_dark();
    let seen = s.system_dark.replace(Some(dark));
    if seen != Some(dark) {
        // `poll` chooses the theme of the new appearance and builds the view again.
        s.bell.ring();
        if seen.is_none() && dark && !s.scene_look && !s.look.dark {
            // The first frame of a window on a dark system: the bare underlay, not a flash of the light theme.
            return root().fill(Look::standard(true).underlay());
        }
    }
    let editors = editor::view(s, cx);
    let mut root = shell::window(s, cx, editors)
        // A press between two taps of a modifier makes them no double tap (NAV-6), wherever it is.
        // Leaving the window saves the documents, when the person wants them saved by themselves (ED-5).
        .on_window_focus(|s: &mut State, focused, tx: &mut Tx| {
            s.has_focus = focused;
            shell::away::main_focused(s, focused, tx);
            if !focused {
                editor::save_all_by_itself(&mut s.editor);
            }
            projects::focused(s, tx);
        })
        .on_any_press(|s: &mut State, button, _at, tx: &mut Tx| palettes::pressed(s, button, tx))
        .on_drop_files(|s: &mut State, paths, _tx: &mut Tx| projects::dropped(s, paths))
        // Rune moves the focus to the next pane by F6 before it gives the key to the program: what the keymap binds F6
        // to, such as Rename, comes first.
        .on_key_preview(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            event.key == Key::Function(6) && palettes::on_key(s, event, tx)
        });
    if let Some(cards) = shell::overlay(s, cx) {
        root = root.child(cards);
    }
    // The panel of a change of the document in front (GIT-1), over the card of the editors that clips what is in it.
    if let Some(panel) = editor::changes_view::panel(s) {
        root = root.child(panel);
    }
    // The menu of a tool window, over the cards of the islands that clip what is in them (R2).
    if s.tool_windows.has_menu() {
        root = root.child(
            el().key("tool-window-menus")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .overlay_target(tool_windows::MENUS),
        );
    }
    // What is at the caret of the editor (S1), over the cards too and under everything the person opens over the window.
    root.children(editor::parts::on_the_text(s, cx))
        .children(editor::language::view::overlay(s, cx))
        .children(editor::parts::overlay(s, cx))
        .children(find_in_files::overlay(s, cx))
        .children(navigation_bar::overlay(s, cx))
        // Find Action opens over the settings window too.
        .children(settings_window::overlay(s, cx))
        .children(settings_window::exchange::overlay(s))
        .children(palettes::overlay(s, cx))
        .children(assign_keys::overlay(s))
        .children(schemes::overlay(s, cx))
        .children(projects::overlay(s, cx))
        .children(editor::files::question::overlay(s))
        .children(leaving::questions::overlay(s))
        .children(view_modes::assistant::overlay(s))
}

/// The start of every frame: what the core said reaches the stations. Returns whether the view has to be built again.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = follow_theme(s, tx);
    changed |= follow_font(s, tx);
    changed |= view_modes::poll(s, now, tx);
    changed |= schemes::poll(s);
    changed |= editor::background::poll(s);
    if let Some(inboxes) = &s.inboxes {
        let messages = inboxes.messages.drain();
        let pending = inboxes.tool_windows.drain();
        let mut requests = inboxes.main_thread.drain();
        requests.extend(inboxes.application.drain());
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
    follow_first_frame(s, tx);
    changed |= jobs::poll(s, tx);
    changed |= projects::poll(s, now, tx);
    changed |= settings_window::poll(s, now, tx);
    changed |= assign_keys::poll(s, tx);
    changed |= shell::poll(s, now, tx);
    changed |= tool_windows::poll(s, now, tx);
    changed |= shell::away::poll(s, tx);
    changed |= editor::poll(s, now, tx);
    changed |= navigation::poll(s);
    changed |= navigation_bar::poll(s);
    changed |= find_in_files::poll(s, now, tx);
    changed |= find_window::poll(s, now, tx);
    changed |= leaving::poll(s, now, tx);
    changed |= palettes::poll(s, now, tx);
    changed |= terminal::poll(s, now, tx);
    changed
}

/// Tells the program when the first frame of the project is drawn. A window that the screen does not draw — covered by
/// others, minimized, on another Space — gets no frame at all: it tells the program [`UNSEEN_AFTER`] after it is hidden.
fn follow_first_frame(s: &mut State, tx: &mut Tx) {
    let Some(project) = &s.project else { return };
    let Some(program) = &project.program else {
        return;
    };
    let seen = (s.has_focus, tx.window_visible());
    if s.on_the_screen.replace(seen) != Some(seen) {
        program.on_the_screen(seen.0, seen.1);
    }
    s.first_frame = match (s.first_frame, tx.window_visible()) {
        (FirstFrame::Told, _) => return,
        (FirstFrame::Drawing, true) => {
            program.first_frame();
            FirstFrame::Told
        }
        (FirstFrame::Waits | FirstFrame::Unseen(_), true) => {
            // A window at rest draws no frame by itself.
            tx.wake_after(Duration::ZERO);
            FirstFrame::Drawing
        }
        (FirstFrame::Unseen(since), false) if since.elapsed() >= UNSEEN_AFTER => {
            program.first_frame();
            FirstFrame::Told
        }
        (FirstFrame::Unseen(since), false) => FirstFrame::Unseen(since),
        (FirstFrame::Waits | FirstFrame::Drawing, false) => {
            let (timer, bell) = (project.runtime.timer(UNSEEN_AFTER), s.bell.clone());
            project.runtime.spawn(Box::pin(async move {
                timer.await;
                bell.ring();
            }));
            FirstFrame::Unseen(Instant::now())
        }
    };
}

/// The theme of the project, or the one of the system when the person chose none, and the appearance of the window that
/// follows it: the system draws the controls of the window, its tabs and its dialogs by the appearance, not by the theme.
fn follow_theme(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut heard = s.theme.as_ref().is_some_and(ThemeChanges::changed);
    heard |= color_schemes::poll(s);
    let system_dark = s.system_dark.get().unwrap_or_default();
    if (heard || system_dark != s.themed_for) && !s.scene_look {
        s.themed_for = system_dark;
        let look = theme::of_window(s);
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

/// The fonts of the code and of the interface follow their settings, in every place that has them (UI-15, U58).
fn follow_font(s: &mut State, tx: &mut Tx) -> bool {
    let heard = s.font.as_ref().is_some_and(fonts::FontChanges::changed);
    let mut changed = false;
    if heard && let Some(project) = &s.project {
        changed |= fonts::choose_dates(&project.settings);
        let font = fonts::CodeFont::read(&project.settings);
        let family = fonts::interface_family(&project.settings);
        s.font_to_put |= font != s.code_font || family != s.interface_family;
        (s.code_font, s.interface_family) = (font, family);
    }
    if std::mem::take(&mut s.font_to_put) {
        fonts::put(&s.interface_family, &s.code_font, tx);
        changed = true;
    }
    // The views of plugins draw with it too: it comes to them with the look of the window, whatever theme gave it.
    if s.look.code_family != s.code_font.family || s.look.code_size != s.code_font.size {
        s.look.code_family.clone_from(&s.code_font.family);
        s.look.code_size = s.code_font.size;
        changed = true;
    }
    changed
}

/// A key the focused element did not take: the palettes and the keymap first.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    projects::on_key(s, event, tx)
        || palettes::on_key(s, event, tx)
        || editor::on_key(s, event, tx)
        || terminal::on_key(s, event, tx)
        || tool_windows::on_key(s, event, tx)
        || shell::on_key(s, event, tx)
        // Cmd+W closes a tab. Where there is none, the system would close the window, and the program with it.
        || matches!(event.key, Key::Command('w'))
}

/// A command of the plugins `ui` and `app` that the window does (`ui.find-action`, `app.open-project`…): the station
/// whose command it is does it. A command that nobody does is refused, and the plugin that ran it hears why.
pub fn run_command(
    s: &mut State,
    command: &str,
    args: Vec<Argument>,
    tx: &mut Tx,
) -> Result<(), ApiError> {
    let args = match projects::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match settings_window::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match schemes::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match view_modes::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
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
    let args = match navigation::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match navigation_bar::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match scratches::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match find_in_files::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match palettes::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    let args = match terminal::run(s, command, args, tx) {
        Done::Did(result) => return result,
        Done::NotMine(args) => args,
    };
    // The program behind the windows: the changes of agents, the tests and the ports of plugins.
    let program = s.program.clone();
    let done = program.and_then(|program| program.run(s, command, &args, tx));
    done.unwrap_or_else(|| Err(done_by_nobody(command, s.project.is_some())))
}

/// What a station did with a command of the window.
pub enum Done {
    Did(Result<(), ApiError>),
    /// Not a command of this station: the arguments go on to the next.
    NotMine(Vec<Argument>),
}

/// The error of a command that nobody in the window did: it needs a project, and the window has none; or it is registered
/// and forgotten here, which `rs13_the_window_does_each_command_that_comes_to_it` finds before a person does.
pub fn done_by_nobody(command: &str, has_a_project: bool) -> ApiError {
    let (message, expected, fix) = match has_a_project {
        true => (
            "no part of the window does the command",
            "a command that the window of a project does",
            "report it as a defect of WebCyclone",
        ),
        false => (
            "the command needs a project, and the window has none",
            "a window with an open project",
            "open a project first",
        ),
    };
    ApiError {
        code: "ui.no-window".into(),
        place: format!("command {command}"),
        message: message.into(),
        expected: expected.into(),
        fix: fix.into(),
        source: None,
    }
}

/// A scene for `--scene`: its name and what it does to the state of the window as it opened.
pub type Scene = (&'static str, fn(&mut State));

/// The scenes of R0: the window as the project opens it, in both themes.
const SCENES: &[Scene] = &[
    ("default", |_| {}),
    ("light", |s| set_dark(s, false)),
    ("dark", |s| set_dark(s, true)),
    // It was the window without the material of the system; every window is now, and scripts/benchmark/r0.txt knows it.
    ("flat", |_| {}),
];

/// The theme of the scene: the built-in theme of that appearance when the project has it, the standard look otherwise.
pub fn set_dark(s: &mut State, dark: bool) {
    s.scene_look = true;
    let id = if dark {
        theme::DARK_THEME
    } else {
        theme::LIGHT_THEME
    };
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
            shell::title_menu::SCENES,
            tool_windows::SCENES,
            editor::SCENES,
            &editor::parts::scenes(),
            editor::views::SCENES,
            palettes::SCENES,
            terminal::SCENES,
            switcher::SCENES,
            projects::SCENES,
            settings_window::SCENES,
            assign_keys::SCENES,
            navigation_bar::SCENES,
            schemes::SCENES,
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
    app_of(state, "WebCyclone".into(), SIZE)
}

/// The options of every window: it is opaque, so neither the desktop nor the state of the window is seen through it.
pub(crate) fn options() -> WindowOptions {
    WindowOptions::default()
}

/// [`app`] of a window with this title and size.
pub(crate) fn app_of(state: State, title: String, size: (f32, f32)) -> App<State> {
    let spec = AppSpec {
        min_size: Some((MIN_SIZE.0.min(size.0), MIN_SIZE.1.min(size.1))),
        scenes: scenes(),
        fonts: fonts::FONTS,
        families: fonts::FAMILIES,
        setup: Some(|s: &mut State, waker| s.bell.connect(waker)),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init(title, size, view)
    };
    title_row(spec.with_state(state))
        .window_options(options())
        .on_focus(|s: &mut State, has_focus, _tx| shell::away::main_seen(s, has_focus))
        // What the input method composes for a caret a native view draws itself, such as the terminal (R2 hosts the
        // views, R5 draws the terminal; docs/decisions/0157).
        .on_ime(tool_windows::ime)
        // Ctrl let go opens the file of the Switcher (UI-3); Cmd held underlines the name a click goes from.
        .on_modifiers(|s: &mut State, mods, tx: &mut Tx| {
            navigation::switcher::modifiers(s, mods, tx);
            editor::clicks::modifiers(s, mods);
        })
        // The documents are saved or asked about before the window loses them.
        .on_close_request(
            |s: &mut State, _tx| match leaving::may_leave(s, After::Close, false) {
                true => {
                    projects::before_closing(s);
                    CloseResponse::Close
                }
                false => CloseResponse::Defer,
            },
        )
        .on_quit_request_with_reason(|s: &mut State, reason, _tx| match may_quit(s, reason) {
            true => QuitResponse::Quit,
            false => QuitResponse::Defer,
        })
        .on_close(|s: &mut State, _tx| {
            shell::away::end(s);
            projects::closed(s);
        })
        .on_quit(|s: &mut State, _tx| leaving::end(s))
        .on_quit_cleanup(leaving::END, |s: &mut State, cleanup, _tx| {
            leaving::wait_for_the_end(s, cleanup);
        })
        // A directory the system opens with the program: `open -a WebCyclone <directory>`, a drop on its icon.
        .on_open_files(|s: &mut State, paths, _tx| projects::opened_by_the_system(s, paths))
        .on_placement(projects::placed)
        // A modifier pressed and released alone reaches the keys: a double tap of Shift is Search Everywhere (R4,
        // docs/decisions/0159).
        .modifier_keys()
}

/// Whether nothing of this window is lost when the program quits now; otherwise the window saves or asks, and asks to quit
/// again.
pub(crate) fn may_quit(s: &mut State, reason: QuitReason) -> bool {
    leaving::may_leave(s, After::Quit, reason == QuitReason::SessionEnd)
}

/// The title row is drawn by the window, with the controls of the system over it (RU-3). On macOS the window is the content
/// up to its top edge (`App::chrome`): the tabs of the system come under the row then, and over it with `App::titlebar`
/// (UI-8, docs/decisions/0164).
#[cfg(target_os = "macos")]
fn title_row(app: App<State>) -> App<State> {
    app.chrome(rune::Chrome {
        full_size_content: true,
        traffic_lights: None,
        drag_regions: true,
    })
}

#[cfg(not(target_os = "macos"))]
fn title_row(app: App<State>) -> App<State> {
    app.titlebar(rune::Titlebar::new(crate::look::TITLE_BAR_HEIGHT))
}

/// The root element of the window: the whole window, its children in a column.
pub fn root() -> El {
    col().key("window").w_full().h_full()
}

/// How long a frame of a headless test is: 60 frames a second.
pub const FRAME: Duration = Duration::from_micros(16_667);

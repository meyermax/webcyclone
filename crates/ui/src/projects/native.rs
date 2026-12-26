//! The windows of the program as windows of the system: one of Rune for each ([`Native`]), the menu of macOS from
//! [`super::menu`], and the part of the program without a window that keeps it alive, hears the Dock and does the menu
//! while no window is in front ([`Host`]).
//!
//! On macOS the windows of the projects are the tabs of one window (UI-8, docs/decisions/0040, 0043): they have one
//! `tabbing_identifier`, and the system puts them together by itself. The window draws its title row under the controls
//! of the system (`App::chrome` instead of `App::titlebar`), so the row of the tabs comes under it and not over it.

use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};

use rune::{
    AnyWindowSpec, App, AppHandle, AppSpec, Cx, Display, MenuItem, RunOptions, Shortcut, Tx,
    WindowHandle, WindowPlacement, WindowSpec, el,
};

use super::{
    Frame, NewWindow, Outside, Program, Setup, Start, WindowKind, Windows, fit, here,
    menu::{self, Act, Item, Of, Place, What},
    plugin,
    session::file::{Rect, WindowPlace},
};
use crate::{look, window::State};

/// What the system puts into one group of tabs.
#[cfg(target_os = "macos")]
const TABS: &str = "dev.webcyclone.projects";
/// The key of the part without a window.
pub(super) const HOST: &str = "host";

/// The windows of the system.
#[derive(Clone, Default)]
struct Native(Rc<RefCell<HashMap<String, Known>>>);

struct Known {
    handle: Option<WindowHandle>,
    app: AppHandle<State>,
}

impl Native {
    /// The specification of a window; its handle is known once it is there.
    fn spec(&self, window: NewWindow) -> WindowSpec<State> {
        let NewWindow {
            key,
            kind,
            state,
            title,
            place,
        } = window;
        let place = place.and_then(|place| frame(&place, &rune::displays()));
        let size = match (kind, place) {
            (WindowKind::Welcome, _) => super::welcome::SIZE,
            (WindowKind::Project, Some((_, size))) => size,
            (WindowKind::Project, None) => crate::window::SIZE,
        };
        let app = crate::window::app_of(state, title, size);
        let app = match place {
            Some((at, _)) => app.logical_position(at),
            None => app.centered(),
        };
        let app = with_tabs(app, kind);
        let known = Known {
            handle: None,
            app: app.handle(),
        };
        self.0.borrow_mut().insert(key.clone(), known);
        let (known, name) = (self.clone(), key.clone());
        WindowSpec::from_app(key, app).on_created(move |handle| {
            if let Some(known) = known.0.borrow_mut().get_mut(&name) {
                known.handle = Some(handle);
            }
        })
    }

    fn handle(&self, key: &str) -> Option<WindowHandle> {
        self.0.borrow().get(key)?.handle.clone()
    }
}

/// The projects are tabs of one window; the window without a project stands alone.
#[cfg(target_os = "macos")]
fn with_tabs(app: App<State>, kind: WindowKind) -> App<State> {
    use rune::{MacTabbingMode, MacWindowOptions};
    let mode = match kind {
        WindowKind::Project => MacTabbingMode::Preferred,
        WindowKind::Welcome => MacTabbingMode::Disallowed,
    };
    app.macos_window(
        MacWindowOptions::default()
            .tabbing_identifier(TABS)
            .tabbing_mode(mode),
    )
}

#[cfg(not(target_os = "macos"))]
fn with_tabs(app: App<State>, _kind: WindowKind) -> App<State> {
    app
}

impl Windows for Native {
    fn open(&self, window: NewWindow) {
        let key = window.key.clone();
        let handle = rune::open_window(self.spec(window));
        if let Some(known) = self.0.borrow_mut().get_mut(&key) {
            known.handle = Some(handle);
        }
    }

    fn close(&self, key: &str) {
        let known = self.0.borrow_mut().remove(key);
        if let Some(handle) = known.and_then(|known| known.handle) {
            handle.close();
        }
    }

    fn forget(&self, key: &str) {
        self.0.borrow_mut().remove(key);
    }

    fn focus(&self, key: &str) {
        if let Some(handle) = self.handle(key) {
            handle.show();
            handle.focus();
        }
    }

    fn frame(&self, key: &str) -> Option<Frame> {
        let placement = self.handle(key)?.placement()?;
        let bounds = bounds(&placement);
        Some(Frame {
            bounds: [bounds.x, bounds.y, bounds.width, bounds.height],
            place: place_of(&placement, &rune::displays()),
        })
    }

    fn has_tabs(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn set_menu(&self, key: &str, items: Vec<Item>) {
        if let Some(known) = self.0.borrow().get(key) {
            let run = |chosen: Chosen| {
                move |s: &mut State, tx: &mut Tx| match &chosen {
                    Chosen::Command(command) => here::run_from_the_menu(s, command, tx),
                    Chosen::Project(root) => {
                        if let Some(program) = &s.projects.program {
                            program.open_directory(root.clone());
                        }
                    }
                }
            };
            // Where the system has no such menu nothing shows it.
            let handle = known.handle.clone();
            let _ = known.app.set_menu(of_the_system(items, run, handle));
        }
    }

    fn is_full_screen(&self, key: &str) -> bool {
        let placement = self.handle(key).and_then(|handle| handle.placement());
        placement.is_some_and(|placement| placement.full_screen)
    }
}

/// What an item does when the person chooses it.
#[derive(Clone)]
enum Chosen {
    Command(String),
    /// Opens the project, or brings it to the front.
    Project(PathBuf),
}

/// The items of the system. A key goes to the window first (`keys_first`): the keymap decides what it does there, and
/// the item only shows it.
fn of_the_system<S: 'static, F>(
    items: Vec<Item>,
    run: impl Fn(Chosen) -> F,
    window: Option<WindowHandle>,
) -> Vec<MenuItem<S>>
where
    F: Fn(&mut S, &mut Tx) + Send + Sync + 'static,
{
    let items = items.into_iter().map(|Item { place, what }| {
        let made = made(what, id_of(place), &run, window.as_ref());
        match place {
            Place::Application => made,
            // After what Rune puts there itself.
            Place::Dock => made.dock(),
            Place::Edit => made.menu("Edit").after("selectAll:"),
            Place::Window => made.menu("Window").after("performZoom:"),
            place => made.menu(id_of(place)),
        }
    });
    items.collect()
}

/// What the system calls a menu; Rune finds the ones that are there by it.
pub(super) fn id_of(place: Place) -> &'static str {
    match place {
        Place::Application => "Application",
        Place::File => "File",
        Place::Edit => "Edit",
        Place::View => "View",
        Place::Navigate => "Navigate",
        Place::Code => "Code",
        Place::Refactor => "Refactor",
        Place::Run => "Run",
        Place::Tools => "Tools",
        Place::Git => "Git",
        Place::Window => "Window",
        Place::Help => "Help",
        Place::Dock => "Dock",
    }
}

/// An item in the menu `inside`: a command may be in two menus, and an id is of one item.
fn made<S: 'static, F>(
    what: What,
    inside: &str,
    run: &impl Fn(Chosen) -> F,
    window: Option<&WindowHandle>,
) -> MenuItem<S>
where
    F: Fn(&mut S, &mut Tx) + Send + Sync + 'static,
{
    match what {
        What::Line => MenuItem::separator(),
        What::Command {
            id,
            title,
            keys,
            is_enabled,
            is_on,
        } => {
            let made = MenuItem::with_action(title, run(Chosen::Command(id.clone())))
                .id(format!("{inside}/{id}"))
                .enabled(is_enabled);
            let made = match is_on {
                Some(is_on) => made.checked(is_on),
                None => made,
            };
            let shortcut = keys.and_then(|keys| keys.to_string().parse::<Shortcut>().ok());
            match shortcut {
                Some(shortcut) => made.key_equivalent(shortcut).keys_first(),
                None => made,
            }
        }
        What::OfWindow {
            act,
            title,
            is_enabled,
        } => {
            let window = window.cloned();
            let made = MenuItem::with_action(title, move |_: &mut S, tx: &mut Tx| match act {
                Act::FullScreen => tx.toggle_full_screen(),
                Act::TabBar => drop(window.as_ref().map(WindowHandle::toggle_tab_bar)),
                // Nothing to merge is no error.
                Act::MergeAll => drop(window.as_ref().map(WindowHandle::merge_all_windows)),
            });
            made.id(act.id()).enabled(is_enabled)
        }
        What::Project { root, title } => {
            let id = format!("{inside}/{}", root.display());
            MenuItem::with_action(title, run(Chosen::Project(root))).id(id)
        }
        What::Under { title, items } => {
            let id = format!("{inside}/{title}");
            let items: Vec<_> = items
                .into_iter()
                .map(|item| made(item, &id, run, window))
                .collect();
            MenuItem::submenu(title, items).id(id)
        }
    }
}

/// The part of the program without a window: it hears what the windows do not, and does the jobs of the program that are
/// about none of them (`crate::jobs`).
struct Host {
    program: Program,
    /// What the jobs run with: a window without a project, which nobody sees.
    state: State,
    /// The menu while no window is in front, and the recent projects it has.
    menu: Rc<OnceCell<AppHandle<Host>>>,
    recent: Vec<PathBuf>,
}

/// How often the part without a window looks whether the program has any left, where the system does not keep a program
/// without windows.
#[cfg(not(target_os = "macos"))]
const LOOKS: std::time::Duration = std::time::Duration::from_millis(200);

fn host(program: &Program) -> App<Host> {
    // Its jobs open projects and files too, when no window is there (U20).
    let here = here::Here::new(program.clone(), HOST, WindowKind::Welcome);
    let mut state = State::without_project(Some(here));
    state.program = program.0.behind.clone();
    let menu = Rc::<OnceCell<_>>::default();
    let state = Host {
        program: program.clone(),
        state,
        menu: menu.clone(),
        recent: Vec::new(),
    };
    program.0.rings.add(HOST, state.state.bell.clone());
    let spec = AppSpec {
        setup: Some(|s: &mut Host, waker| s.state.bell.connect(waker)),
        poll: Some(|s: &mut Host, _now, tx: &mut Tx| {
            s.program.hear();
            s.program.do_jobs(&mut s.state, tx);
            follow_recent(s);
            ends_without_windows(s, tx);
            false
        }),
        ..AppSpec::without_init("WebCyclone", (1., 1.), |_: &Host, _: &mut Cx<Host>| el())
    };
    let app = spec
        .with_state(state)
        .windowless()
        .on_reopen(|s: &mut Host, has_windows, _tx| {
            if !has_windows {
                s.program.reopen();
            }
            true
        })
        .on_open_files(|s: &mut Host, paths, _tx| open_all(&s.program, paths));
    let _ = menu.set(app.handle());
    let mut app = app;
    for item in without_a_window(program, &[]) {
        app = app.menu_item(item);
    }
    app
}

/// The menu while no window is in front, with these of the recent projects.
fn without_a_window(program: &Program, recent: &[PathBuf]) -> Vec<MenuItem<Host>> {
    let process = program.process();
    let items = menu::items(&menu::Facts {
        of: Of::Nothing,
        is_full_screen: false,
        has_others: false,
        keymap: &process.keymap.keymap(),
        registry: &process.registry,
        context: &webcyclone_core::ContextKeys::default(),
        marks: &HashMap::new(),
        recent,
        own: &crate::own_menus::Own::default(),
    });
    let run = |chosen: Chosen| {
        move |s: &mut Host, tx: &mut Tx| match &chosen {
            Chosen::Command(command) if command == plugin::OPEN => {
                super::single::ask(Some(s.program.clone()), tx);
            }
            Chosen::Command(command) if command == plugin::OPEN_PROJECT => {
                here::ask_for_directory(Some(s.program.clone()), tx);
            }
            Chosen::Command(command) => s.program.run_without_window(command),
            Chosen::Project(root) => s.program.open_directory(root.clone()),
        }
    };
    of_the_system(items, run, None)
}

/// The recent projects are read later than the program starts, and are others with each one that opens.
fn follow_recent(s: &mut Host) {
    let (recent, _) = s.program.recent();
    if s.recent == recent {
        return;
    }
    if let Some(menu) = s.menu.get() {
        // Where the system has no such menu nothing shows it.
        let _ = menu.set_menu(without_a_window(&s.program, &recent));
    }
    s.recent = recent;
}

/// On macOS a program without windows goes on, elsewhere it ends with the last of them.
#[cfg(not(target_os = "macos"))]
fn ends_without_windows(s: &mut Host, tx: &mut Tx) {
    match s.program.has_windows() {
        true => tx.wake_after(LOOKS),
        false => tx.request_quit(),
    }
}

#[cfg(target_os = "macos")]
fn ends_without_windows(_s: &mut Host, _tx: &mut Tx) {}

/// The system opens files with the program (`open -a WebCyclone <path>`, a drop on its icon): each directory is a
/// project (UI-8), and a file opens in the one that has it (U20), else by itself (U23).
pub(crate) fn open_all(program: &Program, paths: &[PathBuf]) {
    let paths = paths.iter().cloned();
    program.open_from_outside(paths.map(Outside::single).collect());
}

/// Runs the program with its windows until it quits. `rune`: the arguments for the tools of Rune (`--scene`,
/// `--snap`…); a run with any has the named project only, and leaves the set of the last run alone. The ones Rune does
/// not know go to `refuse` before anything of the program starts: Rune itself passes them over (docs/decisions/0171).
pub fn run(
    setup: Setup,
    named: Option<PathBuf>,
    rune: Vec<String>,
    refuse: fn(unknown: &[String]) -> !,
) {
    let is_tool = !rune.is_empty();
    rune::run_windows_with_args(RunOptions::default(), rune, move |_: &[Display]| {
        let unknown = rune::extra_args();
        if !unknown.is_empty() {
            refuse(unknown);
        }
        let native = Native::default();
        let program = Program::new(setup, native.clone());
        let start = Start {
            named,
            remembers: !is_tool,
        };
        let mut specs: Vec<AnyWindowSpec> = Vec::new();
        for window in program.start(start) {
            specs.push(native.spec(window).boxed());
        }
        if !is_tool {
            // After the windows: the tools of Rune take the first one.
            specs.push(WindowSpec::from_app(HOST, host(&program)).boxed());
        }
        specs
    });
}

// Where a window is.

/// A display as far as the places of the windows need it, in points.
#[derive(Clone, Debug, PartialEq)]
struct Screen {
    /// What the system calls it: Rune gives no id that lasts between two starts.
    name: String,
    /// In the space of all the displays.
    bounds: Rect,
    work_area: Rect,
    is_primary: bool,
}

fn screens(displays: &[Display]) -> Vec<Screen> {
    let screens = displays.iter().map(|display| {
        let points = |((x, y), (width, height)): ((i32, i32), (u32, u32))| {
            let scale = display.scale as f32;
            Rect::new(
                x as f32 / scale,
                y as f32 / scale,
                width as f32 / scale,
                height as f32 / scale,
            )
        };
        Screen {
            name: display.name.clone().unwrap_or_default(),
            bounds: points((display.position, display.size)),
            work_area: points(display.work_area()),
            is_primary: display.primary,
        }
    });
    screens.collect()
}

/// Where a window is, for the next run: relative to its display. `None`: it is not as the person placed it — it fills
/// the screen or is hidden —, or it is on no display.
fn place_of(placement: &WindowPlacement, displays: &[Display]) -> Option<WindowPlace> {
    if placement.maximized || placement.minimized || placement.full_screen {
        return None;
    }
    place_on(bounds(placement), &screens(displays))
}

/// The left and the top edge, the width and the height of a window that stands as the person placed it: one that fills the
/// screen or is hidden does not.
pub(crate) fn stands_at(placement: &WindowPlacement) -> Option<[f32; 4]> {
    let is_placed = !(placement.maximized || placement.minimized || placement.full_screen);
    let bounds = bounds(placement);
    is_placed.then_some([bounds.x, bounds.y, bounds.width, bounds.height])
}

/// These bounds on the display with their middle, whole; `None`: there is no such display now.
pub(crate) fn on_a_display(bounds: [f32; 4]) -> Option<[f32; 4]> {
    on_a_screen(bounds, &screens(&rune::displays()))
}

fn on_a_screen([x, y, width, height]: [f32; 4], screens: &[Screen]) -> Option<[f32; 4]> {
    let middle = (x + width / 2., y + height / 2.);
    let screen = screens.iter().find(|screen| {
        let Rect {
            x,
            y,
            width,
            height,
        } = screen.bounds;
        (x..x + width).contains(&middle.0) && (y..y + height).contains(&middle.1)
    })?;
    let fitting = fit(Rect::new(x, y, width, height), screen.work_area);
    Some([fitting.x, fitting.y, fitting.width, fitting.height])
}

fn bounds(placement: &WindowPlacement) -> Rect {
    let (x, y) = placement.logical_position();
    let (width, height) = placement.logical_content_size();
    Rect::new(x as f32, y as f32, width, height)
}

/// The place of a window with these bounds of its content: the display with its middle, else the nearest corner of none.
/// The file has the height without the title row, as `main` writes it: a window of GPUI had the row of the system.
fn place_on(bounds: Rect, screens: &[Screen]) -> Option<WindowPlace> {
    let middle = (bounds.x + bounds.width / 2., bounds.y + bounds.height / 2.);
    let has = |area: &Rect| {
        (area.x..area.x + area.width).contains(&middle.0)
            && (area.y..area.y + area.height).contains(&middle.1)
    };
    let screen = screens.iter().find(|screen| has(&screen.bounds))?;
    Some(WindowPlace {
        bounds: Rect::new(
            bounds.x - screen.bounds.x,
            bounds.y - screen.bounds.y,
            bounds.width,
            bounds.height - look::TITLE_BAR_HEIGHT,
        ),
        display: Some(screen.name.clone()).filter(|name| !name.is_empty()),
    })
}

/// Where a window that was at `place` opens: whole on its display, or on the main one when that is not there.
fn frame(place: &WindowPlace, displays: &[Display]) -> Option<((f64, f64), (f32, f32))> {
    frame_on(place, &screens(displays)).map(|frame| {
        (
            (f64::from(frame.x), f64::from(frame.y)),
            (frame.width, frame.height),
        )
    })
}

fn frame_on(place: &WindowPlace, screens: &[Screen]) -> Option<Rect> {
    let known = |screen: &&Screen| place.display.as_deref() == Some(screen.name.as_str());
    let screen = screens
        .iter()
        .find(known)
        .or_else(|| screens.iter().find(|screen| screen.is_primary))
        .or_else(|| screens.first())?;
    let bounds = Rect::new(
        place.bounds.x + screen.bounds.x,
        place.bounds.y + screen.bounds.y,
        place.bounds.width.max(crate::window::MIN_SIZE.0),
        (place.bounds.height + look::TITLE_BAR_HEIGHT).max(crate::window::MIN_SIZE.1),
    );
    Some(fit(bounds, screen.work_area))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: f32, is_primary: bool) -> Screen {
        Screen {
            name: name.into(),
            bounds: Rect::new(x, 0., 1440., 900.),
            work_area: Rect::new(x, 25., 1440., 800.),
            is_primary,
        }
    }

    /// REL-3 (docs/decisions/0041): a window opens where it was, on the display where it was; on the main one when that
    /// is away, and whole there whatever its size was.
    #[test]
    fn rs3_rel3_a_window_opens_whole_on_the_display_where_it_was() {
        let both = [screen("Built-in", 0., true), screen("Desk", 1440., false)];
        let bounds = Rect::new(1540., 60., 1000., 700.);
        let place = place_on(bounds, &both).unwrap();
        assert_eq!(place.display.as_deref(), Some("Desk"));
        assert_eq!(place.bounds, Rect::new(100., 60., 1000., 668.));
        assert_eq!(frame_on(&place, &both), Some(bounds));
        // The display is away: the same place on the main one.
        let alone = &both[..1];
        let there = Rect::new(100., 60., 1000., 700.);
        assert_eq!(frame_on(&place, alone), Some(there));
        // Bigger than the display, and past its edge.
        let mut place = place;
        place.bounds = Rect::new(1300., 700., 4000., 3000.);
        let whole = Rect::new(1440., 25., 1440., 800.);
        assert_eq!(frame_on(&place, &both), Some(whole));
        // Never smaller than a window can be.
        place.bounds = Rect::new(0., 25., 10., 10.);
        let least = frame_on(&place, &both).unwrap();
        assert_eq!((least.width, least.height), crate::window::MIN_SIZE);
        assert_eq!(place_on(Rect::new(9000., 0., 10., 10.), &both), None);
        assert_eq!(frame_on(&place, &[]), None);
    }
}

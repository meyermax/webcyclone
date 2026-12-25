//! What the window does for the native views of plugins (`webcyclone_view_api::ViewHost`; station S2,
//! docs/decisions/0163): the pictures, the colors of the code, the keys of a command, running a command as the person
//! does, the text of a field and a menu. One for the window; every view gets it with its own place ([`Host::of_view`])
//! once it is made ([`super::native::ViewMaker`]).

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use rune::{Color, EditLens, El, Tx, TxHandler};
use webcyclone_core::{KeymapStore, Runtime, SettingsStore, api::icons::Icon, documents::disk};
use webcyclone_view_api::{CodeColors, FileRead, Glyph, Look, MenuLine, ViewHost};

use super::{dropped, native, shown_keys};
use crate::{
    bell::Bell,
    editor::{code, spelling},
    icons,
    project::Project,
    scroll_bars,
    window::State,
};

/// The host of the views of a window.
pub(crate) struct Host {
    keymap: KeymapStore,
    /// The commands the views asked for since the last frame.
    wanted: RefCell<Vec<WantedCommand>>,
    /// The menus the views asked for since the last frame.
    menus: RefCell<Vec<WantedMenu>>,
    /// The place of a view that the pointer is over with files.
    aim: dropped::Aim,
    bell: Bell,
    /// Whether the fields with a text for people have their typos marked (L31).
    settings: SettingsStore,
    /// Where the files of the project are, and what reads them.
    root: PathBuf,
    runtime: Arc<dyn Runtime>,
}

/// A command that a view asked for: a press of its button.
pub(crate) struct WantedCommand {
    /// The contribution of the view, and what its tab was opened with.
    pub(crate) view: String,
    pub(crate) key: String,
    pub(crate) command: String,
    /// The frames it waited for the focus to come into the view.
    pub(crate) waited: u8,
}

/// A menu that a view asked for.
pub(crate) struct WantedMenu {
    /// The tool window of the view, or the `editor-view` with what its tab was opened with.
    pub(crate) window: String,
    pub(crate) key: String,
    pub(crate) at: (f32, f32),
    pub(crate) lines: Vec<MenuLine>,
    /// The frames it waited for the focus to come into the view.
    pub(crate) waited: u8,
}

impl Host {
    pub(crate) fn of(project: &Project, bell: &Bell) -> Rc<Self> {
        Rc::new(Self {
            keymap: project.keymap.clone(),
            wanted: RefCell::default(),
            menus: RefCell::default(),
            aim: dropped::Aim::default(),
            bell: bell.clone(),
            settings: project.settings.clone(),
            root: project.root.clone(),
            runtime: project.runtime.clone(),
        })
    }

    /// The commands the views asked for, once: the window runs each in its view.
    pub(crate) fn take_commands(&self, is_here: impl Fn(&str) -> bool) -> Vec<WantedCommand> {
        let wanted = self.wanted.take().into_iter();
        let (here, elsewhere) = wanted.partition(|wanted| is_here(&wanted.view));
        *self.wanted.borrow_mut() = elsewhere;
        here
    }

    /// The command waits for the next frame: the focus is not in its view yet.
    pub(crate) fn wait(&self, command: WantedCommand) {
        let waited = command.waited + 1;
        self.wanted
            .borrow_mut()
            .push(WantedCommand { waited, ..command });
        self.bell.ring();
    }

    /// The menus the views asked for, once.
    pub(crate) fn take_menus(&self, is_here: impl Fn(&str) -> bool) -> Vec<WantedMenu> {
        let wanted = self.menus.take().into_iter();
        let (here, elsewhere) = wanted.partition(|wanted| is_here(&wanted.window));
        *self.menus.borrow_mut() = elsewhere;
        here
    }

    /// The menu waits for the next frame: the focus is not in its view yet.
    pub(crate) fn wait_with_menu(&self, menu: WantedMenu) {
        let waited = menu.waited + 1;
        self.menus.borrow_mut().push(WantedMenu { waited, ..menu });
        self.bell.ring();
    }

    /// The host as the view of the contribution `view` sees it; `key` is what the tab of an editor view was opened with,
    /// empty for a tool window.
    pub(crate) fn of_view(self: &Rc<Self>, view: &str, key: &str) -> Rc<dyn ViewHost> {
        Rc::new(OfView {
            host: self.clone(),
            view: view.to_owned(),
            key: key.to_owned(),
        })
    }
}

/// The host of one view: it knows which one it is.
struct OfView {
    host: Rc<Host>,
    view: String,
    key: String,
}

impl ViewHost for OfView {
    fn icon(&self, icon: &Icon, size: f32, dark: bool, tint: Option<Color>) -> El {
        icons::picture(icon).element(dark, size, tint)
    }

    fn glyph(&self, glyph: Glyph, size: f32, dark: bool, tint: Option<Color>) -> El {
        icons::glyph(glyph).element(dark, size, tint)
    }

    fn run(&self, command: &str) {
        self.host.wanted.borrow_mut().push(WantedCommand {
            view: self.view.clone(),
            key: self.key.clone(),
            command: command.to_owned(),
            waited: 0,
        });
        // The next frame polls the window, which takes the command.
        self.host.bell.ring();
    }

    fn shortcut(&self, command: &str) -> Option<String> {
        let keymap = self.host.keymap.keymap();
        keymap.shortcuts(command).first().map(shown_keys)
    }

    fn code_colors(&self) -> CodeColors {
        code::code_colors()
    }

    fn field(&self, key: &str, input: El) -> El {
        let of = |field: &str| (self.view.clone(), self.key.clone(), field.to_owned());
        let (lens, changed) = (of(key), of(key));
        let lens = rune::edit_access_opt(move |s: &mut State| {
            let (view, key, field) = &lens;
            native::view_of(s, view, key)?.field(field)
        });
        let typed = move |s: &mut State, _tx: &mut Tx| {
            let (view, key, field) = &changed;
            if let Some(view) = native::view_of(s, view, key) {
                let _ = catch_unwind(AssertUnwindSafe(|| view.typed(field)));
            }
        };
        input
            .spellcheck(spelling::is_for_people(&self.host.settings, key))
            .on_edit_handler(EditLens::new_opt(lens))
            .on_input_change_handler(TxHandler::new(typed))
    }

    fn scroll_bar(&self, viewport: El, sideways: bool, look: &Look) -> El {
        match sideways {
            true => scroll_bars::both(viewport, 0., look),
            false => scroll_bars::down(viewport, look),
        }
    }

    fn takes_files(&self, key: &str, place: El, look: &Look) -> El {
        let of = dropped::Place {
            view: self.view.clone(),
            key: self.key.clone(),
            name: key.to_owned(),
        };
        dropped::takes_files(&self.host.aim, of, place, look)
    }

    fn open_menu(&self, at: (f32, f32), lines: Vec<MenuLine>) {
        let menu = WantedMenu {
            window: self.view.clone(),
            key: self.key.clone(),
            at,
            lines,
            waited: 0,
        };
        self.host.menus.borrow_mut().push(menu);
        self.host.bell.ring();
    }

    fn read_file(&self, path: &str, done: FileRead) {
        let (file, name) = (self.host.root.join(path), path.to_owned());
        self.host.runtime.spawn(Box::pin(async move {
            let read = disk::read_bytes(&file, &name);
            done(read.map(|(bytes, _)| bytes).map_err(|error| error.message));
        }));
    }
}

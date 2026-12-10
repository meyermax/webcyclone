//! The settings window (UI-6) with the keymap in it (UI-1).
//!
//! The settings come from the registry: a page per plugin that has settings, named by its `name-key`, a
//! field per setting by its kind and choices. A change is written into the settings file as text, with its
//! comments and order (`SettingsStore::set` and `reset`). The page of the keymap lists the bindings in
//! force with their conflicts and clashes; the keymap is edited as a text file, the window opens it.
//!
//! The window is a dialog of the main window, like Find Action: it opens and closes with the keyboard and
//! gives the focus back. It does not wait for the disk (AR-4): the stores answer from memory, the files
//! are read and written by their tasks.

mod fields;
mod keymap_page;
mod view;

use std::{path::Path, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Focusable as _, ParentElement as _, Styled as _, WeakEntity, Window,
    WindowId,
    component::{WindowExt as _, dialog::DialogEntrance},
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, KeymapStore, Registry, SettingsLayer, SettingsStore, api::errors::ApiError, writes,
};

use crate::{
    Messages,
    commands::{CommandRunner, add_window_command},
    per_window,
    plugin::{FIND_ACTION, OPEN_KEYMAP_FILE, OPEN_SETTINGS, OPEN_SETTINGS_FILE},
};

pub use view::{Page, SettingsView};

/// Element id of the settings window.
pub const SETTINGS_WINDOW_ID: &str = "settings-window";
/// Element id of the field that searches the settings.
pub const SETTINGS_SEARCH_ID: &str = "settings-search";
/// Element id of the field that searches the keymap.
pub const KEYMAP_SEARCH_ID: &str = "keymap-search";
/// Element id of an entry of the list of pages; the label is the name of the page.
pub const SETTINGS_PAGE_ID: &str = "settings-page";
/// Element id of the list of pages, which the keyboard goes through.
pub const SETTINGS_PAGES_ID: &str = "settings-pages";
/// Element id of what the entry of the keymap says is wrong with it: the label is the text.
pub const KEYMAP_CONFLICTS_ID: &str = "keymap-conflicts";
/// Element id of the row of a setting; the label is its key.
pub const SETTING_ID: &str = "setting";
/// Element id of the button that resets a setting, inside its row.
pub const SETTING_RESET_ID: &str = "setting-reset";
/// Element id of the field of a setting, inside its row.
pub const SETTING_FIELD_ID: &str = "setting-field";
/// Element id of the row of a binding of the keymap; the label is the action, the value the keys.
pub const KEYMAP_ROW_ID: &str = "keymap-row";
/// Element id of what is wrong with a file of the user.
pub const SETTINGS_PROBLEM_ID: &str = "settings-problem";

/// The width of the window, as the dialog is.
const WIDTH: f32 = 960.;

/// Opens a file of the user for editing.
pub type OpenFile = Rc<dyn Fn(&Path, &mut Window, &mut App)>;

/// What the window works with.
#[derive(Clone)]
pub struct SettingsWindowServices {
    pub registry: Registry,
    pub settings: SettingsStore,
    pub keymap: KeymapStore,
    pub runner: CommandRunner,
    pub messages: Messages,
    /// Opens a file of the user: the editor of the system now; the one of the application once it opens
    /// files outside of the project (docs/decisions/0026).
    pub open_file: OpenFile,
}

/// The services of the settings window of a project and the view over its window, while it is open. The
/// values of the user are the same file for every project; the values of the project and the pages of its
/// plugins are its own (UI-8, docs/decisions/0038).
struct SettingsWindow {
    services: SettingsWindowServices,
    open: Option<WeakEntity<SettingsView>>,
}

/// Adds what the commands of the settings window do in the window of a project, with its services. Call
/// after [`commands::connect_window`](crate::commands::connect_window).
pub fn init(window: WindowId, services: SettingsWindowServices, cx: &mut App) {
    let settings_window = SettingsWindow {
        services,
        open: None,
    };
    per_window::insert(window, settings_window, cx);
    add_window_command(
        window,
        OPEN_SETTINGS,
        |_, window, cx| {
            open(window, cx);
            Ok(())
        },
        cx,
    );
    add_window_command(
        window,
        OPEN_KEYMAP_FILE,
        |_, window, cx| open_file_of_user(UserFile::Keymap, window, cx),
        cx,
    );
    add_window_command(
        window,
        OPEN_SETTINGS_FILE,
        |_, window, cx| open_file_of_user(UserFile::Settings, window, cx),
        cx,
    );
}

/// Opens the settings window over a window, or brings the focus back to it.
pub fn open(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let Some(settings_window) = per_window::get::<SettingsWindow>(id, cx) else {
        return; // before `init`
    };
    if let Some(view) = settings_window.open.as_ref().and_then(WeakEntity::upgrade) {
        let focus = view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        return;
    }
    let services = settings_window.services.clone();
    let view = cx.new(|cx| SettingsView::new(services, window, cx));
    if let Some(settings_window) = per_window::get_mut::<SettingsWindow>(id, cx) {
        settings_window.open = Some(view.downgrade());
    }
    let content = view.clone();
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .w(px(WIDTH))
            .p_0()
            // It comes and goes at once, as the palette does.
            .entrance(DialogEntrance::None)
            .on_close(move |_, _, cx| {
                if let Some(settings_window) = per_window::get_mut::<SettingsWindow>(id, cx) {
                    settings_window.open = None;
                }
            })
            .child(content.clone())
    });
    let focus = view.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

/// The view of the settings window that is open over a window.
pub fn settings_view(window: &Window, cx: &App) -> Option<gpui_kit::Entity<SettingsView>> {
    let id = window.window_handle().window_id();
    let settings_window = per_window::get::<SettingsWindow>(id, cx)?;
    settings_window.open.as_ref().and_then(WeakEntity::upgrade)
}

#[derive(Clone, Copy)]
enum UserFile {
    Keymap,
    Settings,
}

/// Opens the keymap file or the settings file of the user. A file that is not there yet is made first, with
/// comments that say what can be written in it; that waits for the disk, so it is done by a task.
fn open_file_of_user(file: UserFile, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
    let id = window.window_handle().window_id();
    let Some(settings_window) = per_window::get::<SettingsWindow>(id, cx) else {
        return Ok(()); // before `init`
    };
    let services = settings_window.services.clone();
    let path = match file {
        UserFile::Keymap => services.keymap.user_file().map(Path::to_owned),
        UserFile::Settings => services.settings.file(SettingsLayer::User),
    };
    let Some(path) = path else {
        return Err(ErrorCode::SettingsNoFile.error(
            "the files of the user",
            "there is no place for the files of the user",
            "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
            "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
        ));
    };
    let template = match file {
        UserFile::Keymap => keymap_template(&services.keymap),
        UserFile::Settings => t!("settings_window.settings_template").into_owned(),
    };
    let made = {
        let path = path.clone();
        cx.background_spawn(async move { make_file(&path, template).await })
    };
    window
        .spawn(cx, async move |cx| {
            let made = made.await;
            let _ = cx.update(|window, cx| match made {
                Ok(()) => (services.open_file)(&path, window, cx),
                Err(error) => services.messages.command_failed(error),
            });
        })
        .detach();
    Ok(())
}

/// The text of a new keymap file: the example has the keys of Find Action on this platform.
fn keymap_template(keymap: &KeymapStore) -> String {
    let keymap = keymap.keymap();
    let keys = keymap.shortcuts(FIND_ACTION).first();
    let keys = keys.map_or_else(|| "ctrl-shift-a".to_owned(), ToString::to_string);
    t!("settings_window.keymap_template", keys = keys).into_owned()
}

/// Makes a file with its directories unless there is one. Waits for the disk. Tried once: the person waits for the file
/// to open (docs/decisions/0114).
async fn make_file(path: &Path, text: String) -> Result<(), ApiError> {
    let file = path.to_owned();
    let made = writes::write(
        path,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Once,
        None,
        move || {
            let made = make_now(&file, &text);
            made.map_err(|error| writes::failed_to_write(writes::Place::Data, &file, error))
        },
    );
    made.await.map_err(|error| {
        let fix = match writes::Failure::found_in(&error) {
            Some(writes::Failure::RefusedToProcess) => writes::refused_once_fix(
                "open the file again in a minute",
                "quit WebCyclone, start it again and open the file again",
            ),
            _ => "allow to write the directory, or make the file yourself".to_owned(),
        };
        ErrorCode::SettingsUnwritableFile.error(
            format!("file {}", path.display()),
            format!("cannot make the file: {error}"),
            "a directory where the file can be made",
            fix,
        )
    })
}

/// One try of [`make_file`].
fn make_now(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        writes::create_dir_all(directory, None)?;
    }
    match writes::create_new(path) {
        Ok(mut created) => {
            std::io::Write::write_all(&mut created, text.as_bytes())?;
            writes::wrote(writes::Place::Data);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

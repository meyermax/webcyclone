//! Search Everywhere (NAV-6) and Find in Files (NAV-7): palettes of the core over the sources of plugins
//! (PL-10). The sources answer through `SearchResults` of the core; what is drawn and what a result opens is
//! here. Why it is made this way: `docs/decisions/0028`.
//!
//! The commands are commands of the core (docs/decisions/0022): they open the palette in the same keystroke,
//! so what is typed right after the keys is the query.
//!
//! Find in Files is a window over the main window that the mouse moves by its top row, and its lines go on to the
//! tool window Find with Open in Find Window (UI-21, docs/decisions/0145).

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Context, Pixels, Window, WindowId, px};
use webcyclone_core::{
    SearchResults,
    api::{
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        documents::Documents,
        errors::ApiError,
        manifest::Contribution,
        notifications::{Notification, Notifications as _},
        search::SearchResult,
        values::{Value, ValueKind},
    },
};

mod everywhere;
mod in_files;
mod label;
mod live;
mod open;
mod preview;

pub use everywhere::{SEARCH_EVERYWHERE_ID, SEARCH_NOTE_ID, SEARCH_TAB_ID, Tab};
pub use in_files::{
    DIRECTORY_ID, FIND_IN_FILES_ID, IN_DIRECTORY_ID, IN_PROJECT_ID, LINE_PLACE_ID, LINES_ID,
    MASK_ID, MASK_ON_ID, MATCH_CASE_ID, OPEN_IN_FIND_WINDOW_ID, QUERY_ID, REGULAR_EXPRESSION_ID,
    STATUS_ID, Scope, TOP_ROW_ID, WHOLE_WORD_ID,
};
pub use preview::{PREVIEW_ID, PREVIEW_TITLE_ID};

use crate::{
    commands::{add_window_command, context_keys},
    main_window::MainWindow,
};
use everywhere::SearchEverywhere;
pub(crate) use in_files::FindInFiles;

/// Command that opens Search Everywhere on the tab with everything.
pub const SEARCH_EVERYWHERE: &str = "ui.search-everywhere";
/// The same on the tab of files.
pub const GO_TO_FILE: &str = "ui.go-to-file";
/// The same on the tab of symbols.
pub const GO_TO_SYMBOL: &str = "ui.go-to-symbol";
/// Command that opens Find in Files.
pub const FIND_IN_FILES: &str = "ui.find-in-files";
/// Command that shows what Find in Files found in the tool window Find and closes Find in Files (UI-21).
pub const OPEN_IN_FIND_WINDOW: &str = "ui.open-in-find-window";
/// The notification of the plugin `ui` when Open in Find Window has no search to show: Find in Files has not
/// looked for anything in this window yet.
pub const NOTHING_FOR_FIND_WINDOW: &str = "ui.nothing-for-find-window";

/// The commands and the keys of their titles in the string resources of the plugin `ui`.
const COMMANDS: [(&str, &str); 5] = [
    (SEARCH_EVERYWHERE, "commands.search_everywhere"),
    (GO_TO_FILE, "commands.go_to_file"),
    (GO_TO_SYMBOL, "commands.go_to_symbol"),
    (FIND_IN_FILES, "commands.find_in_files"),
    (OPEN_IN_FIND_WINDOW, "commands.open_in_find_window"),
];

const EVERYWHERE_WIDTH: Pixels = px(720.);

/// What the palettes of search of a window work with: the ones of its project. The application connects them
/// to the window ([`MainWindow::connect_search`]); without them the palettes show the actions only.
#[derive(Clone)]
pub struct SearchServices {
    pub search: SearchResults,
    /// The texts for the preview: the ones the sources searched, with what is not saved.
    pub documents: Arc<dyn Documents>,
    /// The tool window that keeps what Find in Files found (Open in Find Window); without it the command says
    /// that this build has no such window.
    pub find_window: Option<Arc<dyn FindWindow>>,
}

/// The tool window Find: what Find in Files found goes there to stay (UI-21, docs/decisions/0145). The window is
/// the editor's, as the one of Find Usages (NAV-3), so the editor gives it; the palette only hands the lines over.
pub trait FindWindow {
    /// Shows `found` instead of what the window showed, the first line selected, the window in front with the
    /// focus.
    fn show(&self, found: FoundLines) -> Result<(), ApiError>;
    /// More lines came, or the search ended: the window shows them and keeps its selection and the focus.
    fn update(&self, found: FoundLines);
}

/// What Find in Files found, as the window Find shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundLines {
    /// The text that was looked for.
    pub query: String,
    /// One per line, in the order of the dialog: the label is the line, the matches are in it, the target is the
    /// place of the first match.
    pub lines: Vec<SearchResult>,
    pub state: FoundState,
    /// The search stopped at its limit of lines: there are more.
    pub more: bool,
}

/// Whether more lines may come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FoundState {
    /// The search goes on: the lines are the ones so far.
    #[default]
    Searching,
    /// Every file was looked at.
    Ended,
    /// Another search replaced this one before it ended: the lines are the ones it found until then.
    Stopped,
}

/// The keys of the palettes themselves: the tabs of Search Everywhere, the options of Find in Files.
pub(crate) fn init(cx: &mut App) {
    everywhere::init(cx);
    in_files::init(cx);
}

/// The commands, for the manifest of the plugin `ui`, and the notification of Open in Find Window without a search.
pub(crate) fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.into_iter().map(|(id, title_key)| {
        // Find in Files may get the directory to search in (UI-23).
        let parameters = match id {
            FIND_IN_FILES => vec![Parameter {
                name: DIRECTORY.into(),
                kind: ValueKind::Text,
                required: false,
            }],
            _ => Vec::new(),
        };
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        }
        .into()
    });
    let nothing = Notification {
        id: NOTHING_FOR_FIND_WINDOW.into(),
        severity: Severity::Information,
        text_key: "notifications.nothing_for_find_window".into(),
        actions: Vec::new(),
    };
    commands.chain([nothing.into()]).collect()
}

/// Whether the window does the command.
pub(crate) fn is_command(id: &str) -> bool {
    COMMANDS.iter().any(|(command, _)| *command == id)
}

/// What the window does when the keys of the commands are pressed.
pub(crate) fn add_commands(here: WindowId, cx: &mut Context<MainWindow>) {
    let this = cx.weak_entity();
    for (command, tab) in [
        (SEARCH_EVERYWHERE, Tab::All),
        (GO_TO_FILE, Tab::Files),
        (GO_TO_SYMBOL, Tab::Symbols),
    ] {
        let this = this.clone();
        let open = move |_, window: &mut Window, cx: &mut App| -> Result<(), ApiError> {
            // Without the window there is nobody to ask.
            let _ = this.update(cx, |main_window, cx| {
                open_everywhere(main_window, tab, window, cx);
            });
            Ok(())
        };
        add_window_command(here, command, open, cx);
    }
    let opening = this.clone();
    let open =
        move |args: Vec<Argument>, window: &mut Window, cx: &mut App| -> Result<(), ApiError> {
            // A directory to search in: Find in Files… of the window Project (UI-23).
            let directory = args.into_iter().find_map(|argument| match argument.value {
                Value::Text(directory) if argument.name == DIRECTORY => Some(directory),
                _ => None,
            });
            let _ = opening.update(cx, |main_window, cx| {
                open_in_files(main_window, directory.as_deref(), window, cx);
            });
            Ok(())
        };
    add_window_command(here, FIND_IN_FILES, open, cx);
    let to_window = move |_, window: &mut Window, cx: &mut App| -> Result<(), ApiError> {
        let to_window = |main_window: &mut MainWindow, cx: &mut Context<MainWindow>| {
            open_in_find_window(main_window, window, cx)
        };
        // Without the window there is nothing to show.
        this.update(cx, to_window).unwrap_or(Ok(()))
    };
    add_window_command(here, OPEN_IN_FIND_WINDOW, to_window, cx);
}

/// Opens the palette on a tab; when it is open, switches to the tab.
fn open_everywhere(
    main_window: &mut MainWindow,
    tab: Tab,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) {
    if let Some(open) = main_window.palette::<SearchEverywhere>() {
        open.update(cx, |palette, cx| palette.select_tab(tab, cx));
        return;
    }
    main_window.close_palette(window, cx);
    // Before the palette takes the focus.
    let context = context_keys(window);
    let this = cx.weak_entity();
    let services = (main_window.runner().clone(), main_window.keymap().clone());
    let search = main_window.search().cloned();
    let palette =
        cx.new(|cx| SearchEverywhere::new(this, services, search, tab, context, window, cx));
    main_window.open_palette(palette, EVERYWHERE_WIDTH, window, cx);
}

/// Opens Find in Files where it was the last time in this window, with the query, the options and the scope it
/// had: the query is selected, so what is typed replaces it, and the search runs again (UI-21).
fn open_in_files(
    main_window: &mut MainWindow,
    directory: Option<&str>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) {
    if let Some(open) = main_window.palette::<FindInFiles>() {
        if let Some(directory) = directory {
            open.update(cx, |palette, cx| palette.search_in(directory, window, cx));
        }
        return;
    }
    main_window.close_palette(window, cx);
    let palette = match main_window.find_in_files() {
        Some(palette) => {
            palette.update(cx, |palette, cx| palette.reopen(window, cx));
            palette
        }
        None => {
            let this = cx.weak_entity();
            let runner = main_window.runner().clone();
            let keymap = main_window.keymap().clone();
            let search = main_window.search().cloned();
            let palette = cx.new(|cx| FindInFiles::new(this, runner, keymap, search, window, cx));
            main_window.keep_find_in_files(palette.clone());
            palette
        }
    };
    let placed = palette.clone();
    let place = move |dialog, window: &mut Window, cx: &mut App| {
        placed.read(cx).place_dialog(dialog, window, cx)
    };
    let opened = palette.clone();
    main_window.open_palette_placed(palette, crate::look::FIND_IN_FILES_WIDTH, place, window, cx);
    if let Some(directory) = directory {
        opened.update(cx, |palette, cx| palette.search_in(directory, window, cx));
    }
}

/// The parameter of Find in Files: the directory of the project to search in, from its root (UI-23).
pub const DIRECTORY: &str = "directory";

/// Open in Find Window (UI-21): the lines of Find in Files go to the tool window Find, which takes the focus, and
/// Find in Files closes. A search that has not ended goes on there to its end. With Find in Files closed it is the
/// last search of this window, run again; without one, a notification says so.
fn open_in_find_window(
    main_window: &mut MainWindow,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> Result<(), ApiError> {
    let is_open = main_window.palette::<FindInFiles>().is_some();
    let searched = main_window
        .find_in_files()
        .filter(|palette| palette.read(cx).has_query(cx));
    let Some(palette) = searched else {
        let _ = main_window
            .notifications()
            .show(NOTHING_FOR_FIND_WINDOW.into(), Vec::new());
        return Ok(());
    };
    // First the dialog goes and gives the focus back, keeping its lines, then the window Find takes it.
    if is_open {
        palette.update(cx, |palette, _| palette.keep_lines_when_closed());
        main_window.close_palette(window, cx);
    }
    palette.update(cx, |palette, cx| palette.hand_to_find_window(!is_open, cx))
}

/// What a test or a measurement sees of the open palettes.
pub mod inspect {
    use gpui_kit::{App, Entity};
    use webcyclone_core::api::{
        languages::Location,
        search::{SearchKind, SearchOptions},
    };

    use super::{FindInFiles, Scope, SearchEverywhere, Tab};

    use crate::main_window::MainWindow;

    /// The tab of Search Everywhere, if it is open.
    pub fn search_everywhere_tab(main_window: &Entity<MainWindow>, cx: &App) -> Option<Tab> {
        let palette = main_window.read(cx).palette::<SearchEverywhere>()?;
        Some(palette.read(cx).tab())
    }

    /// How many results of a kind Search Everywhere shows.
    pub fn search_everywhere_shown(
        main_window: &Entity<MainWindow>,
        kind: SearchKind,
        cx: &App,
    ) -> Option<usize> {
        let palette = main_window.read(cx).palette::<SearchEverywhere>()?;
        Some(palette.read(cx).shown(kind))
    }

    /// How many results of a kind Search Everywhere shows, once they are the ones of the last query.
    pub fn search_everywhere_answered(
        main_window: &Entity<MainWindow>,
        kind: SearchKind,
        cx: &App,
    ) -> Option<usize> {
        let palette = main_window.read(cx).palette::<SearchEverywhere>()?;
        palette.read(cx).answered(kind)
    }

    /// The options of Find in Files, if it is open.
    pub fn find_in_files_options(
        main_window: &Entity<MainWindow>,
        cx: &App,
    ) -> Option<SearchOptions> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        Some(palette.read(cx).options(cx))
    }

    /// The file and the place that the preview of Find in Files shows.
    pub fn previewed(main_window: &Entity<MainWindow>, cx: &App) -> Option<(String, Location)> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        let preview = palette.read(cx).preview().read(cx);
        let (path, location) = preview.shown()?;
        Some((path.to_owned(), location.clone()))
    }

    /// What the preview of Find in Files marks and shows.
    #[derive(Clone, Debug, PartialEq)]
    pub struct PreviewMarks {
        /// The match, as byte ranges of the text.
        pub marked: Vec<std::ops::Range<usize>>,
        /// The lines in sight, once the editor has laid them out.
        pub lines: Option<std::ops::Range<usize>>,
        /// The line of the caret, which stands out: the line of the match.
        pub caret_line: Option<usize>,
    }

    pub fn preview_marks(main_window: &Entity<MainWindow>, cx: &App) -> Option<PreviewMarks> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        let preview = palette.read(cx).preview().read(cx);
        Some(PreviewMarks {
            marked: preview.marked(cx),
            lines: preview.visible_lines(cx),
            caret_line: preview.caret_line(cx),
        })
    }

    /// What Find in Files of a window is, open or not (UI-21).
    #[derive(Clone, Debug, PartialEq)]
    pub struct FindInFilesState {
        /// The dialog is open.
        pub open: bool,
        /// The lines shown: the path, the line from zero, the label.
        pub lines: Vec<(String, u32, String)>,
        pub selected: Option<usize>,
        pub scope: Scope,
        pub mask_on: bool,
        pub options: SearchOptions,
        /// Where the window was drawn last, in the main window.
        pub drawn: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
        /// How the selected row was drawn last.
        pub selected_look: Option<crate::look::RowLook>,
        /// The tool window Find gets the lines of its search as they come.
        pub feeds_find_window: bool,
    }

    pub fn find_in_files_state(
        main_window: &Entity<MainWindow>,
        cx: &App,
    ) -> Option<FindInFilesState> {
        let main = main_window.read(cx);
        let palette = main.find_in_files()?;
        let open = main.palette::<FindInFiles>().is_some();
        let palette = palette.read(cx);
        let (lines, selected) = palette.lines();
        let lines = lines.iter().filter_map(|line| match &line.target {
            webcyclone_core::api::search::SearchTarget::Location(location) => Some((
                location.path.clone(),
                location.range.start.line,
                line.label.clone(),
            )),
            _ => None,
        });
        Some(FindInFilesState {
            open,
            lines: lines.collect(),
            selected,
            scope: palette.scope(),
            mask_on: palette.mask_on(),
            options: palette.options(cx),
            drawn: palette.drawn(),
            selected_look: palette.drawn_look(),
            feeds_find_window: palette.feeds_find_window(),
        })
    }

    /// The text of the preview, as the editor has it.
    pub fn previewed_text(main_window: &Entity<MainWindow>, cx: &App) -> Option<String> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        let preview = palette.read(cx).preview().read(cx);
        preview.text(cx)
    }
}

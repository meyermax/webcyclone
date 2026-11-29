//! Search Everywhere (NAV-6) and Find in Files (NAV-7): palettes of the core over the sources of plugins
//! (PL-10). The sources answer through `SearchResults` of the core; what is drawn and what a result opens is
//! here. Why it is made this way: `docs/decisions/0028`.
//!
//! The commands are commands of the core (docs/decisions/0022): they open the palette in the same keystroke,
//! so what is typed right after the keys is the query.

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Context, Pixels, Window, WindowId, px};
use webcyclone_core::{
    SearchResults,
    api::{commands::Command, documents::Documents, errors::ApiError, manifest::Contribution},
};

mod everywhere;
mod in_files;
mod label;
mod live;
mod open;
mod preview;

pub use everywhere::{SEARCH_EVERYWHERE_ID, SEARCH_NOTE_ID, SEARCH_TAB_ID, Tab};
pub use in_files::{
    DIRECTORY_ID, FIND_IN_FILES_ID, MASK_ID, MATCH_CASE_ID, REGULAR_EXPRESSION_ID, STATUS_ID,
    WHOLE_WORD_ID,
};
pub use preview::PREVIEW_ID;

use crate::{
    commands::{add_window_command, context_keys},
    main_window::MainWindow,
};
use everywhere::SearchEverywhere;
use in_files::FindInFiles;

/// Command that opens Search Everywhere on the tab with everything.
pub const SEARCH_EVERYWHERE: &str = "ui.search-everywhere";
/// The same on the tab of files.
pub const GO_TO_FILE: &str = "ui.go-to-file";
/// The same on the tab of symbols.
pub const GO_TO_SYMBOL: &str = "ui.go-to-symbol";
/// Command that opens Find in Files.
pub const FIND_IN_FILES: &str = "ui.find-in-files";

/// The commands and the keys of their titles in the string resources of the plugin `ui`.
const COMMANDS: [(&str, &str); 4] = [
    (SEARCH_EVERYWHERE, "commands.search_everywhere"),
    (GO_TO_FILE, "commands.go_to_file"),
    (GO_TO_SYMBOL, "commands.go_to_symbol"),
    (FIND_IN_FILES, "commands.find_in_files"),
];

const EVERYWHERE_WIDTH: Pixels = px(720.);
const IN_FILES_WIDTH: Pixels = px(960.);

/// What the palettes of search of a window work with: the ones of its project. The application connects them
/// to the window ([`MainWindow::connect_search`]); without them the palettes show the actions only.
#[derive(Clone)]
pub struct SearchServices {
    pub search: SearchResults,
    /// The texts for the preview: the ones the sources searched, with what is not saved.
    pub documents: Arc<dyn Documents>,
}

/// The keys of the palettes themselves: the tabs of Search Everywhere, the options of Find in Files.
pub(crate) fn init(cx: &mut App) {
    everywhere::init(cx);
    in_files::init(cx);
}

/// The commands, for the manifest of the plugin `ui`.
pub(crate) fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.into_iter().map(|(id, title_key)| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    });
    commands.collect()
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
    let open = move |_, window: &mut Window, cx: &mut App| -> Result<(), ApiError> {
        let _ = this.update(cx, |main_window, cx| open_in_files(main_window, window, cx));
        Ok(())
    };
    add_window_command(here, FIND_IN_FILES, open, cx);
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

fn open_in_files(main_window: &mut MainWindow, window: &mut Window, cx: &mut Context<MainWindow>) {
    if main_window.palette::<FindInFiles>().is_some() {
        return;
    }
    main_window.close_palette(window, cx);
    let this = cx.weak_entity();
    let runner = main_window.runner().clone();
    let search = main_window.search().cloned();
    let palette = cx.new(|cx| FindInFiles::new(this, runner, search, window, cx));
    main_window.open_palette(palette, IN_FILES_WIDTH, window, cx);
}

/// What a test or a measurement sees of the open palettes.
pub mod inspect {
    use gpui_kit::{App, Entity};
    use webcyclone_core::api::{
        languages::Location,
        search::{SearchKind, SearchOptions},
    };

    use super::{FindInFiles, SearchEverywhere, Tab};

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
    }

    pub fn preview_marks(main_window: &Entity<MainWindow>, cx: &App) -> Option<PreviewMarks> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        let preview = palette.read(cx).preview().read(cx);
        Some(PreviewMarks {
            marked: preview.marked(cx),
            lines: preview.visible_lines(cx),
        })
    }

    /// The text of the preview, as the editor has it.
    pub fn previewed_text(main_window: &Entity<MainWindow>, cx: &App) -> Option<String> {
        let palette = main_window.read(cx).palette::<FindInFiles>()?;
        let preview = palette.read(cx).preview().read(cx);
        preview.text(cx)
    }
}

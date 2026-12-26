//! What the window does for the views of plugins (station S2 of stage S, docs/decisions/0163): the pictures of the
//! interface, the colors of the code, and the commands a button of a view runs. A plugin sees neither the window nor
//! rune-kit (AR-3), so the window gives each view its host once the view is made (`NativeView::host`).

use std::ops::Range;

use rune::{Color, El};
use webcyclone_plugin_api::{icons::Icon, values::Value};

use crate::theme::Look;

/// The pictures that the views draw and the contract has no name for (`icons.wit`): they are the interface's own, not
/// ones that a plugin of a third party may ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    /// The arrow of a node whose children are shown.
    Expanded,
    /// The arrow of a node whose children are not shown.
    Collapsed,
    /// An arrow to the left, and one to the right: the file before and the file after.
    Back,
    Forward,
    /// The arrow that takes a change back; the one beside a group of lines that takes them back.
    Undo,
    Revert,
    /// The mark of a box that is checked, and of one that is checked in part.
    Check,
    Minus,
    /// Something kept aside comes back; it comes back and is kept no more; it is kept no more.
    TakeOut,
    TakeOutAndDrop,
    Delete,
    /// The window Commit and its shelf as `main` has them (docs/decisions/0173): the difference of a file (in the log also
    /// of two branches), the files under their directories, an entry of the shelf that is kept no more.
    Compare,
    Directories,
    Drop,
    /// The panel at the left of a view goes, and it comes back.
    HidePanel,
    ShowPanel,
    /// What is on the server comes: into the branch, and only to be looked at.
    Update,
    Fetch,
    /// Takes away what is beside it: the value of a filter, the text of a field.
    Clear,
    /// A row is taken out of its list: a branch is deleted.
    Remove,
    /// The long lines of a text wrap; the text goes to its end.
    SoftWrap,
    ScrollToEnd,
    /// A program that runs is started again, and is ended; a tab that stays.
    Rerun,
    Stop,
    Pin,
    /// What was before, the latest first: the messages of the commits made here.
    Recent,
}

/// The window as a view of a plugin sees it. Everything is called on the main thread, but [`CodeColors::kinds`].
pub trait ViewHost {
    /// The picture of an icon of the contract, `size` points square, as the windows of the core draw it. `tint` is the
    /// color of a picture of one color; without it the picture has the color of its role.
    fn icon(&self, icon: &Icon, size: f32, dark: bool, tint: Option<Color>) -> El;

    /// A picture of the interface, of one color, `tint` as for [`ViewHost::icon`].
    fn glyph(&self, glyph: Glyph, size: f32, dark: bool, tint: Option<Color>) -> El;

    /// Runs a command as the person does with its keys, where the focus is: its condition is checked, an error is said
    /// in the window. Returns at once; the command runs after the handler of the view.
    fn run(&self, command: &str);

    /// The keys that run a command, as Find Action writes them (`⌘D`); `None`: it has none.
    fn shortcut(&self, command: &str) -> Option<String>;

    /// The colors of the code, the same as the editor's.
    fn code_colors(&self) -> CodeColors;

    /// Wires a text field of the view (`rune::text_input`) to its text: what the person types goes into
    /// `NativeView::field` of `key`, and the view hears of it by `NativeView::typed`. A view keeps its text itself, but
    /// Rune asks the state of the window for it, which the view does not see.
    fn field(&self, key: &str, input: El) -> El;

    /// What scrolls up and down, and to the sides too (`sideways`), with the bars of the window beside it. It is given
    /// whole, with its sizes and its key.
    fn scroll_bar(&self, viewport: El, sideways: bool, look: &Look) -> El;

    /// The place takes files and directories (UI-152, docs/decisions/0189): the ones of the file manager, the rows of the
    /// window Project and, in a tool window, the tabs of the editors. What is dropped goes into `NativeView::take_files`
    /// of `key`, and the focus into the view. A host that knows no files leaves the place as it is.
    fn takes_files(&self, _key: &str, place: El, _look: &Look) -> El {
        place
    }

    /// Opens a menu at a point of the window, as the right button opens the one of a tree of the core: drawn by the
    /// window over everything, with the keys of the commands; the arrows, Enter and Escape are its own. A chosen item
    /// runs its command in the tool window of the view, with the selected element of the view.
    fn open_menu(&self, at: (f32, f32), lines: Vec<MenuLine>);

    /// Reads the bytes of a file as it is on the disk, by its path in the project, for a view that shows what is no text,
    /// such as a picture (G48, docs/decisions/0198): a plugin does not read the disk itself (AR-3). `done` gets them on a
    /// thread of the core, or the words of the error.
    fn read_file(&self, _path: &str, done: FileRead) {
        done(Err(String::new()));
    }
}

/// What gets the bytes of a file ([`ViewHost::read_file`]).
pub type FileRead = Box<dyn FnOnce(Result<Vec<u8>, String>) + Send>;

/// A line of a menu that a view opens ([`ViewHost::open_menu`]).
#[derive(Clone, Debug, PartialEq)]
pub enum MenuLine {
    /// Between two groups of items.
    Separator,
    Item {
        /// The command of the registry that the item runs.
        command: String,
        title: String,
        /// Gray and not pressed otherwise.
        available: bool,
    },
    /// A value of a setting, one of several that are lines of the menu (G19, docs/decisions/0198): the one the setting has
    /// is marked, and choosing a line gives the setting its value, for the person.
    Choice {
        setting: String,
        value: Value,
        title: String,
    },
    /// A setting that is on or off: marked while it is on, choosing it turns it the other way.
    Switch { setting: String, title: String },
    /// An item about something else than what the view has selected, such as a branch in the menu of its commit (G8,
    /// docs/decisions/0197): its command gets this element.
    ItemOf {
        command: String,
        title: String,
        available: bool,
        element: String,
        /// The key context of the place where such an element is selected: the condition of the command sees it too.
        context: String,
    },
    /// A line that opens a menu of its own (U8, docs/decisions/0189).
    Submenu {
        /// Of the element, one in the menu, for the tests and the readers of the screen.
        name: String,
        title: String,
        lines: Vec<MenuLine>,
    },
}

/// The kinds of the tokens of a text by their bytes, in order and apart; a kind is a place in the palette of
/// [`CodeColors`].
pub type CodeKinds = Vec<(Range<usize>, u8)>;

/// The colors of the code of a language, as the editor of the window has them (UI-12).
#[derive(Clone, Copy)]
pub struct CodeColors {
    /// The kinds of the tokens of a text in a language of the contract (`documents.wit`); nothing for a language that is
    /// not colored. It reads the whole text: call it on a thread of the view.
    pub kinds: fn(language: &str, text: &str) -> CodeKinds,
    /// The color of each kind in a theme, by the number of the kind.
    pub palette: fn(&Look) -> Vec<Color>,
}

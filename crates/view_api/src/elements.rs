//! What a view of a plugin draws as the windows of the core do (UI-24, docs/decisions/0149): the numbers of a row of a
//! tree, the icons of the contract and the arrow of a node in the pictures of the core (docs/decisions/0143), and the
//! menu of the right button of the tool windows (docs/decisions/0147) with the keys of its commands. The core gives
//! the drawing once ([`CoreElements`], a global); a view without the core — a test of the view alone — gets an empty
//! place instead of a picture and no menu.
//!
//! A command of a menu or of a button gets the element the view selected the way a command of a tree of the core gets
//! its node (`menus.wit`): the view sets [`ELEMENT`] in the key context of the element with the focus, and the core
//! gives its value to a command with the parameter `element` that runs there — by its keys, from Find Action, from
//! the menu.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, Global, Hsla, IntoElement as _, Pixels, SharedString,
    Styled as _, Window, component::menu::PopupMenu, div, px,
};
use webcyclone_plugin_api::icons::Icon;

/// Where the core takes the element a command with the parameter `element` gets: the key of the key context of
/// the element with the focus, with the id of the selected row as its value. Not a key of a condition: no condition
/// can write a `:`.
pub const ELEMENT: &str = "webcyclone:element";

/// The height of a row of a tree, a list or a table (UI-14, docs/decisions/0138, 0142): the reference's `Tree.rowHeight`
/// with its font of 13. `crates/ui/src/look.rs` names these numbers for the core.
pub const ROW_HEIGHT: Pixels = px(24.);
/// The icon of a row.
pub const ICON_SIZE: Pixels = px(16.);
/// The place of the arrow of a node of a tree: also the room before the label of a node without one.
pub const CHEVRON_PLACE: Pixels = px(16.);
/// The size of the arrow in its place.
pub const CHEVRON_SIZE: Pixels = px(14.);
/// How much further right a node of a tree one level deeper is.
pub const INDENT: Pixels = px(18.);
/// Between an edge of the window and the plate of a row.
pub const PLATE_MARGIN: Pixels = px(6.);
/// The radius of the corners of the plate.
pub const PLATE_RADIUS: Pixels = px(6.);
/// Between an edge of the plate and what the row shows.
pub const PADDING: Pixels = px(8.);
/// Between the icon of a row and its label.
pub const ICON_GAP: Pixels = px(6.);
/// How much of the color of a selected row a selected row of a window without the focus has.
pub const WITHOUT_FOCUS: f32 = 0.6;

/// A line of a menu that a view opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuLine {
    /// Between two groups of items.
    Separator,
    /// A command of the registry. The title is the view's, such as one with the names of branches; the keys at the
    /// right are the strongest ones of the command where the focus is, as in Find Action.
    Item {
        command: SharedString,
        title: SharedString,
        /// Gray and not pressed otherwise; also when the command is not available where the focus is.
        available: bool,
    },
}

/// Draws an icon of the contract at a size, in a color instead of the one of its picture.
type DrawIcon = dyn Fn(&Icon, Pixels, Option<Hsla>, &App) -> AnyElement;
/// Draws the arrow of a node of a tree: down when expanded.
type DrawChevron = dyn Fn(bool, Pixels, &App) -> AnyElement;
/// Opens the menu of the right button with these lines for the element with this focus; the view draws it where the
/// pointer is and drops it when the menu says it is dismissed.
type OpenMenu =
    dyn Fn(Vec<MenuLine>, &FocusHandle, &mut Window, &mut App) -> Option<Entity<PopupMenu>>;
/// The strongest keys of a command where the focus is, as Find Action writes them.
type Shortcut = dyn Fn(&str, &Window, &App) -> Option<SharedString>;
/// The height of a line of the code in the editor, with the font and the spacing of the settings.
type LineHeight = dyn Fn(&Window, &App) -> Option<Pixels>;

/// The drawing of the core, set once by the core.
#[derive(Clone)]
pub struct CoreElements {
    icon: Rc<DrawIcon>,
    chevron: Rc<DrawChevron>,
    menu: Rc<OpenMenu>,
    shortcut: Rc<Shortcut>,
    line_height: Option<Rc<LineHeight>>,
}

impl CoreElements {
    pub fn new(
        icon: impl Fn(&Icon, Pixels, Option<Hsla>, &App) -> AnyElement + 'static,
        chevron: impl Fn(bool, Pixels, &App) -> AnyElement + 'static,
        menu: impl Fn(Vec<MenuLine>, &FocusHandle, &mut Window, &mut App) -> Option<Entity<PopupMenu>>
        + 'static,
        shortcut: impl Fn(&str, &Window, &App) -> Option<SharedString> + 'static,
    ) -> Self {
        Self {
            icon: Rc::new(icon),
            chevron: Rc::new(chevron),
            menu: Rc::new(menu),
            shortcut: Rc::new(shortcut),
            line_height: None,
        }
    }

    /// The height of a line of the code of the editor (UI-28: the rows of a difference are as high as the lines of the
    /// editor, docs/decisions/0141, 0154).
    pub fn with_line_height(
        mut self,
        line_height: impl Fn(&Window, &App) -> Option<Pixels> + 'static,
    ) -> Self {
        self.line_height = Some(Rc::new(line_height));
        self
    }
}

impl Global for CoreElements {}

/// An icon of the contract as the core draws it in its rows and buttons; `color` instead of the color of its picture.
/// Without the core an empty place of the same size.
pub fn icon(icon: &Icon, size: Pixels, color: Option<Hsla>, cx: &App) -> AnyElement {
    match cx.try_global::<CoreElements>() {
        Some(core) => (core.icon)(icon, size, color, cx),
        None => div().size(size).flex_none().into_any_element(),
    }
}

/// The arrow of a node of a tree as the trees of the core draw it.
pub fn chevron(expanded: bool, size: Pixels, cx: &App) -> AnyElement {
    match cx.try_global::<CoreElements>() {
        Some(core) => (core.chevron)(expanded, size, cx),
        None => div().size(size).flex_none().into_any_element(),
    }
}

/// The strongest keys of a command where the focus is, as Find Action and the menus write them (`⌘D`), for the tooltip
/// of a button; `None` without keys or without the core.
pub fn shortcut(command: &str, window: &Window, cx: &App) -> Option<SharedString> {
    let core = cx.try_global::<CoreElements>()?;
    (core.shortcut)(command, window, cx)
}

/// The height of a line of the code in the editor, with the font and the line spacing of the settings, for a view that
/// shows code beside it (docs/decisions/0141, 0154); `None` without the core, or before the font of the settings is
/// applied: the view keeps its own height then.
pub fn code_line_height(window: &Window, cx: &App) -> Option<Pixels> {
    let core = cx.try_global::<CoreElements>()?;
    let line_height = core.line_height.clone()?;
    line_height(window, cx)
}

/// The menu of the right button of the tool windows with `lines`, its actions run where `focus` is: the element of
/// the view with [`ELEMENT`] in its key context. The view draws the menu (`anchored` at the pointer, `deferred`) and
/// drops it on its `DismissEvent`. `None` without the core, and without lines.
pub fn open_menu(
    lines: Vec<MenuLine>,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<PopupMenu>> {
    if lines.is_empty() {
        return None;
    }
    let core = cx.try_global::<CoreElements>()?.clone();
    (core.menu)(lines, focus, window, cx)
}

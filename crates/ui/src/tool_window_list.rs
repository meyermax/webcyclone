//! More Tool Windows (UI-19, docs/decisions/0142): the list that the button "…" of the left column opens, with every
//! tool window of the project — its icon, its title, its keys — in the order of the columns. The chosen window is
//! shown and gets the focus, as a plugin shows it (`tool-windows.show`). It is the way to a window whose button the
//! column has no room for. Typing filters the windows by their titles.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, Keystroke, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath, Sizable as _,
        command::{Command, CommandItem, CommandState},
        kbd::Kbd,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{api::icons::Icon, fuzzy_score};

use crate::{icons, look, main_window::MainWindow};

/// Element id of the palette.
pub const TOOL_WINDOW_LIST_ID: &str = "tool-window-list";
/// Where the palette says that nothing matches.
pub const TOOL_WINDOW_LIST_NOTE_ID: &str = "tool-window-list-note";
/// Element id of the keys in a row.
pub const TOOL_WINDOW_LIST_KEYS_ID: &str = "tool-window-list-keys";

pub(crate) const WIDTH: gpui_kit::Pixels = px(420.);

/// A tool window of the list.
#[derive(Clone, Debug)]
pub struct ListedWindow {
    pub id: String,
    pub title: SharedString,
    pub icon: Option<Icon>,
    pub keys: Vec<Keystroke>,
}

pub struct ToolWindowList {
    main_window: WeakEntity<MainWindow>,
    windows: Vec<ListedWindow>,
    palette: Entity<CommandState>,
    query: SharedString,
    /// What is drawn, as indices of `windows`.
    shown: Rc<[usize]>,
    /// The row to highlight after the next frame.
    highlighted: Option<usize>,
}

impl ToolWindowList {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        windows: Vec<ListedWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            main_window,
            windows,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            shown: Rc::from([]),
            highlighted: None,
        };
        this.find();
        this
    }

    /// The titles of the windows that are drawn, in their order.
    pub fn rows(&self) -> Vec<String> {
        let rows = self.shown.iter();
        rows.map(|&index| self.windows[index].title.to_string())
            .collect()
    }

    /// The windows whose titles match the query, in the order of the list; the first one is highlighted.
    fn find(&mut self) {
        let query = self.query.trim();
        let windows = self.windows.iter().enumerate();
        let shown = windows
            .filter(|(_, listed)| query.is_empty() || fuzzy_score(query, &listed.title).is_some());
        self.shown = shown.map(|(index, _)| index).collect();
        self.highlighted = (!self.shown.is_empty()).then_some(0);
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.find();
        cx.notify();
    }

    /// The palette closes, the window is shown with the focus in it.
    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(listed) = self.windows.get(index) else {
            return;
        };
        let id = listed.id.clone();
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
            main_window.show_tool_window_with_focus(&id, window, cx);
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

    fn highlight(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    fn item(listed: &ListedWindow) -> CommandItem {
        let ListedWindow {
            title, icon, keys, ..
        } = listed.clone();
        CommandItem::new().label(title.clone()).child(move |_, cx| {
            let picture = match &icon {
                Some(icon) => icons::icon(icon, cx)
                    .with_size(look::ICON_SIZE)
                    .into_any_element(),
                // The contract: without an icon, the title; here its first letter, as on the column.
                None => {
                    let letter = title.chars().next().unwrap_or('?').to_uppercase();
                    div()
                        .w(look::ICON_SIZE)
                        .child(letter.to_string())
                        .into_any_element()
                }
            };
            let label: Vec<String> = keys.iter().map(Kbd::format).collect();
            div()
                .text_size(look::TEXT_SIZE)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(look::ICON_GAP)
                .child(div().flex_none().child(picture))
                .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                .when(!keys.is_empty(), |row| {
                    row.child(
                        div()
                            .id(TOOL_WINDOW_LIST_KEYS_ID)
                            .test_support()
                            .aria_label(label.join(" "))
                            .flex()
                            .flex_none()
                            .gap_1()
                            .text_color(cx.theme().muted_foreground)
                            .children(keys.iter().cloned().map(Kbd::new)),
                    )
                })
        })
    }
}

impl Focusable for ToolWindowList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for ToolWindowList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(row) = self.highlighted.take() {
            // The palette knows the new rows after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(row, window, cx)
            });
        }
        let this = cx.weak_entity();
        let shown = self.shown.clone();
        let items: Vec<_> = shown
            .iter()
            .map(|&index| Self::item(&self.windows[index]))
            .collect();
        let note = shown
            .is_empty()
            .then(|| SharedString::from(t!("tool_window_list.nothing")));
        let muted = cx.theme().muted_foreground;
        let palette = Command::new(&self.palette)
            .items(items)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(px(420.))
            .placeholder(t!("tool_window_list.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                if let Some(&listed) = shown.get(index.row) {
                    let _ = this.update(cx, |this, cx| this.choose(listed, window, cx));
                }
            });
        div()
            .id(TOOL_WINDOW_LIST_ID)
            .test_support()
            .aria_label(SharedString::from(t!("commands.more_tool_windows")))
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(TOOL_WINDOW_LIST_NOTE_ID)
                    .test_support()
                    .aria_label(note.clone())
                    .px_4()
                    .py_3()
                    .text_size(look::TEXT_SIZE)
                    .text_color(muted)
                    .child(note)
            }))
    }
}

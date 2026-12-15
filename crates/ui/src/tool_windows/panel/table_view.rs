//! A table in a tool window (PL-9, AR-5): the core draws the columns of the contribution and the rows that the
//! plugin gives by pages. The frame never waits for a page: a row that has not come is drawn as a place for it,
//! and the pages around the rows in sight are asked for (AR-4).

use std::{collections::HashMap, ops::Range};

use gpui_kit::{
    AnyElement, AppContext as _, Context, DragMoveEvent, ElementId, EntityId,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _, checkbox::Checkbox,
        scroll::ScrollableElement as _, tooltip::Tooltip, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use rust_i18n::t;
use webcyclone_core::api::{
    errors::ApiError,
    tool_windows::{CellKind, TableContent},
};

use super::{
    super::table::{Cell, Column, PAGE, Page, PageRequest, Table},
    Content, ICON_SIZE, PADDING, PLATE_ID, PLATE_MARGIN, PLATE_RADIUS, ROW_GROUP, ROW_HEIGHT,
    ROW_ICON_ID, RowLook, ToolWindowPanel, empty, failed, failure, loading,
};
use crate::icons;

/// Element id of the row of the titles of a table.
pub const TABLE_HEADER_ID: &str = "table-header";
/// Element id of the title of a column: `column:<id>`.
pub fn table_column_id(column: &str) -> ElementId {
    ElementId::Name(format!("column:{column}").into())
}

/// Element id of a cell of a row: `cell:<id of the column>`.
pub fn table_cell_id(column: &str) -> ElementId {
    ElementId::Name(format!("cell:{column}").into())
}

/// Space between the text of a cell and its borders.
const CELL_PADDING: Pixels = px(6.);
/// A column narrower than this cannot be read.
const MIN_WIDTH: f32 = 24.;
/// Where the pointer resizes a column, at the right of its title.
const HANDLE_WIDTH: Pixels = px(6.);

/// A table and the requests for its pages that are on their way.
pub(super) struct TableView {
    pub(super) table: Table,
    /// By the number of the request: dropping one cancels it.
    requests: HashMap<u64, Task<()>>,
    /// The column whose border the user drags.
    resize: Option<Resize>,
}

/// Where the user pressed the border of a column, and how wide the column was then.
struct Resize {
    column: usize,
    x: f32,
    /// Known at the first move of the drag.
    width: Option<f32>,
}

impl TableView {
    pub(super) fn new(content: &TableContent, title: impl Fn(&str) -> String) -> Self {
        let columns = content.columns.iter().map(|column| Column {
            id: column.id.clone().into(),
            title: title(&column.title_key).into(),
            kind: column.kind,
            width: column.width.map(|width| width as f32),
            sortable: column.sortable,
        });
        Self {
            table: Table::new(columns.collect()),
            requests: HashMap::new(),
            resize: None,
        }
    }
}

/// The user drags the right border of the title of a column.
#[derive(Clone, Copy)]
struct ResizeColumn {
    panel: EntityId,
    column: usize,
}

impl Render for ResizeColumn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The width of a column: what the plugin said or the user chose, else a width for its kind; a text column
/// without one takes what is left.
fn width_of(column: &Column) -> Option<f32> {
    column.width.or(match column.kind {
        // Wide enough for a short title, such as `Done`.
        CellKind::Check | CellKind::Icon => Some(56.),
        CellKind::Number => Some(96.),
        CellKind::Text => None,
    })
}

impl ToolWindowPanel {
    /// The rows that the list shows now, or is about to scroll to: the table asks for the pages around them.
    pub(super) fn show_rows_in_sight(&mut self) {
        let rows = self.row_count();
        let count = self.rows_in_sight(rows) as u32 + 1;
        let is_scrolling = self.scroll.0.borrow().deferred_scroll_to_item.is_some();
        let top = self.top_row(rows) as u32;
        let start = if is_scrolling {
            top.saturating_sub(count)
        } else {
            top
        };
        let in_sight: Range<u32> = start..top.saturating_add(count);
        if let Content::Table(view) = &mut self.content {
            view.table.show(in_sight);
        }
    }

    /// Starts the requests for the pages that are wanted and drops the ones that are not.
    pub(super) fn request_pages(&mut self, cx: &mut Context<Self>) {
        let Content::Table(view) = &mut self.content else {
            return;
        };
        for number in view.table.take_cancelled() {
            view.requests.remove(&number);
        }
        // Asked for when the window is shown.
        if !self.is_displayed {
            return;
        }
        let requests = view.table.take_requests();
        let kinds = view.table.kinds();
        let tasks: Vec<(u64, Task<()>)> = requests
            .into_iter()
            .map(|request| {
                (
                    request.number,
                    self.request_page(request, kinds.clone(), cx),
                )
            })
            .collect();
        if let Content::Table(view) = &mut self.content {
            view.requests.extend(tasks);
        }
    }

    fn request_page(
        &self,
        request: PageRequest,
        kinds: Vec<CellKind>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let window = &self.entry.value.id;
        let call = self
            .calls
            .table_rows(window, request.sort.clone(), request.first(), PAGE);
        let texts = self.texts();
        // Off the main thread: a page may have thousands of cells.
        let answer = cx.background_spawn(async move {
            let page = call?.await?;
            Ok::<_, ApiError>(Page::of(page, &kinds, &texts))
        });
        cx.spawn(async move |this, cx| {
            let answer = answer.await.map_err(|error| failure(&error));
            // The window may be gone.
            let _ = this.update(cx, |this, cx| this.page_loaded(&request, answer, cx));
        })
    }

    fn page_loaded(
        &mut self,
        request: &PageRequest,
        answer: Result<Page, SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Content::Table(view) = &mut self.content else {
            return;
        };
        // It ends now: not dropped, which would cancel it.
        if let Some(task) = view.requests.remove(&request.number) {
            task.detach();
        }
        let event = view.table.loaded(request, answer);
        if let Some(event) = event {
            self.send(event);
        }
        self.changed(cx);
    }

    /// Does something with the table and tells the plugin about it; the selected row stays in sight.
    pub(super) fn act_table(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Table) -> Option<webcyclone_core::api::tool_windows::ToolWindowEvent>,
    ) {
        let Content::Table(view) = &mut self.content else {
            return;
        };
        let event = act(&mut view.table);
        if let Some(row) = view.table.selected() {
            self.scroll
                .scroll_to_item(row as usize, ScrollStrategy::Nearest);
        }
        if let Some(event) = event {
            self.send(event);
        }
        self.changed(cx);
    }

    /// A click on the title of a sortable column: the rows in the new order from the top.
    fn sort_by(&mut self, column: usize, cx: &mut Context<Self>) {
        let Content::Table(view) = &mut self.content else {
            return;
        };
        if view.table.sort_by(column) {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.changed(cx);
        }
    }

    /// A move of the drag of the border of `dragged`, as the title of `column` sees it: the dragged column is as
    /// wide as it was at the press and as far as the pointer went; a column before the last that takes what is
    /// left keeps the width it has, so the border stays under the pointer.
    fn resize(
        &mut self,
        column: usize,
        dragged: usize,
        bounds: gpui_kit::Bounds<Pixels>,
        x: Pixels,
        cx: &mut Context<Self>,
    ) {
        let Content::Table(view) = &mut self.content else {
            return;
        };
        let columns = view.table.columns();
        let is_flexible = columns
            .get(column)
            .is_some_and(|column| width_of(column).is_none());
        if column != dragged {
            if is_flexible && column + 1 < columns.len() {
                view.table.set_width(column, f32::from(bounds.size.width));
            }
            return;
        }
        let Some(resize) = view
            .resize
            .as_mut()
            .filter(|resize| resize.column == column)
        else {
            return;
        };
        let start = *resize.width.get_or_insert(f32::from(bounds.size.width));
        let width = start + (f32::from(x) - resize.x);
        view.table.set_width(column, width.max(MIN_WIDTH));
        cx.notify();
    }

    fn press_border(&mut self, column: usize, x: Pixels) {
        if let Content::Table(view) = &mut self.content {
            view.resize = Some(Resize {
                column,
                x: f32::from(x),
                width: None,
            });
        }
    }

    fn on_row_click(&mut self, index: u32, click_count: usize, cx: &mut Context<Self>) {
        self.act_table(cx, |table| table.select(index));
        if click_count == 2 {
            let event = match &self.content {
                Content::Table(view) => view.table.activate_selected(),
                _ => None,
            };
            if let Some(event) = event {
                self.send(event);
            }
        }
    }

    pub(super) fn render_table(&self, table: &Table, cx: &mut Context<Self>) -> AnyElement {
        if !table.has_content() {
            return match table.error() {
                Some(reason) => failed(reason.clone(), cx),
                None => loading(cx),
            };
        }
        if table.row_count() == 0 {
            return empty(cx);
        }
        let rows = cx.processor(|this, rows: Range<usize>, window, cx| {
            let Content::Table(view) = &this.content else {
                return Vec::new();
            };
            let has_focus =
                gpui_kit::Focusable::focus_handle(this, cx).contains_focused(window, cx);
            this.drawn_selection.set(None);
            let rows =
                rows.map(|row| this.render_table_row(&view.table, row as u32, has_focus, cx));
            rows.collect()
        });
        let theme = cx.theme();
        let error = table.error().map(|error| {
            div()
                .id("table-error")
                .test_support()
                .role(Role::Alert)
                .aria_label(error.clone())
                .px(PADDING)
                .py_1()
                .text_color(theme.danger)
                .child(div().truncate().child(error.clone()))
        });
        v_flex()
            .id("table")
            .size_full()
            .role(Role::Grid)
            .aria_label(self.title.clone())
            .aria_row_count(table.row_count() + 1)
            .aria_column_count(table.columns().len())
            .child(self.render_header(table, cx))
            .children(error)
            .child(
                div()
                    .id("table-rows")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list("rows", table.row_count(), rows)
                            .track_scroll(&self.scroll)
                            .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .into_any_element()
    }

    /// The titles: a click sorts by a sortable column, a drag of the right border makes the column wider.
    fn render_header(&self, table: &Table, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let panel = cx.entity_id();
        let columns = table.columns().iter().enumerate().map(|(index, column)| {
            let sort = table.sort().filter(|sort| sort.by == column.id.as_ref());
            let (icon, description) = match sort {
                Some(sort) if sort.descending => (
                    Some(IconName::SortDescending),
                    Some(t!("tool_windows.table.descending")),
                ),
                Some(_) => (
                    Some(IconName::SortAscending),
                    Some(t!("tool_windows.table.ascending")),
                ),
                None => (None, None),
            };
            let cell = with_width(div(), width_of(column))
                .id(table_column_id(&column.id))
                .test_support()
                .role(Role::ColumnHeader)
                .aria_label(column.title.clone())
                .aria_column_index(index + 1)
                .when_some(description, |cell, description| {
                    cell.aria_description(SharedString::from(description.into_owned()))
                })
                .relative()
                .h_full()
                .flex()
                .items_center()
                .gap_1()
                .px(CELL_PADDING)
                .when(column.kind == CellKind::Number, |cell| cell.justify_end())
                .child(div().min_w_0().truncate().child(column.title.clone()))
                .children(icon.map(|icon| Icon::new(icon).xsmall().flex_none()))
                .when(column.sortable, |cell| {
                    let hover = theme.list_hover;
                    cell.cursor_pointer()
                        .hover(move |cell| cell.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.sort_by(index, cx)))
                })
                .on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<ResizeColumn>, _, cx| {
                        let drag = *event.drag(cx);
                        if drag.panel == panel {
                            let x = event.event.position.x;
                            this.resize(index, drag.column, event.bounds, x, cx);
                        }
                    },
                ))
                .child(
                    div()
                        .id(("resize", index))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(HANDLE_WIDTH)
                        .cursor_col_resize()
                        .on_mouse_down(
                            gpui_kit::MouseButton::Left,
                            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, _| {
                                this.press_border(index, event.position.x);
                            }),
                        )
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .on_drag(
                            ResizeColumn {
                                panel,
                                column: index,
                            },
                            |drag, _, _, cx| {
                                cx.stop_propagation();
                                cx.new(|_| *drag)
                            },
                        ),
                );
            cell.into_any_element()
        });
        let columns: Vec<AnyElement> = columns.collect();
        div()
            .id(TABLE_HEADER_ID)
            .test_support()
            .role(Role::Row)
            .aria_row_index(1)
            .flex()
            .flex_none()
            .w_full()
            .h(ROW_HEIGHT)
            // The margin of the plate of a row, so that the titles are over their cells.
            .px(PLATE_MARGIN)
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.muted_foreground)
            .children(columns)
            .into_any_element()
    }

    fn render_table_row(
        &self,
        table: &Table,
        index: u32,
        has_focus: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = table.selected() == Some(index);
        let look = RowLook::of(selected, has_focus);
        if selected {
            self.drawn_selection.set(Some(look));
        }
        let background = look.background(cx);
        let hovered = crate::look::hovered_row(cx);
        let row = table.row(index);
        let cells = table
            .columns()
            .iter()
            .enumerate()
            .map(|(column, declared)| {
                let cell = row.and_then(|row| row.cells.get(column));
                self.render_cell(declared, cell, index, column, cx)
            });
        let cells: Vec<AnyElement> = cells.collect();
        // What a screen reader says: the texts of the cells; a check box says itself.
        let label: SharedString = match row {
            Some(row) => {
                let texts = row.cells.iter().filter_map(Cell::text);
                texts
                    .map(|text| text.as_ref())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into()
            }
            None => t!("tool_windows.loading").into(),
        };
        div()
            .id(index as usize)
            .test_support()
            .role(Role::Row)
            .aria_row_index(index as usize + 2)
            .aria_label(label)
            .aria_selected(selected)
            .group(ROW_GROUP)
            .h(ROW_HEIGHT)
            .w_full()
            .flex()
            // The plate across the window with a margin on each side (UI-14).
            .px(PLATE_MARGIN)
            .child(
                div()
                    .id(PLATE_ID)
                    .test_support()
                    .size_full()
                    .flex()
                    .rounded(PLATE_RADIUS)
                    .when_some(background, |plate, background| plate.bg(background))
                    .when(!selected, |plate| {
                        plate.group_hover(ROW_GROUP, move |plate| plate.bg(hovered))
                    })
                    .children(cells),
            )
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    this.on_row_click(index, event.click_count(), cx);
                }),
            )
            .into_any_element()
    }

    fn render_cell(
        &self,
        column: &Column,
        cell: Option<&Cell>,
        index: u32,
        column_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let base = with_width(div(), width_of(column))
            .id(table_cell_id(&column.id))
            .test_support()
            .role(Role::GridCell)
            .aria_column_index(column_index + 1)
            .h_full()
            .flex()
            .items_center()
            .px(CELL_PADDING)
            .overflow_hidden();
        let Some(cell) = cell else {
            // The page has not come: the frame does not wait for it.
            return base
                .text_color(theme.muted_foreground)
                .map(|cell| match column.kind {
                    CellKind::Number => cell.justify_end(),
                    CellKind::Check | CellKind::Icon => cell.justify_center(),
                    CellKind::Text => cell,
                })
                .child("…")
                .into_any_element();
        };
        match cell {
            Cell::Text(text) => base
                .aria_label(text.clone())
                .child(div().min_w_0().truncate().child(text.clone())),
            Cell::Number(text) => base
                .aria_label(text.clone())
                .justify_end()
                .child(text.clone()),
            Cell::Check(checked) => base.justify_center().child(
                Checkbox::new(("check", column_index))
                    .checked(*checked)
                    .small()
                    .tab_stop(false)
                    .accessibility_label(column.title.clone())
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        // A click on a check box selects its row, as a click on the row does.
                        this.act_table(cx, |table| table.select(index));
                        this.act_table(cx, |table| table.toggle(index, column_index));
                    })),
            ),
            Cell::Icon { icon, label } => {
                let tooltip = label.clone();
                // The size of the icon of a row of a tree or a list (UI-14).
                let icon = div()
                    .id(ROW_ICON_ID)
                    .test_support()
                    .flex_none()
                    .child(icons::icon(icon, cx).with_size(ICON_SIZE));
                base.aria_label(label.clone())
                    .justify_center()
                    .child(icon)
                    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            }
            Cell::Empty => base,
        }
        .into_any_element()
    }
}

/// A fixed width, or what is left.
fn with_width<E: gpui_kit::Styled>(element: E, width: Option<f32>) -> E {
    match width {
        Some(width) => element.w(px(width)).flex_none(),
        None => element.flex_1().min_w_0(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl9_a_column_without_a_width_has_one_for_its_kind() {
        let column = |kind, width| Column {
            id: "a".into(),
            title: "A".into(),
            kind,
            width,
            sortable: false,
        };
        assert_eq!(
            width_of(&column(CellKind::Text, None)),
            None,
            "what is left"
        );
        assert_eq!(width_of(&column(CellKind::Text, Some(120.))), Some(120.));
        assert_eq!(width_of(&column(CellKind::Check, None)), Some(56.));
        assert_eq!(width_of(&column(CellKind::Number, None)), Some(96.));
    }
}

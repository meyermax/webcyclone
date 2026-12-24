//! The rows of a table that a plugin gives by pages (PL-9, AR-4): which pages to ask for, what came, what is
//! selected and checked. The window asks for the pages around the rows in sight only, drops the answers of an
//! order that is not the current one and does not wait for any: a row that has not come is a place for it.
//! Nothing here draws or calls a plugin.

use std::{collections::BTreeMap, ops::Range};

use super::text::SharedString;
use webcyclone_core::api::{
    icons::Icon,
    tool_windows::{CellKind, CheckChange, TableCell, TablePage, TableSort, ToolWindowEvent},
};

use super::elements::{Texts, single_line};

/// How many rows one request asks for: a few screens of a tool window.
pub(super) const PAGE: u32 = 100;
/// How many pages that came are kept out of sight, so that scrolling back does not ask again.
const KEPT_PAGES: usize = 20;

/// A column as the window shows it.
#[derive(Clone, Debug)]
pub(super) struct Column {
    pub(super) id: SharedString,
    /// In the language of the interface.
    pub(super) title: SharedString,
    pub(super) kind: CellKind,
    /// In logical pixels: what the plugin said or the user chose; absent: the column takes what is left.
    pub(super) width: Option<f32>,
    pub(super) sortable: bool,
}

/// A cell as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Cell {
    Text(SharedString),
    /// Written in the language of the interface; aligned to the right.
    Number(SharedString),
    Check(bool),
    /// The label is the tooltip and what a screen reader says.
    Icon {
        icon: Icon,
        label: SharedString,
    },
    /// Of another kind than its column (`cell-kind`).
    Empty,
}

impl Cell {
    /// What a screen reader says for it, besides a check box, which says itself.
    pub(super) fn text(&self) -> Option<&SharedString> {
        match self {
            Self::Text(text) | Self::Number(text) | Self::Icon { label: text, .. } => Some(text),
            Self::Check(_) | Self::Empty => None,
        }
    }
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) id: SharedString,
    pub(super) cells: Vec<Cell>,
}

/// A page of rows as the window shows it. Preparing a big one takes a while, so it is done off the main
/// thread.
#[derive(Debug)]
pub(super) struct Page {
    total: u32,
    rows: Vec<Row>,
}

impl Page {
    /// The core has checked that every row has a cell for each column.
    pub(super) fn of(page: TablePage, kinds: &[CellKind], texts: &Texts) -> Self {
        let rows = page.rows.into_iter().map(|row| {
            let cells = row
                .cells
                .into_iter()
                .zip(kinds)
                .map(|(cell, kind)| match (kind, cell) {
                    (CellKind::Text, TableCell::Label(label)) => {
                        Cell::Text(single_line(texts(label)))
                    }
                    (CellKind::Number, TableCell::Number(number)) => {
                        Cell::Number(format_number(number).into())
                    }
                    (CellKind::Check, TableCell::Check(checked)) => Cell::Check(checked),
                    (CellKind::Icon, TableCell::Icon(icon)) => Cell::Icon {
                        icon: icon.icon,
                        label: single_line(texts(icon.label)),
                    },
                    _ => Cell::Empty,
                });
            Row {
                id: row.id.into(),
                cells: cells.collect(),
            }
        });
        Self {
            total: page.total,
            rows: rows.collect(),
        }
    }
}

impl Page {
    /// How many rows the table has, and the rows of the page.
    pub(super) fn into_parts(self) -> (u32, Vec<Row>) {
        (self.total, self.rows)
    }
}

/// `12345.5` is `12,345.5`: the core writes a number in the language of the interface, English in the first
/// release (QA-4). A number that is too big to read is written with its exponent.
pub(super) fn format_number(number: f64) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number.is_infinite() {
        return if number > 0. { "∞" } else { "-∞" }.into();
    }
    if number.abs() >= 1e15 {
        return format!("{number:e}");
    }
    // `-0` is `0`.
    let number = if number == 0. { 0. } else { number };
    let text = number.to_string();
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    match fraction {
        Some(fraction) => format!("{sign}{grouped}.{fraction}"),
        None => format!("{sign}{grouped}"),
    }
}

/// A page to ask the plugin for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PageRequest {
    /// Of the table, not reused: the window drops the request by it.
    pub(super) number: u64,
    pub(super) page: u32,
    pub(super) sort: Option<TableSort>,
    /// The order the request is for; an answer of another one is dropped.
    order: u64,
}

impl PageRequest {
    /// The first row it asks for.
    pub(super) fn first(&self) -> u32 {
        self.page.saturating_mul(PAGE)
    }
}

#[derive(Debug, Default)]
struct PageState {
    rows: Option<Vec<Row>>,
    /// The request that was started for it and has not ended.
    asked: Option<u64>,
    /// The content changed after the rows came: they are shown until the new ones come.
    stale: bool,
    /// The last request ended with an error: it is not asked for again by itself.
    failed: bool,
}

impl PageState {
    fn is_wanted(&self) -> bool {
        self.asked.is_none() && !self.failed && (self.rows.is_none() || self.stale)
    }
}

#[derive(Debug)]
pub(super) struct Table {
    columns: Vec<Column>,
    /// How many rows the table has, from the last answer.
    total: Option<u32>,
    /// By the number of the page.
    pages: BTreeMap<u32, PageState>,
    sort: Option<TableSort>,
    /// Changes with the order: what was asked for another one is dropped.
    order: u64,
    last_request: u64,
    /// Why the last page could not be shown.
    error: Option<SharedString>,
    in_sight: Range<u32>,
    /// The row of the selection, if the window knows where it is.
    selected: Option<u32>,
    /// The id of the selected row, once its page came.
    selected_id: Option<SharedString>,
    /// The user moved to a row whose page has not come: the plugin is told `selected` when it comes.
    tell_selected: bool,
    /// The plugin selected a row by its id (`tool-windows.select`): it is selected when it comes, unless the
    /// user selects another one first.
    wanted: Option<SharedString>,
    /// The selected row is to be scrolled into sight.
    reveal: bool,
    requests: Vec<PageRequest>,
    cancelled: Vec<u64>,
}

impl Table {
    pub(super) fn new(columns: Vec<Column>) -> Self {
        let mut this = Self {
            columns,
            total: None,
            pages: BTreeMap::new(),
            sort: None,
            order: 0,
            last_request: 0,
            error: None,
            in_sight: 0..0,
            selected: None,
            selected_id: None,
            tell_selected: false,
            wanted: None,
            reveal: false,
            requests: Vec::new(),
            cancelled: Vec::new(),
        };
        this.want();
        this
    }

    pub(super) fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The kinds of the columns in their order, for preparing a page.
    pub(super) fn kinds(&self) -> Vec<CellKind> {
        self.columns.iter().map(|column| column.kind).collect()
    }

    /// The user made a column this wide.
    pub(super) fn set_width(&mut self, column: usize, width: f32) {
        if let Some(column) = self.columns.get_mut(column) {
            column.width = Some(width);
        }
    }

    /// The rows the table has, the ones that have not come too.
    pub(super) fn row_count(&self) -> usize {
        self.total.unwrap_or(0) as usize
    }

    /// The plugin said how many rows there are.
    pub(super) fn has_content(&self) -> bool {
        self.total.is_some()
    }

    /// Why the last page could not be shown, if it could not.
    pub(super) fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// The row, if its page came.
    pub(super) fn row(&self, index: u32) -> Option<&Row> {
        let page = self.pages.get(&(index / PAGE))?.rows.as_ref()?;
        page.get((index % PAGE) as usize)
    }

    pub(super) fn sort(&self) -> Option<&TableSort> {
        self.sort.as_ref()
    }

    pub(super) fn selected(&self) -> Option<u32> {
        self.selected
    }

    /// What a command with the parameter `element` gets.
    pub(super) fn selected_id(&self) -> Option<&SharedString> {
        self.selected_id.as_ref()
    }

    /// The rows the window shows: the pages around them are asked for, the others are let go.
    pub(super) fn show(&mut self, in_sight: Range<u32>) {
        if self.in_sight != in_sight {
            self.in_sight = in_sight;
            self.want();
        }
    }

    /// There are pages to ask for, or requests to drop.
    pub(super) fn has_requests(&self) -> bool {
        !self.requests.is_empty() || !self.cancelled.is_empty()
    }

    /// The pages to ask the plugin for now.
    pub(super) fn take_requests(&mut self) -> Vec<PageRequest> {
        std::mem::take(&mut self.requests)
    }

    /// The requests whose answers are not needed any more: the window drops them, which cancels them.
    pub(super) fn take_cancelled(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.cancelled)
    }

    /// The selected row, once, when it is to be scrolled into sight.
    pub(super) fn take_reveal(&mut self) -> Option<u32> {
        let reveal = std::mem::take(&mut self.reveal);
        self.selected.filter(|_| reveal)
    }

    /// The answer to a request; the plugin is told `selected` if the user moved to a row of it before it came.
    pub(super) fn loaded(
        &mut self,
        request: &PageRequest,
        answer: Result<Page, SharedString>,
    ) -> Option<ToolWindowEvent> {
        let state = self.pages.get_mut(&request.page);
        let state = state.filter(|state| state.asked == Some(request.number));
        let Some(state) = state.filter(|_| request.order == self.order) else {
            return None; // of another order, or let go
        };
        state.asked = None;
        let page = match answer {
            Ok(page) => page,
            Err(error) => {
                state.failed = true;
                self.error = Some(error);
                return None;
            }
        };
        state.rows = Some(page.rows);
        self.error = None;
        self.set_total(page.total);
        let event = self.find_selection(request.page);
        self.want();
        event
    }

    /// The table got shorter or longer: what is past its end goes.
    fn set_total(&mut self, total: u32) {
        self.total = Some(total);
        let last_page = total.div_ceil(PAGE);
        let gone: Vec<u32> = self
            .pages
            .range(last_page..)
            .map(|(&page, _)| page)
            .collect();
        for page in gone {
            self.let_go(page);
        }
        if self.selected.is_some_and(|selected| selected >= total) {
            self.selected = None;
        }
        self.in_sight.end = self.in_sight.end.min(total);
        self.in_sight.start = self.in_sight.start.min(self.in_sight.end);
    }

    /// Where the selection is in a page that came: the row the plugin selected, the selected row by its id, or
    /// the row the user moved to before it came.
    fn find_selection(&mut self, page: u32) -> Option<ToolWindowEvent> {
        let first = page * PAGE;
        let rows = self.pages.get(&page)?.rows.as_ref()?;
        let index_of = |id: &SharedString| {
            let index = rows.iter().position(|row| row.id == *id)?;
            Some(first + index as u32)
        };
        if let Some(wanted) = &self.wanted
            && let Some(index) = index_of(wanted)
        {
            self.selected = Some(index);
            self.selected_id = self.wanted.take();
            self.tell_selected = false;
            self.reveal = true;
            return None; // the plugin chose it itself
        }
        let in_page = |index: u32| (first..first + rows.len() as u32).contains(&index);
        match (&self.selected_id, self.selected) {
            (Some(id), selected) => {
                if let Some(index) = index_of(id) {
                    self.selected = Some(index);
                } else if selected.is_some_and(in_page) {
                    // It moved to a page that has not come, or it is gone.
                    self.selected = None;
                }
                None
            }
            (None, Some(selected)) if in_page(selected) => {
                let id = rows[(selected - first) as usize].id.clone();
                self.selected_id = Some(id.clone());
                std::mem::take(&mut self.tell_selected)
                    .then(|| ToolWindowEvent::Selected(id.into()))
            }
            (None, _) => None,
        }
    }

    /// The content changed: the rows in sight are asked for again and shown until the new ones come.
    pub(super) fn refresh(&mut self) {
        for state in self.pages.values_mut() {
            state.stale = true;
            state.failed = false;
        }
        self.error = None;
        if self.total.is_none() {
            self.pages.clear();
        }
        self.want();
    }

    /// Asks again for what could not be loaded.
    pub(super) fn retry(&mut self) {
        for state in self.pages.values_mut() {
            state.failed = false;
        }
        self.error = None;
        self.want();
    }

    /// A click on the title of a column: its rows in ascending order, then descending, then in the order of
    /// the plugin. What came is of the old order: it goes, and the rows in sight are asked for again.
    pub(super) fn sort_by(&mut self, column: usize) -> bool {
        let Some(column) = self.columns.get(column).filter(|column| column.sortable) else {
            return false;
        };
        let by = column.id.to_string();
        self.sort = match self.sort.take() {
            Some(sort) if sort.by == by && !sort.descending => Some(TableSort {
                by,
                descending: true,
            }),
            Some(sort) if sort.by == by => None,
            _ => Some(TableSort {
                by,
                descending: false,
            }),
        };
        self.order += 1;
        let asked = self.pages.values().filter_map(|state| state.asked);
        self.cancelled.extend(asked);
        self.pages.clear();
        self.error = None;
        // Where the selected row is in the new order, its page says.
        self.selected = None;
        self.tell_selected = false;
        self.in_sight = 0..self.in_sight.len() as u32;
        self.want();
        true
    }

    /// The user selected a row; the plugin is told when the window knows its id.
    pub(super) fn select(&mut self, index: u32) -> Option<ToolWindowEvent> {
        if index >= self.total? {
            return None;
        }
        self.wanted = None;
        self.selected = Some(index);
        let Some(row) = self.row(index) else {
            self.selected_id = None;
            self.tell_selected = true;
            self.want();
            return None;
        };
        let id = row.id.clone();
        self.tell_selected = false;
        if self.selected_id.as_ref() == Some(&id) {
            return None;
        }
        self.selected_id = Some(id.clone());
        Some(ToolWindowEvent::Selected(id.into()))
    }

    /// Moves the selection by some rows within the table; without one selects the first row in sight.
    pub(super) fn select_by(&mut self, rows: i64) -> Option<ToolWindowEvent> {
        let last = self.total?.checked_sub(1)?;
        let Some(selected) = self.selected else {
            return self.select(self.in_sight.start.min(last));
        };
        let target = (i64::from(selected) + rows).clamp(0, i64::from(last));
        self.select(target as u32)
    }

    pub(super) fn select_first(&mut self) -> Option<ToolWindowEvent> {
        self.select(0)
    }

    pub(super) fn select_last(&mut self) -> Option<ToolWindowEvent> {
        let last = self.total?.checked_sub(1)?;
        self.select(last)
    }

    /// The plugin selects a row by its id: now, if its page is here, else when it comes.
    pub(super) fn select_id(&mut self, id: &str) {
        let id = SharedString::new(id);
        let found = self.pages.iter().find_map(|(&page, state)| {
            let rows = state.rows.as_ref()?;
            let index = rows.iter().position(|row| row.id == id)?;
            Some(page * PAGE + index as u32)
        });
        match found {
            Some(index) => {
                self.selected = Some(index);
                self.selected_id = Some(id);
                self.wanted = None;
                self.reveal = true;
            }
            None => self.wanted = Some(id),
        }
        self.tell_selected = false;
    }

    /// Enter or a double click on the selected row.
    pub(super) fn activate_selected(&self) -> Option<ToolWindowEvent> {
        let row = self.row(self.selected?)?;
        Some(ToolWindowEvent::Activated(row.id.to_string()))
    }

    /// The user checked or cleared a check box: it shows at once, and the plugin is told.
    pub(super) fn toggle(&mut self, index: u32, column: usize) -> Option<ToolWindowEvent> {
        let column_id = self.columns.get(column)?.id.to_string();
        let page = self.pages.get_mut(&(index / PAGE))?.rows.as_mut()?;
        let row = page.get_mut((index % PAGE) as usize)?;
        let Some(Cell::Check(checked)) = row.cells.get_mut(column) else {
            return None;
        };
        *checked = !*checked;
        Some(ToolWindowEvent::Checked(CheckChange {
            element: row.id.to_string(),
            cell: Some(column_id),
            checked: *checked,
        }))
    }

    /// Space: the first check box of the selected row.
    pub(super) fn toggle_selected(&mut self) -> Option<ToolWindowEvent> {
        let selected = self.selected?;
        let columns = &mut self.columns.iter();
        let column = columns.position(|column| column.kind == CellKind::Check)?;
        self.toggle(selected, column)
    }

    /// The pages around the rows in sight are asked for; requests far from them are dropped and the pages
    /// farthest from them let go.
    fn want(&mut self) {
        let Some(total) = self.total else {
            // How many rows there are, the first page says.
            let state = self.pages.entry(0).or_default();
            if state.is_wanted() {
                self.ask(0);
            }
            return;
        };
        if total == 0 {
            return;
        }
        // A screen above and below what is in sight, so that scrolling finds the rows there.
        let screen = self.in_sight.len().max(1) as u32;
        let from = self.in_sight.start.saturating_sub(screen).min(total - 1);
        let to = self
            .in_sight
            .end
            .saturating_add(screen)
            .clamp(from + 1, total);
        let wanted = from / PAGE..(to - 1) / PAGE + 1;
        // The page of the selection, so that the plugin learns its id.
        let selection = self
            .selected
            .filter(|_| self.tell_selected)
            .map(|index| index / PAGE);
        for page in wanted.clone().chain(selection) {
            if self.pages.entry(page).or_default().is_wanted() {
                self.ask(page);
            }
        }
        let near = wanted.start.saturating_sub(1)..wanted.end + 1;
        let far: Vec<u32> = self
            .pages
            .iter()
            .filter(|(page, state)| {
                !near.contains(page) && Some(**page) != selection && state.asked.is_some()
            })
            .map(|(&page, _)| page)
            .collect();
        for page in far {
            if let Some(state) = self.pages.get_mut(&page) {
                self.cancelled.extend(state.asked.take());
            }
            self.forget_if_empty(page);
        }
        self.keep_near(&wanted);
    }

    fn ask(&mut self, page: u32) {
        self.last_request += 1;
        let state = self.pages.entry(page).or_default();
        state.asked = Some(self.last_request);
        state.stale = false;
        self.requests.push(PageRequest {
            number: self.last_request,
            page,
            sort: self.sort.clone(),
            order: self.order,
        });
    }

    /// At most [`KEPT_PAGES`] pages out of sight, the nearest ones.
    fn keep_near(&mut self, wanted: &Range<u32>) {
        let distance = |page: u32| match page < wanted.start {
            true => wanted.start - page,
            false => page.saturating_sub(wanted.end - 1),
        };
        let mut kept: Vec<u32> = self
            .pages
            .iter()
            .filter(|(page, state)| state.rows.is_some() && !wanted.contains(*page))
            .map(|(&page, _)| page)
            .collect();
        if kept.len() <= KEPT_PAGES {
            return;
        }
        kept.sort_by_key(|&page| distance(page));
        for page in kept.split_off(KEPT_PAGES) {
            self.let_go(page);
        }
    }

    fn let_go(&mut self, page: u32) {
        if let Some(state) = self.pages.remove(&page) {
            self.cancelled.extend(state.asked);
        }
    }

    fn forget_if_empty(&mut self, page: u32) {
        let empty = self
            .pages
            .get(&page)
            .is_some_and(|state| state.rows.is_none() && state.asked.is_none() && !state.failed);
        if empty {
            self.pages.remove(&page);
        }
    }
}

#[cfg(test)]
mod tests;

//! The table of a tool window, drawn by the core from what the plugin says (PL-9, AR-5): `DataTable` of
//! gpui-kit 0.11.0 with a delegate that asks the plugin for pages of rows around the visible ones.
//!
//! The plugin answers on another thread (here a task of the background executor stands for the call of the
//! WASM instance); the frame never waits: a row that has not come is drawn as `…`.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    component::{
        ActiveTheme as _, StyledExt as _,
        checkbox::Checkbox,
        table::{Column, ColumnSort, TableDelegate, TableState},
    },
    div,
};
use rust_i18n::t;

use crate::content::{ColumnKind, Label, TableCell, TableContent, TableEvent, TablePage, TableRow, TableSort};

/// Rows asked for at once: about ten screens of a tool window.
pub const PAGE: usize = 200;

/// The plugin's side: `table-rows(window, sort, offset, count)`. Called on a thread of the background.
pub type RowSource = Arc<dyn Fn(Option<TableSort>, usize, usize) -> TablePage + Send + Sync>;

pub struct PluginTable {
    content: TableContent,
    titles: Vec<SharedString>,
    source: RowSource,
    total: Option<usize>,
    pages: HashMap<usize, Vec<TableRow>>,
    asked: HashSet<usize>,
    sort: Option<TableSort>,
    /// Pages asked so far: what the test and the report count.
    pub requests: usize,
    /// Rows of the answers that came after the order changed: dropped.
    pub stale_answers: usize,
    generation: u64,
    pub events: Vec<TableEvent>,
    /// The rows the table showed last: the delegate cannot read its table while the table calls it.
    visible: Range<usize>,
    /// Text of a message of the plugin: the core looks it up in the registry (`Registry::message`).
    resolve: Arc<dyn Fn(&str) -> String + Send + Sync>,
}

impl PluginTable {
    pub fn new(
        content: TableContent,
        source: RowSource,
        resolve: Arc<dyn Fn(&str) -> String + Send + Sync>,
    ) -> Self {
        let titles = content.columns.iter().map(|column| resolve(&column.title_key).into()).collect();
        Self {
            content,
            titles,
            source,
            total: None,
            pages: HashMap::new(),
            asked: HashSet::new(),
            sort: None,
            requests: 0,
            stale_answers: 0,
            generation: 0,
            events: Vec::new(),
            visible: 0..0,
            resolve,
        }
    }

    pub fn total(&self) -> Option<usize> {
        self.total
    }

    pub fn row(&self, row_ix: usize) -> Option<&TableRow> {
        self.pages.get(&(row_ix / PAGE))?.get(row_ix % PAGE)
    }

    /// Asks for the page with this row unless it is there or asked for.
    pub fn ask(&mut self, page: usize, cx: &mut Context<TableState<Self>>) {
        if self.pages.contains_key(&page) || !self.asked.insert(page) {
            return;
        }
        if self.total.is_some_and(|total| page * PAGE >= total.max(1)) {
            return;
        }
        self.requests += 1;
        let (source, sort, generation) = (self.source.clone(), self.sort, self.generation);
        let answer = cx.background_spawn(async move { source(sort, page * PAGE, PAGE) });
        cx.spawn(async move |table, cx| {
            let page_rows = answer.await;
            let _ = table.update(cx, |table, cx| {
                let this = table.delegate_mut();
                if this.generation != generation {
                    this.stale_answers += 1;
                    return;
                }
                this.total = Some(page_rows.total as usize);
                this.pages.insert(page, page_rows.rows);
                table.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn text(&self, label: &Label) -> SharedString {
        match label {
            Label::Data(text) => text.clone().into(),
            Label::Message { key, arguments } => {
                let mut text = (self.resolve)(key);
                for (name, value) in arguments {
                    text = text.replace(&format!("%{{{name}}}"), value);
                }
                text.into()
            }
        }
    }

    fn cell_text(&self, cell: &TableCell) -> SharedString {
        match cell {
            TableCell::Label(label) => self.text(label),
            TableCell::Number(number) => format_number(*number).into(),
            TableCell::Check(true) => "✓".into(),
            TableCell::Check(false) => "".into(),
        }
    }

    /// The user clicked a check box: shown at once, told to the plugin.
    pub fn check(&mut self, row_ix: usize, col_ix: usize, checked: bool) {
        let column = self.content.columns[col_ix].id.clone();
        if let Some(row) = self.pages.get_mut(&(row_ix / PAGE)).and_then(|page| page.get_mut(row_ix % PAGE)) {
            row.cells[col_ix] = TableCell::Check(checked);
            self.events.push(TableEvent::Checked { row: row.id.clone(), column, checked });
        }
    }
}

/// `12345.5` → `12,345.5`: the core writes numbers with the separators of the language (English here).
pub fn format_number(number: f64) -> String {
    let text = if number.fract() == 0.0 { format!("{number:.0}") } else { format!("{number:.1}") };
    let (whole, fraction) = text.split_once('.').map_or((text.as_str(), None), |(w, f)| (w, Some(f)));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |digits| ("-", digits));
    let mut grouped = String::new();
    for (ix, digit) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    match fraction {
        Some(fraction) => format!("{sign}{grouped}.{fraction}"),
        None => format!("{sign}{grouped}"),
    }
}

impl TableDelegate for PluginTable {
    fn columns_count(&self, _: &App) -> usize {
        self.content.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.total.unwrap_or(0)
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let declared = &self.content.columns[col_ix];
        let mut column = Column::new(declared.id.clone(), self.titles[col_ix].clone());
        if let Some(width) = declared.width {
            column = column.width(gpui_kit::px(width as f32));
        }
        if declared.kind == ColumnKind::Number {
            column = column.text_right();
        }
        if declared.kind == ColumnKind::Check {
            column = column.selectable(false).resizable(false);
        }
        if declared.sortable {
            column = column.sortable();
        }
        column
    }

    fn perform_sort(&mut self, col_ix: usize, sort: ColumnSort, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some(TableSort { column: col_ix, descending: false }),
            ColumnSort::Descending => Some(TableSort { column: col_ix, descending: true }),
        };
        // Another order: what came is of the old one. The visible pages are asked for again.
        self.generation += 1;
        self.pages.clear();
        self.asked.clear();
        for page in pages_of(self.visible.clone()) {
            self.ask(page, cx);
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(cell) = self.row(row_ix).map(|row| row.cells[col_ix].clone()) else {
            return div().text_color(cx.theme().muted_foreground).child(t!("table.loading").to_string()).into_any_element();
        };
        match cell {
            TableCell::Check(checked) => {
                let table = cx.entity().downgrade();
                Checkbox::new(("check", row_ix * 64 + col_ix))
                    .checked(checked)
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = table.update(cx, |table, cx| {
                            table.delegate_mut().check(row_ix, col_ix, checked);
                            cx.notify();
                        });
                    })
                    .into_any_element()
            }
            // A number is right-aligned by its column only if the cell is not a flex row of its own.
            TableCell::Number(_) => div().w_full().flex().justify_end().child(self.cell_text(&cell)).into_any_element(),
            cell => div().h_flex().overflow_hidden().child(self.cell_text(&cell)).into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        self.row(row_ix).map(|row| self.cell_text(&row.cells[col_ix]))
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        div().size_full().text_color(cx.theme().muted_foreground).child(t!("table.empty").to_string())
    }

    fn loading(&self, _: &App) -> bool {
        self.total.is_none()
    }

    fn visible_rows_changed(&mut self, visible: Range<usize>, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.visible = visible.clone();
        for page in pages_of(visible) {
            self.ask(page, cx);
        }
    }

    fn cell_text(&self, row_ix: usize, col_ix: usize, _: &App) -> String {
        self.row(row_ix).map(|row| self.cell_text(&row.cells[col_ix]).to_string()).unwrap_or_default()
    }
}

/// The pages of the visible rows and one page after them: scrolling down finds the next rows there.
fn pages_of(visible: Range<usize>) -> Range<usize> {
    let first = visible.start / PAGE;
    let last = visible.end.saturating_sub(1) / PAGE + 1;
    first..last + 1
}

/// Makes the state of the table and asks for the first page: the table has no rows to make visible yet.
pub fn table(
    delegate: PluginTable,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Entity<TableState<PluginTable>> {
    cx.new(|cx| {
        let mut state = TableState::new(delegate, window, cx).row_selectable(true).sortable(true);
        state.delegate_mut().ask(0, cx);
        state
    })
}

use webcyclone_core::api::{
    texts::{Label, Message},
    tool_windows::{CellIcon, TableRow},
};

use super::*;

fn column(id: &str, kind: CellKind, sortable: bool) -> Column {
    Column {
        id: SharedString::new(id),
        title: SharedString::new(id),
        kind,
        width: None,
        sortable,
    }
}

/// A plugin with `total` rows `row-<n>` in its own order; it keeps what it was asked.
struct Plugin {
    table: Table,
    total: u32,
    /// `<first> <count>`, with ` by <column>` or ` by <column> descending`.
    asked: Vec<String>,
}

impl Plugin {
    fn new(total: u32) -> Self {
        let columns = vec![
            column("name", CellKind::Text, true),
            column("size", CellKind::Number, true),
            column("done", CellKind::Check, false),
        ];
        Self {
            table: Table::new(columns),
            total,
            asked: Vec::new(),
        }
    }

    fn page(&self, request: &PageRequest) -> TablePage {
        let descending = request.sort.as_ref().is_some_and(|sort| sort.descending);
        let first = request.first();
        let rows = (first..(first + PAGE).min(self.total)).map(|index| {
            let number = if descending {
                self.total - 1 - index
            } else {
                index
            };
            TableRow {
                id: format!("row-{number}"),
                cells: vec![
                    TableCell::Label(Label::Data(format!("row {number}"))),
                    TableCell::Number(f64::from(number)),
                    TableCell::Check(number.is_multiple_of(2)),
                ],
            }
        });
        TablePage {
            total: self.total,
            first,
            rows: rows.collect(),
        }
    }

    fn take_asked(&mut self) -> Vec<PageRequest> {
        let requests = self.table.take_requests();
        for request in &requests {
            let sort = match &request.sort {
                Some(sort) if sort.descending => format!(" by {} descending", sort.by),
                Some(sort) => format!(" by {}", sort.by),
                None => String::new(),
            };
            self.asked.push(format!("{} {PAGE}{sort}", request.first()));
        }
        requests
    }

    /// Answers every request, as long as there are some, and returns the events.
    fn answer(&mut self) -> Vec<ToolWindowEvent> {
        let mut events = Vec::new();
        loop {
            let requests = self.take_asked();
            if requests.is_empty() {
                return events;
            }
            for request in requests {
                let page = Page::of(self.page(&request), &self.table.kinds(), &texts);
                events.extend(self.table.loaded(&request, Ok(page)));
            }
        }
    }

    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.asked)
    }

    fn text(&self, index: u32) -> Option<String> {
        let row = self.table.row(index)?;
        row.cells[0].text().map(ToString::to_string)
    }
}

fn texts(label: Label) -> String {
    match label {
        Label::Data(data) => data,
        Label::Message(message) => format!("<{}>", message.key),
    }
}

#[test]
fn ru4_pl9_only_the_pages_around_the_rows_in_sight_are_asked_for() {
    let mut plugin = Plugin::new(1_000_000);
    // How many rows there are, the first page says.
    plugin.answer();
    assert_eq!(plugin.take(), ["0 100"]);
    assert_eq!(plugin.table.row_count(), 1_000_000);

    plugin.table.show(0..30);
    plugin.answer();
    assert!(plugin.take().is_empty(), "the first page has them");

    // Far down: the pages of the rows in sight and a screen around them, no more.
    plugin.table.show(500_090..500_120);
    plugin.answer();
    assert_eq!(plugin.take(), ["500000 100", "500100 100"]);
    assert_eq!(plugin.text(500_100).as_deref(), Some("row 500100"));
    assert_eq!(plugin.text(400_000), None, "never asked for");

    // Scrolling on finds the next rows asked for already.
    plugin.table.show(500_100..500_130);
    plugin.answer();
    assert!(plugin.take().is_empty());

    // The end of the table.
    plugin.table.show(999_980..1_000_000);
    plugin.answer();
    assert_eq!(plugin.take(), ["999900 100"]);
}

#[test]
fn ru4_ar4_a_page_that_went_out_of_sight_before_it_came_is_dropped() {
    let mut plugin = Plugin::new(10_000);
    plugin.answer();
    plugin.take();
    plugin.table.show(5_030..5_060);
    let asked = plugin.take_asked();
    assert_eq!(plugin.take(), ["5000 100"]);
    assert_eq!(asked.len(), 1);
    // The user scrolled on before the plugin answered.
    plugin.table.show(8_000..8_030);
    let cancelled = plugin.table.take_cancelled();
    assert_eq!(cancelled, [asked[0].number]);
    // An answer that comes anyway is not shown.
    let page = Page::of(plugin.page(&asked[0]), &plugin.table.kinds(), &texts);
    assert!(plugin.table.loaded(&asked[0], Ok(page)).is_none());
    assert_eq!(plugin.text(5_030), None);
    plugin.answer();
    assert_eq!(plugin.take(), ["7900 100", "8000 100"]);
}

#[test]
fn ru4_pl9_sorting_asks_for_the_rows_in_sight_again_and_drops_the_old_order() {
    let mut plugin = Plugin::new(1_000);
    plugin.answer();
    plugin.table.show(0..20);
    plugin.answer();
    plugin.take();
    assert!(plugin.table.select(3).is_some());

    // An answer of the old order is on its way when the user sorts.
    plugin.table.refresh();
    let old = plugin.take_asked();
    assert_eq!(plugin.take(), ["0 100"]);
    assert!(!plugin.table.sort_by(2), "a column that is not sortable");
    assert!(plugin.table.sort_by(1));
    assert_eq!(plugin.table.take_cancelled(), [old[0].number]);
    let page = Page::of(plugin.page(&old[0]), &plugin.table.kinds(), &texts);
    assert!(plugin.table.loaded(&old[0], Ok(page)).is_none());
    assert_eq!(plugin.text(0), None, "the old order is gone");
    plugin.answer();
    assert_eq!(plugin.take(), ["0 100 by size"]);

    // Ascending, descending, the order of the plugin.
    plugin.table.sort_by(1);
    plugin.answer();
    assert_eq!(plugin.take(), ["0 100 by size descending"]);
    assert_eq!(plugin.text(0).as_deref(), Some("row 999"));
    // The selected row is found by its id in the new order: not in sight now.
    assert_eq!(
        plugin.table.selected_id().map(|id| id.as_ref()),
        Some("row-3")
    );
    assert_eq!(plugin.table.selected(), None);
    plugin.table.sort_by(1);
    plugin.answer();
    assert_eq!(plugin.take(), ["0 100"]);
    assert_eq!(plugin.table.selected(), Some(3));
    assert!(plugin.table.sort().is_none());
}

#[test]
fn ru4_pl9_a_refresh_shows_the_old_rows_until_the_new_ones_come() {
    let mut plugin = Plugin::new(300);
    plugin.answer();
    plugin.table.show(0..20);
    plugin.answer();
    plugin.take();
    plugin.table.refresh();
    let asked = plugin.take_asked();
    assert_eq!(plugin.take(), ["0 100"]);
    assert_eq!(plugin.text(0).as_deref(), Some("row 0"), "until the answer");
    // The content changes again while the plugin answers: asked once more after the answer.
    plugin.table.refresh();
    assert!(plugin.take_asked().is_empty(), "one request at a time");
    plugin.total = 2;
    let page = Page::of(plugin.page(&asked[0]), &plugin.table.kinds(), &texts);
    plugin.table.loaded(&asked[0], Ok(page));
    assert_eq!(plugin.table.row_count(), 2);
    plugin.answer();
    assert_eq!(plugin.take(), ["0 100"]);
}

#[test]
fn ru4_pl9_the_keys_move_the_selection_and_the_plugin_learns_the_id_when_the_row_comes() {
    let mut plugin = Plugin::new(100_000);
    plugin.answer();
    plugin.table.show(0..30);
    plugin.answer();
    plugin.take();
    let selected = |id: &str| ToolWindowEvent::Selected(id.into());
    assert_eq!(
        plugin.table.select_by(1),
        Some(selected("row-0")),
        "the first row in sight"
    );
    assert_eq!(plugin.table.select_by(1), Some(selected("row-1")));
    assert_eq!(plugin.table.select_by(-5), Some(selected("row-0")));
    assert_eq!(plugin.table.select_by(29), Some(selected("row-29")));
    // End: the last row has not come.
    assert_eq!(plugin.table.select_last(), None);
    assert_eq!(plugin.table.selected(), Some(99_999));
    assert_eq!(plugin.table.selected_id(), None);
    assert_eq!(
        plugin.table.activate_selected(),
        None,
        "nothing to activate yet"
    );
    assert_eq!(plugin.answer(), [selected("row-99999")]);
    assert_eq!(plugin.take(), ["99900 100"]);
    assert_eq!(
        plugin.table.activate_selected(),
        Some(ToolWindowEvent::Activated("row-99999".into()))
    );
    assert_eq!(plugin.table.select_first(), Some(selected("row-0")));
    assert_eq!(plugin.table.select_by(-1), None, "at the top");
    assert_eq!(plugin.table.select(100_000), None, "past the end");
}

#[test]
fn ru4_pl9_the_plugin_selects_a_row_by_its_id_when_it_comes() {
    let mut plugin = Plugin::new(1_000);
    plugin.answer();
    plugin.table.select_id("row-500");
    assert_eq!(plugin.table.selected(), None, "not here yet");
    assert_eq!(plugin.table.take_reveal(), None);
    plugin.table.show(450..480);
    assert!(
        plugin.answer().is_empty(),
        "the plugin is not told what it did"
    );
    assert_eq!(plugin.table.selected(), Some(500));
    assert_eq!(plugin.table.take_reveal(), Some(500));
    assert_eq!(plugin.table.take_reveal(), None, "once");
    // Here already: at once.
    plugin.table.select_id("row-460");
    assert_eq!(plugin.table.selected(), Some(460));
    // The user chose first: the wish of the plugin is forgotten.
    plugin.table.select_id("row-900");
    plugin.table.select(470);
    plugin.table.show(880..910);
    plugin.answer();
    assert_eq!(plugin.table.selected(), Some(470));
}

#[test]
fn ru4_pl9_a_check_box_is_checked_at_once_and_the_plugin_is_told() {
    let mut plugin = Plugin::new(10);
    plugin.answer();
    let checked = |row: &str, checked| {
        Some(ToolWindowEvent::Checked(CheckChange {
            element: row.into(),
            cell: Some("done".into()),
            checked,
        }))
    };
    assert_eq!(plugin.table.toggle(3, 2), checked("row-3", true));
    assert_eq!(plugin.table.row(3).unwrap().cells[2], Cell::Check(true));
    assert_eq!(plugin.table.toggle(3, 1), None, "not a check box");
    assert_eq!(plugin.table.toggle_selected(), None, "nothing selected");
    plugin.table.select(4);
    assert_eq!(plugin.table.toggle_selected(), checked("row-4", false));
    assert_eq!(plugin.table.toggle_selected(), checked("row-4", true));
}

#[test]
fn ru4_rel1_a_page_that_cannot_be_loaded_says_why_and_is_asked_again_on_retry() {
    let mut plugin = Plugin::new(10);
    let asked = plugin.take_asked();
    plugin.table.loaded(&asked[0], Err("broken".into()));
    assert_eq!(
        plugin.table.error().map(|error| error.as_ref()),
        Some("broken")
    );
    assert!(!plugin.table.has_content());
    plugin.table.show(0..1);
    assert!(plugin.take_asked().is_empty(), "not asked again by itself");
    plugin.table.retry();
    plugin.answer();
    assert_eq!(plugin.table.error(), None);
    assert_eq!(plugin.table.row_count(), 10);
}

#[test]
fn ru4_ar4_the_pages_out_of_sight_are_let_go() {
    let mut plugin = Plugin::new(1_000_000);
    plugin.answer();
    for screen in 0..100 {
        let top = screen * 5_000;
        plugin.table.show(top..top + 30);
        plugin.answer();
    }
    // 20 out of sight and the ones in sight, of the 100 screens that were seen.
    let kept = plugin
        .table
        .pages
        .values()
        .filter(|state| state.rows.is_some());
    let kept = kept.count();
    assert!(kept <= 22, "{kept} pages are kept");
}

#[test]
fn ru4_qa4_a_cell_is_shown_as_its_column_says() {
    let columns = [
        column("text", CellKind::Text, false),
        column("number", CellKind::Number, false),
        column("check", CellKind::Check, false),
        column("icon", CellKind::Icon, false),
    ];
    let kinds: Vec<CellKind> = columns.iter().map(|column| column.kind).collect();
    let icon = Icon::Action(webcyclone_core::api::icons::ActionIcon::Run);
    let row = |cells| TableRow {
        id: "a".into(),
        cells,
    };
    let page = TablePage {
        total: 2,
        first: 0,
        rows: vec![
            row(vec![
                TableCell::Label(Label::Message(Message::new("state.running"))),
                TableCell::Number(1234567.25),
                TableCell::Check(true),
                TableCell::Icon(CellIcon {
                    icon: icon.clone(),
                    label: Label::Data("two\nlines".into()),
                }),
            ]),
            // Of other kinds: empty.
            row(vec![
                TableCell::Number(1.),
                TableCell::Check(false),
                TableCell::Label(Label::Data("x".into())),
                TableCell::Number(2.),
            ]),
        ],
    };
    let page = Page::of(page, &kinds, &texts);
    assert_eq!(
        page.rows[0].cells,
        [
            Cell::Text("<state.running>".into()),
            Cell::Number("1,234,567.25".into()),
            Cell::Check(true),
            Cell::Icon {
                icon,
                label: "two lines".into()
            },
        ]
    );
    assert!(page.rows[1].cells.iter().all(|cell| *cell == Cell::Empty));
}

#[test]
fn ru4_qa4_numbers_are_written_in_the_language_of_the_interface() {
    let cases = [
        (0., "0"),
        (-0., "0"),
        (7., "7"),
        (999., "999"),
        (1000., "1,000"),
        (-1234567., "-1,234,567"),
        (12345.5, "12,345.5"),
        (0.25, "0.25"),
        (1e15, "1e15"),
        (f64::NAN, "NaN"),
        (f64::NEG_INFINITY, "-∞"),
    ];
    for (number, text) in cases {
        assert_eq!(format_number(number), text, "{number}");
    }
}

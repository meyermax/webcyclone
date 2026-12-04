//! The table, the form and the clipboard on the test executor of GPUI (no window of the system, no clipboard
//! of the system: the test platform keeps its clipboard in memory).

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, component::table::{ColumnSort, TableDelegate as _}};
use webcyclone_stage4_views_probe::{
    clipboard,
    content::{TableCell, TableEvent, Value},
    form::PluginForm,
    sample,
    shell::Surface,
    table::{self, PAGE, PluginTable},
};

fn surface(cx: &mut TestAppContext, rows: usize) -> (gpui_kit::Entity<Surface>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let (content, source) = sample::big_table(rows);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let table = table::table(PluginTable::new(content, source, sample::resolve()), window, cx);
        let form = cx.new(|cx| PluginForm::new(sample::form(), sample::resolve(), window, cx));
        Surface { table, form: Some(form) }
    });
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(700.)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    (view, cx)
}

#[gpui_kit::test]
fn pl9_a_table_of_10000_rows_asks_only_for_the_pages_it_shows(cx: &mut TestAppContext) {
    let (view, cx) = surface(cx, 10_000);
    let table = cx.read(|cx| view.read(cx).table.clone());
    let (total, requests, first) = cx.read(|cx| {
        let delegate = table.read(cx).delegate();
        (delegate.total(), delegate.requests, delegate.row(0).map(|row| row.id.clone()))
    });
    assert_eq!(total, Some(10_000));
    assert!(requests <= 2, "pages asked for at the top: {requests}");
    assert_eq!(first.as_deref(), Some("todo-0"));

    cx.update(|_, cx| table.update(cx, |table, cx| table.scroll_to_row(5_000, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    let (requests, middle) = cx.read(|cx| {
        let delegate = table.read(cx).delegate();
        (delegate.requests, delegate.row(5_000).map(|row| row.id.clone()))
    });
    assert!(requests <= 5, "pages asked for after a jump to the middle: {requests}");
    assert_eq!(middle.as_deref(), Some("todo-5000"));
    let pages = 10_000_usize.div_ceil(PAGE);
    assert!(requests < pages, "{requests} of {pages}");

    // Another order: the plugin sorts, the core asks for the visible pages again.
    cx.update(|window, cx| {
        table.update(cx, |table, cx| table.delegate_mut().perform_sort(1, ColumnSort::Ascending, window, cx))
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    let (visible, sorted) = cx.read(|cx| {
        let table = table.read(cx);
        let visible = table.visible_range().rows().clone();
        let lines: Vec<f64> = visible
            .clone()
            .filter_map(|row| match table.delegate().row(row)?.cells[1] {
                TableCell::Number(line) => Some(line),
                _ => None,
            })
            .collect();
        (visible, lines)
    });
    assert!(!sorted.is_empty(), "rows of the new order at {visible:?}");
    assert!(sorted.windows(2).all(|pair| pair[0] <= pair[1]), "{sorted:?}");
}

#[gpui_kit::test]
fn pl9_a_check_box_is_shown_at_once_and_told_to_the_plugin(cx: &mut TestAppContext) {
    let (view, cx) = surface(cx, 100);
    let table = cx.read(|cx| view.read(cx).table.clone());
    cx.update(|_, cx| table.update(cx, |table, cx| {
        table.delegate_mut().check(3, 4, true);
        cx.notify();
    }));
    let (cell, events) = cx.read(|cx| {
        let delegate = table.read(cx).delegate();
        (delegate.row(3).unwrap().cells[4].clone(), delegate.events.clone())
    });
    assert_eq!(cell, TableCell::Check(true));
    assert_eq!(events, [TableEvent::Checked { row: "todo-3".into(), column: "done".into(), checked: true }]);
}

#[gpui_kit::test]
fn pl9_a_form_runs_the_command_of_the_plugin_with_its_values(cx: &mut TestAppContext) {
    let (view, cx) = surface(cx, 10);
    let form = cx.read(|cx| view.read(cx).form.clone().unwrap());
    let submitted = cx.update(|_, cx| form.update(cx, |form, cx| form.submit(cx))).expect("the values fit");
    assert_eq!(submitted.command, "acme.todo.configure");
    assert_eq!(
        submitted.arguments,
        [
            ("pattern".to_owned(), Value::Text("TODO|FIXME".into())),
            ("limit".to_owned(), Value::Integer(1000)),
            ("tests".to_owned(), Value::Boolean(true)),
            ("severity".to_owned(), Value::Text("warning".into())),
        ]
    );
    // The number field of gpui-kit has a mask: letters are not taken at all.
    let kept = cx.update(|window, cx| {
        form.update(cx, |form, cx| {
            form.set_text("limit", "ten", window, cx);
            form.submit(cx).map(|submitted| submitted.arguments[1].clone())
        })
    });
    assert_eq!(kept, Some(("limit".to_owned(), Value::Integer(1000))));
    for (text, error) in [("0", "At least 1"), ("2.5", "Not a whole number"), ("100001", "At most 100000")] {
        let refused = cx.update(|window, cx| {
            form.update(cx, |form, cx| {
                form.set_text("limit", text, window, cx);
                form.submit(cx)
            })
        });
        assert_eq!(refused, None, "{text}");
        let shown = cx.read(|cx| form.read(cx).error("limit").map(|error| error.to_string()));
        assert_eq!(shown.as_deref(), Some(error), "{text}");
    }
    let refused = cx.update(|window, cx| {
        form.update(cx, |form, cx| {
            form.set_text("limit", "", window, cx);
            form.set_text("pattern", "", window, cx);
            form.set_check("tests", false);
            form.submit(cx)
        })
    });
    assert_eq!(refused, None);
    let shown = cx.read(|cx| form.read(cx).error("pattern").map(|error| error.to_string()));
    assert_eq!(shown.as_deref(), Some("Required"));
    let submitted = cx.update(|window, cx| {
        form.update(cx, |form, cx| {
            form.set_text("pattern", "XXX", window, cx);
            form.submit(cx)
        })
    });
    let arguments = submitted.expect("an empty optional number is no argument").arguments;
    assert_eq!(arguments.len(), 3, "{arguments:?}");
    assert!(arguments.contains(&("tests".to_owned(), Value::Boolean(false))));
}

#[gpui_kit::test]
fn pl14_the_clipboard_is_a_service_of_the_core_outside_of_the_main_thread(cx: &mut TestAppContext) {
    let (service, requests) = clipboard::clipboard();
    cx.update(|cx| clipboard::serve(requests, cx));
    let plugin = service.clone();
    let task = cx.background_spawn(async move {
        let before = plugin.read_text().await;
        plugin.write_text("from the plugin".into()).await.unwrap();
        let after = plugin.read_text().await;
        let too_big = plugin.write_text("x".repeat(clipboard::MAX_TEXT + 1)).await;
        (before, after, too_big)
    });
    cx.run_until_parked();
    let (before, after, too_big) = cx.foreground_executor().block_test(task);
    assert_eq!(before, Ok(None));
    assert_eq!(after, Ok(Some("from the plugin".into())));
    assert_eq!(too_big, Err(clipboard::ClipboardError::TooBig(clipboard::MAX_TEXT + 1)));
    let seen = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(seen.as_deref(), Some("from the plugin"), "the clipboard of the platform");
}

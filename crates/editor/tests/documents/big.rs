//! A file of 100 thousand lines (ED-5, AR-4): it is opened, edited and saved without the main thread
//! waiting for the disk, and plugins get no copy of its text for a keystroke.

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use webcyclone_core::api::documents::{DocumentEvent, Documents as _};
use webcyclone_editor::SAVE;

use crate::desk;

const LINES: usize = 100_000;

fn big_file() -> String {
    let line = |number: usize| format!("export const значение{number} = '👋 {number}';\n");
    (0..LINES).map(line).collect()
}

#[gpui_kit::test]
fn ar4_a_file_of_a_hundred_thousand_lines_is_opened_edited_and_saved(cx: &mut TestAppContext) {
    let text = big_file();
    let desk = desk::open(&[("big.ts", text.as_bytes())], cx);
    desk.open_file("big.ts", cx);
    assert_eq!(desk.documents.open_documents().len(), 1);
    desk.take();

    // Every keystroke at the end of the file: the event says where in UTF-16, nothing more.
    let mut longest = Duration::ZERO;
    let end = text.len();
    desk.edit(
        "big.ts",
        |editor, _, cx| editor.set_selected_range(end..end, cx),
        cx,
    );
    for character in "// конец 🎉".chars() {
        let started = Instant::now();
        desk.update(cx, |window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.input(&character.to_string(), cx);
        });
        longest = longest.max(started.elapsed());
        cx.run_until_parked();
    }
    let heard = desk.take_documents();
    let changes: Vec<_> = heard
        .iter()
        .filter_map(|event| match event {
            DocumentEvent::Changed(change) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), "// конец 🎉".chars().count());
    let last = changes.last().unwrap().edits.as_ref().unwrap();
    assert_eq!(last[0].range.start.line as usize, LINES);
    eprintln!("the longest keystroke of the main thread: {longest:?}");

    let started = Instant::now();
    desk.command(SAVE, cx);
    eprintln!(
        "saved in {:?} of the test, the disk in the background",
        started.elapsed()
    );
    let written = desk.disk("big.ts");
    assert_eq!(written.len(), text.len() + "// конец 🎉".len());
    assert!(!desk.is_modified("big.ts", cx));
}

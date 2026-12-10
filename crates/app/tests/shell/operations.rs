//! The indicator of operations in the status bar and its list (UI-10, docs/decisions/0115): what the core says runs
//! is drawn once it has gone on long enough, the list shows every operation, a person stops one with its button.

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use gpui_kit::{
    TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::{
    CoreText, Operation, OperationText, SHOWN_AFTER, SHOWN_AT_LEAST, TOLD_EVERY,
};
use webcyclone_ui::{
    SHOW_BACKGROUND_OPERATIONS,
    operations::{
        GOING_ON_ID, INDICATOR_BAR_ID, INDICATOR_ID, LIST_ID, MORE_ID, detail_id, operation_bar_id,
        operation_id, stop_id,
    },
};

use crate::harness::{self, Shell};

fn data(text: &str) -> OperationText {
    OperationText::Core(CoreText::Data(text.into()))
}

impl Shell {
    fn find(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        cx: &mut TestAppContext,
    ) -> Option<ElementSnapshot> {
        let id = id.into();
        self.update(cx, |window, _| window.try_find(id))
    }

    fn label(&self, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) -> Option<String> {
        let element = self.find(id, cx)?;
        Some(element.label().unwrap_or_default().to_owned())
    }

    /// Lets the time of the test go by, and draws.
    fn wait(&self, duration: Duration, cx: &mut TestAppContext) {
        cx.executor().advance_clock(duration);
        self.settle(cx);
    }

    fn begin(&self, title: &str) -> Operation {
        self.operations.begin(data(title))
    }

    /// The command of Find Action, as a person runs it.
    fn show_operations(&self, cx: &mut TestAppContext) {
        let call = self
            .calls
            .run_command_by_person(SHOW_BACKGROUND_OPERATIONS, Vec::new())
            .unwrap();
        harness::result(call, cx).unwrap();
        self.settle(cx);
    }

    fn list_is_open(&self, cx: &mut TestAppContext) -> bool {
        self.update(cx, |_, cx| {
            self.main_window.read(cx).is_operations_list_open()
        })
    }
}

#[gpui_kit::test]
fn ui10_an_operation_shorter_than_the_threshold_is_never_drawn(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    let operation = shell.begin("short");
    shell.wait(SHOWN_AFTER - Duration::from_millis(50), cx);
    assert!(
        shell.find(INDICATOR_ID, cx).is_none(),
        "drawn before {SHOWN_AFTER:?}"
    );
    drop(operation);
    shell.wait(SHOWN_AT_LEAST * 2, cx);
    assert!(
        shell.find(INDICATOR_ID, cx).is_none(),
        "an operation that ended before {SHOWN_AFTER:?} blinked"
    );
}

#[gpui_kit::test]
fn ui10_a_longer_one_is_drawn_and_goes_after_its_end(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    assert!(
        shell.find(INDICATOR_ID, cx).is_none(),
        "nothing runs: no indicator"
    );
    let operation = shell.begin("Indexing the project");
    shell.wait(SHOWN_AFTER + TOLD_EVERY, cx);
    assert_eq!(
        shell.label(INDICATOR_ID, cx).as_deref(),
        Some("Indexing the project")
    );
    assert!(
        shell.find(MORE_ID, cx).is_none(),
        "one operation has no number"
    );
    assert_eq!(
        shell.label(INDICATOR_BAR_ID, cx).as_deref(),
        Some("In progress"),
        "a fraction that is not known"
    );
    assert!(
        shell.find(GOING_ON_ID, cx).is_some(),
        "the segment that goes to and fro"
    );
    operation.report(None, Some(0.4));
    shell.wait(TOLD_EVERY, cx);
    assert_eq!(
        shell.label(INDICATOR_BAR_ID, cx).as_deref(),
        Some("40% done")
    );
    assert!(
        shell.find(GOING_ON_ID, cx).is_none(),
        "a known fraction fills the bar"
    );
    drop(operation);
    shell.wait(SHOWN_AT_LEAST + TOLD_EVERY, cx);
    assert!(
        shell.find(INDICATOR_ID, cx).is_none(),
        "it went with its end"
    );
}

#[gpui_kit::test]
fn ui10_several_operations_show_the_one_shown_longest_and_their_number(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    let first = shell.begin("first");
    shell.wait(Duration::from_millis(100), cx);
    let _second = shell.begin("second");
    let _third = shell.begin("third");
    shell.wait(SHOWN_AFTER + TOLD_EVERY, cx);
    assert_eq!(shell.label(INDICATOR_ID, cx).as_deref(), Some("first"));
    assert_eq!(shell.label(MORE_ID, cx).as_deref(), Some("+2"));
    first.fail();
    shell.wait(TOLD_EVERY, cx);
    assert_eq!(
        shell.label(INDICATOR_ID, cx).as_deref(),
        Some("second"),
        "one that failed goes at once"
    );
    assert_eq!(shell.label(MORE_ID, cx).as_deref(), Some("+1"));
}

#[gpui_kit::test]
fn ui10_the_list_shows_every_operation_with_what_it_does_and_its_bar(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    shell.show_operations(cx);
    assert!(!shell.list_is_open(cx), "without operations nothing opens");
    let fetching = shell.begin("Fetching origin");
    fetching.report(Some(data("Receiving objects")), Some(0.25));
    let indexing = shell.begin("Indexing");
    shell.wait(SHOWN_AFTER + TOLD_EVERY, cx);
    let ids = [fetching.id(), indexing.id()];
    shell.show_operations(cx);
    assert!(
        shell.find(LIST_ID, cx).is_some(),
        "Show Background Operations opens the list"
    );
    let titles = ids.map(|id| shell.label(operation_id(id), cx));
    assert_eq!(
        titles,
        [Some("Fetching origin".into()), Some("Indexing".into())]
    );
    assert_eq!(
        shell.label(detail_id(ids[0]), cx).as_deref(),
        Some("Receiving objects")
    );
    assert_eq!(shell.find(detail_id(ids[1]), cx).map(|_| ()), None);
    let bars = ids.map(|id| shell.label(operation_bar_id(id), cx));
    assert_eq!(bars, [Some("25% done".into()), Some("In progress".into())]);
    assert!(
        ids.iter().all(|id| shell.find(stop_id(*id), cx).is_none()),
        "neither can be stopped: no button"
    );
    shell.press(&["escape"], cx);
    assert!(shell.find(LIST_ID, cx).is_none(), "Escape closes the list");
    assert!(!shell.list_is_open(cx));
    shell.update(cx, |window, cx| window.click(INDICATOR_ID, cx));
    shell.settle(cx);
    assert!(
        shell.find(LIST_ID, cx).is_some(),
        "a click on the indicator opens it"
    );
    drop((fetching, indexing));
    shell.wait(SHOWN_AT_LEAST + TOLD_EVERY, cx);
    assert!(
        shell.find(LIST_ID, cx).is_none() && !shell.list_is_open(cx),
        "the list goes when nothing runs any more"
    );
}

#[gpui_kit::test]
fn ui10_the_stop_button_ends_the_operation_and_stops_its_work(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    let stopped = Arc::new(AtomicUsize::new(0));
    let operation = shell.begin("Downloading typescript-5.9.3.tgz");
    let counting = stopped.clone();
    operation.set_stop(Some(Arc::new(move || {
        counting.fetch_add(1, Ordering::SeqCst);
    })));
    let other = shell.begin("Indexing");
    shell.wait(SHOWN_AFTER + TOLD_EVERY, cx);
    shell.show_operations(cx);
    assert!(shell.find(stop_id(operation.id()), cx).is_some());
    assert!(shell.find(stop_id(other.id()), cx).is_none());
    shell.update(cx, |window, cx| window.click(stop_id(operation.id()), cx));
    shell.wait(TOLD_EVERY, cx);
    assert_eq!(stopped.load(Ordering::SeqCst), 1, "the work is stopped");
    assert!(
        shell.find(operation_id(operation.id()), cx).is_none(),
        "a stopped operation goes at once"
    );
    assert_eq!(shell.label(INDICATOR_ID, cx).as_deref(), Some("Indexing"));
    drop(other);
}

#[gpui_kit::test]
fn ui10_the_list_is_used_with_the_keys(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    let stopped = Arc::new(AtomicUsize::new(0));
    let operation = shell.begin("Searching");
    let counting = stopped.clone();
    operation.set_stop(Some(Arc::new(move || {
        counting.fetch_add(1, Ordering::SeqCst);
    })));
    shell.wait(SHOWN_AFTER + TOLD_EVERY, cx);
    shell.show_operations(cx);
    shell.press(&["tab", "enter"], cx);
    shell.wait(TOLD_EVERY, cx);
    assert_eq!(
        stopped.load(Ordering::SeqCst),
        1,
        "Tab reaches the button of the first operation, Enter presses it"
    );
    drop(operation);
}

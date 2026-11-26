//! What `--benchmark` does (QA-1): the numbers are only worth something if the editor gets what a user
//! would do. The test has no display: it draws the frames itself.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{TestAppContext, VisualTestContext, WindowVisibility, test::TestWindowExt as _};
use webcyclone_app::{KeystrokeTimes, Measurement, Milestone, Scenario, benchmark};
use webcyclone_core::api::search::SearchKind;
use webcyclone_ui::search::{Tab, inspect};

use crate::support::{Profile, Running};

/// The empty line of its second half is between two declarations.
const SOURCE: &str = "const first = 1;\n\nconst second = {\n  third: 3,\n\n};\nconst last = 4;\n\n";
const TYPED: &str = "const total = prices.reduce((sum, price) => sum + price, 0);\n\
                     // the sum of all the prices, сумма всех цен\n";

struct Benchmark {
    running: Running,
    said: Rc<RefCell<Vec<Measurement>>>,
    milestones: Rc<RefCell<Vec<Milestone>>>,
}

fn start(text: &str, scenario: &str, cx: &TestAppContext) -> Benchmark {
    let profile = Profile::new();
    std::fs::write(profile.project().join("src/typed.ts"), text).unwrap();
    let running = profile.start(cx);
    running.update(|window, _| window.activate_window());
    running.settle();
    let said = Rc::new(RefCell::new(Vec::new()));
    let milestones = Rc::new(RefCell::new(Vec::new()));
    let scenario: Scenario = scenario.parse().unwrap();
    running.cx.borrow().update(|cx| {
        let (milestones, said) = (milestones.clone(), said.clone());
        benchmark(
            &running.app,
            scenario,
            move |milestone| milestones.borrow_mut().push(milestone),
            move |measurement| said.borrow_mut().push(measurement),
            cx,
        );
    });
    Benchmark {
        running,
        said,
        milestones,
    }
}

impl Benchmark {
    /// What the display does: the callbacks of the frame, the frame, then the tasks of the main thread.
    fn frame(&self) {
        self.running.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        });
        let cx = self.running.cx.borrow();
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(8));
        cx.run_until_parked();
    }

    /// The last thing it says. Many more frames than it takes.
    fn end(&self) -> Measurement {
        for _ in 0..3000 {
            self.frame();
            let said = self.said.borrow();
            let ends = |said: &&Measurement| {
                matches!(
                    said,
                    Measurement::Done | Measurement::Disturbed | Measurement::Failed(_)
                )
            };
            if let Some(end) = said.last().filter(ends) {
                return end.clone();
            }
        }
        panic!("it does not end: {:?}", self.said.borrow());
    }

    fn text(&self) -> String {
        let tab = self.running.tab("src/typed.ts").expect("the file is open");
        let cx = self.running.cx.borrow();
        cx.read(|cx| tab.read(cx).editor().read(cx).value().to_string())
    }
}

#[gpui_kit::test]
fn qa1_typing_arrives_in_the_middle_of_the_file_and_every_keystroke_is_measured(
    cx: &mut TestAppContext,
) {
    let count = TYPED.chars().count();
    let scenario = format!("typing:{count}:src/typed.ts");
    let benchmark = start(SOURCE, &scenario, cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    // The editor closes brackets itself and takes the typed ones instead of adding others.
    let typed = SOURCE.replace("third: 3,\n\n", &format!("third: 3,\n{TYPED}\n"));
    assert_eq!(benchmark.text(), typed);

    let said = benchmark.said.borrow();
    assert_eq!(said.len(), count + 1);
    for measurement in &said[..count] {
        let Measurement::Keystroke(times) = measurement else {
            panic!("{measurement:?}");
        };
        let KeystrokeTimes {
            queued,
            handled,
            drawn,
            shown,
        } = *times;
        assert!(
            handled > Duration::ZERO && drawn > Duration::ZERO,
            "{times:?}"
        );
        assert!(queued + handled + drawn <= shown, "{times:?}");
    }
    let milestones = benchmark.milestones.borrow();
    assert!(
        matches!(
            milestones[..],
            [Milestone::FirstFrame, Milestone::Content(_)]
        ),
        "{milestones:?}"
    );
}

#[gpui_kit::test]
fn qa1_an_empty_file_is_typed_in_too(cx: &mut TestAppContext) {
    let count = TYPED.chars().count();
    let benchmark = start("", &format!("typing:{count}:src/typed.ts"), cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    assert_eq!(benchmark.text(), TYPED);
}

/// The frame with the text is the first one that has it; the colours come with it or later. Here a parse
/// ends between two frames, in the application it takes a while: when a file counts as highlighted is
/// tested in `webcyclone_app::benchmark`.
#[gpui_kit::test]
fn qa1_opening_is_measured_to_the_text_and_to_its_colours(cx: &mut TestAppContext) {
    let large = SOURCE.repeat(300 * 1024 / SOURCE.len());
    for text in [SOURCE, large.as_str()] {
        let benchmark = start(text, "open:src/typed.ts", cx);
        benchmark.frame();
        assert_eq!(*benchmark.said.borrow(), []);
        assert_eq!(benchmark.end(), Measurement::Done);
        let said = benchmark.said.borrow();
        let [
            Measurement::Text(text),
            Measurement::Highlighting(highlighting),
            Measurement::Done,
        ] = said[..]
        else {
            panic!("{said:?}");
        };
        assert!(text <= highlighting, "{said:?}");
        assert!(benchmark.running.messages().is_empty());
    }
}

/// NAV-6: the list of files once, then each search from the last key of the query to the first frame with
/// its files. The query is typed into Search Everywhere on the tab of files.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_a_search_is_measured_from_the_last_key_to_the_files_found(cx: &mut TestAppContext) {
    let benchmark = start(SOURCE, "search:typed", cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    let said = benchmark.said.borrow();
    let lists = said
        .iter()
        .filter(|said| matches!(said, Measurement::List(_)));
    assert_eq!(lists.count(), 1, "{said:?}");
    let searches = said
        .iter()
        .filter(|said| matches!(said, Measurement::Search(_)));
    assert_eq!(searches.count(), 10, "{said:?}");
    assert!(
        matches!(said[0], Measurement::List(_)),
        "the list comes first"
    );
    let running = &benchmark.running;
    let cx = running.cx.borrow();
    let (tab, shown) = cx.read(|cx| {
        let main_window = &running.app.main_window;
        let tab = inspect::search_everywhere_tab(main_window, cx);
        let shown = inspect::search_everywhere_answered(main_window, SearchKind::Files, cx);
        (tab, shown)
    });
    assert_eq!(tab, Some(Tab::Files));
    assert_eq!(shown, Some(1), "src/typed.ts");
}

/// A query that no file has is not measured: it never shows files.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_a_search_without_files_fails_and_says_why(cx: &mut TestAppContext) {
    let benchmark = start(SOURCE, "search:zzz", cx);
    let Measurement::Failed(reason) = benchmark.end() else {
        panic!("{:?}", benchmark.said.borrow());
    };
    assert_eq!(reason, "Search Everywhere shows no files");
}

/// Frames of such a window come less often, so the numbers would be those of something else.
#[gpui_kit::test]
fn qa1_a_window_the_user_left_is_not_measured(cx: &mut TestAppContext) {
    for is_hidden in [false, true] {
        let benchmark = start(SOURCE, "typing:500:src/typed.ts", cx);
        for _ in 0..400 {
            benchmark.frame();
        }
        assert_eq!(*benchmark.said.borrow(), [], "it types");
        assert!(benchmark.text().len() > SOURCE.len());
        let cx = benchmark.running.cx.borrow();
        let window = benchmark.running.app.window;
        if is_hidden {
            cx.simulate_window_visibility_change(window, WindowVisibility::Hidden);
        } else {
            VisualTestContext::from_window(window, &cx).deactivate_window();
        }
        drop(cx);
        assert_eq!(benchmark.end(), Measurement::Disturbed);
        assert_eq!(benchmark.said.borrow().len(), 1, "no number");
    }
}

/// The benchmark parses these lines.
#[test]
fn qa1_a_measurement_is_one_line_of_words() {
    let micros = Duration::from_micros;
    let keystroke = KeystrokeTimes {
        queued: micros(15),
        handled: micros(140),
        drawn: micros(1275),
        shown: micros(5578),
    };
    for (measurement, line) in [
        (
            Measurement::Keystroke(keystroke),
            "benchmark keystroke 15 140 1275 5578",
        ),
        (Measurement::Text(micros(48_123)), "benchmark text 48123"),
        (
            Measurement::List(micros(1_200_300)),
            "benchmark list 1200300",
        ),
        (
            Measurement::Search(micros(31_337)),
            "benchmark search 31337",
        ),
        (
            Measurement::Highlighting(micros(552_000)),
            "benchmark highlighting 552000",
        ),
        (
            Measurement::Server(micros(2_500_000)),
            "benchmark server 2500000",
        ),
        (
            Measurement::CompletionList(692),
            "benchmark completion-list 692",
        ),
        (Measurement::Done, "benchmark done"),
        (Measurement::Disturbed, "benchmark disturbed"),
        (
            Measurement::Failed("the tab\nis gone".into()),
            "benchmark failed the tab\\nis gone",
        ),
    ] {
        assert_eq!(measurement.to_string(), line);
    }
}

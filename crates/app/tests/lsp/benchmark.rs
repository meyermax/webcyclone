//! `webcyclone --benchmark server:…` (QA-1, decision 2 of the plan of stage 2): the scenario waits for the
//! first list of completions of the language server, then types or ends, against a provider that the test
//! plays. And the language server the benchmark puts next to the application is the one the plugin `lsp`
//! downloads, in the place where the service `downloads` finds it.

use std::{
    cell::RefCell,
    path::Path,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{Measurement, Scenario, benchmark};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    NetworkDownloads, Registry, TrustLevel,
    api::{
        downloads::{Download, DownloadContent, Downloads as _},
        languages::{CompletionItem, CompletionList, SymbolKind},
    },
    testing::{plugin, wait},
};

use crate::window::{Fake, Running, with_fake};

#[path = "../../benchmark/src/language_server.rs"]
#[allow(dead_code)]
mod language_server;

const FILE: &str = "src/typed.ts";
/// The empty line of its second half is between two declarations.
const TEXT: &str = "const first = 1;\n\nconst second = 2;\n\n";

fn item(label: &str) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        kind: SymbolKind::Variable,
        detail: None,
        origin: None,
        filter_text: None,
        sort_text: None,
        edit: None,
        preselected: false,
        deprecated: false,
        data: String::new(),
    }
}

struct Measuring {
    running: Running,
    said: Rc<RefCell<Vec<Measurement>>>,
    fake: Arc<Fake>,
}

/// The project trusted or not, the provider answers with `items`.
fn start(scenario: &str, is_trusted: bool, items: &[&str], cx: &TestAppContext) -> Measuring {
    start_with(scenario, is_trusted, items, false, cx)
}

/// The same with a provider that does not answer while `hangs`.
fn start_with(
    scenario: &str,
    is_trusted: bool,
    items: &[&str],
    hangs: bool,
    cx: &TestAppContext,
) -> Measuring {
    let fake = Arc::new(Fake::default());
    fake.hangs.store(hangs, Ordering::SeqCst);
    if !items.is_empty() {
        *fake.completion.lock().unwrap() = Some(CompletionList {
            items: items.iter().map(|label| item(label)).collect(),
            incomplete: false,
        });
    }
    let trust = move |root: &Path, config: &Path| {
        if is_trusted {
            let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
            std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
        }
    };
    let running = Running::start(&[(FILE, TEXT)], trust, with_fake(fake.clone()), cx);
    running.update(|window, _| window.activate_window());
    running.settle();
    let said = Rc::new(RefCell::new(Vec::new()));
    let scenario: Scenario = scenario.parse().unwrap();
    running.cx.borrow().update(|cx| {
        let said = said.clone();
        benchmark(
            &running.app,
            scenario,
            |_| {},
            move |measurement| said.borrow_mut().push(measurement),
            cx,
        );
    });
    Measuring {
        running,
        said,
        fake,
    }
}

impl Measuring {
    /// What the display does: the callbacks of the frame, the frame, then the tasks of the main thread.
    fn frame(&self, step: Duration) {
        self.running.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        });
        let cx = self.running.cx.borrow();
        cx.run_until_parked();
        cx.executor().advance_clock(step);
        cx.run_until_parked();
    }

    /// The last thing it says, with frames `step` apart.
    fn end(&self, step: Duration) -> Measurement {
        for _ in 0..5000 {
            self.frame(step);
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
}

const FRAME: Duration = Duration::from_millis(8);

#[gpui_kit::test]
fn qa1_typing_with_the_server_starts_after_its_first_list_and_counts_the_list(
    cx: &mut TestAppContext,
) {
    let count = 20;
    let measuring = start(
        &format!("server:typing:{count}:{FILE}"),
        true,
        &["const", "constructor", "total", "prices"],
        cx,
    );
    assert_eq!(measuring.end(FRAME), Measurement::Done);
    let said = measuring.said.borrow();
    assert_eq!(said.len(), 1 + count + 2, "{said:?}");
    assert!(matches!(said[0], Measurement::Server(_)), "{said:?}");
    let keystrokes = said[1..=count].iter();
    assert!(
        keystrokes
            .into_iter()
            .all(|said| matches!(said, Measurement::Keystroke(_))),
        "{said:?}"
    );
    let Measurement::CompletionList(with_list) = said[count + 1] else {
        panic!("{said:?}");
    };
    // `const total = prices`: the list is there while a name is typed, not after a space or `=`.
    assert!((1..count).contains(&with_list), "{with_list}");
    let assist = measuring.running.assist(FILE);
    let text = measuring.running.text(FILE);
    assert!(text.contains("const total = prices"), "{text}");
    drop(assist);
}

/// The memory of the server is looked at once it answered.
#[gpui_kit::test]
fn qa1_opening_with_the_server_ends_when_it_answers(cx: &mut TestAppContext) {
    let measuring = start(&format!("server:open:{FILE}"), true, &["first"], cx);
    assert_eq!(measuring.end(FRAME), Measurement::Done);
    let said = measuring.said.borrow();
    let [Measurement::Server(_), Measurement::Done] = said[..] else {
        panic!("{said:?}");
    };
    let assist = measuring.running.assist(FILE);
    let is_shown = measuring
        .running
        .read(|cx| assist.read(cx).is_completion_shown());
    assert!(!is_shown, "the list it asked for is closed");
}

/// The first question of a server that is still loading its project may get no answer: the core gives up
/// on it after 5 s, and the scenario asks again.
#[gpui_kit::test]
fn qa1_a_question_the_server_did_not_answer_is_asked_again(cx: &mut TestAppContext) {
    let measuring = start_with(&format!("server:open:{FILE}"), true, &["first"], true, cx);
    let step = Duration::from_millis(100);
    for _ in 0..30 {
        measuring.frame(step);
    }
    assert_eq!(*measuring.said.borrow(), [], "no answer yet");
    measuring.fake.hangs.store(false, Ordering::SeqCst);
    assert_eq!(measuring.end(step), Measurement::Done);
    let said = measuring.said.borrow();
    assert!(matches!(said[0], Measurement::Server(_)), "{said:?}");
    let log = measuring.fake.take_log();
    let asked = log
        .iter()
        .filter(|line| line.starts_with("complete "))
        .count();
    assert!(asked >= 2, "{log:?}");
}

/// A server that does not answer, or a project that is not trusted, fail the launch with the reason.
#[gpui_kit::test]
fn qa1_without_an_answer_of_the_server_the_scenario_says_why(cx: &mut TestAppContext) {
    for (is_trusted, items, reason) in [
        (
            true,
            &[][..],
            "the language server gave no list of completions within 90 s; the status bar says: ",
        ),
        (
            false,
            &["first"][..],
            "the project is not trusted: the benchmark writes trusted-projects.toml",
        ),
    ] {
        let measuring = start(&format!("server:typing:5:{FILE}"), is_trusted, items, cx);
        let Measurement::Failed(failed) = measuring.end(Duration::from_millis(100)) else {
            panic!("{:?}", measuring.said.borrow());
        };
        assert!(failed.starts_with(reason), "{failed}");
        assert_eq!(measuring.said.borrow().len(), 1, "nothing was typed");
        assert_eq!(measuring.running.text(FILE), TEXT);
    }
}

/// The benchmark downloads the server itself (it has no dependencies); it must be the one of the plugin,
/// where the service of the application looks for it.
#[test]
fn qa1_the_benchmark_puts_the_server_of_the_plugin_where_the_application_finds_it() {
    use language_server::{Package, VERSION};

    assert_eq!(VERSION, lsp::PINNED);
    let Some(package) = Package::of_this_machine() else {
        assert_eq!(
            lsp::package_url(),
            None,
            "the benchmark works on macOS only"
        );
        return;
    };
    assert_eq!(lsp::package_url(), Some(package.url()));
    assert_eq!(lsp::package_sha512(), Some(package.sha512));

    let registry = Registry::new();
    let download = Download {
        id: "test.server".into(),
        url: package.url(),
        sha512: package.sha512.into(),
        content: DownloadContent::TarGz,
    };
    registry
        .register(plugin("test", vec![download.into()]), TrustLevel::BuiltIn)
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let downloads = NetworkDownloads::new(
        registry,
        Some(directory.path().to_owned()),
        Arc::new(crate::window::NoNetwork),
    );
    assert_eq!(wait(downloads.find("test.server".into())), Ok(None));
    let place = directory.path().join(package.directory());
    std::fs::create_dir(&place).unwrap();
    let found = wait(downloads.find("test.server".into())).unwrap();
    assert_eq!(found.as_deref(), Some(place.to_str().unwrap()));
    // The program is where the plugin runs it from: `<directory>/package/lib/tsc`.
    assert_eq!(Package::PROGRAM, format!("package/lib/{}", lsp::EXECUTABLE));
}

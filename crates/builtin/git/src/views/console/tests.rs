//! The tab Console on Rune (RS-5, UI-25) with the console of the test: what `main` checks of the view of GPUI
//! (`crates/app/tests/application/git_console.rs`).

use std::path::Path;

use rune::Runtime;

use super::*;
use crate::{
    console::{CONSOLE_TAB, RunLog},
    log::{ChangedFile, Details, Filter, LogSource, LogState, ObjectId, Reading, References},
    views::{
        GitWindow,
        testing::{
            FakeHost, Stage, click, element, focus, found, is_checked, run, settle, stage_of,
            words_of,
        },
    },
};

/// The log behind the console: of a project without a repository.
struct NoLog(Arc<LogState>);

impl LogSource for NoLog {
    fn read(&self, _filter: &Filter) -> Reading {
        Reading::new(Arc::default(), Box::new(()))
    }

    fn refs(&self) -> webcyclone_plugin_api::BoxFuture<'static, Option<Arc<References>>> {
        Box::pin(async { None })
    }

    fn details(
        &self,
        _commit: ObjectId,
    ) -> webcyclone_plugin_api::BoxFuture<'static, Result<Details, String>> {
        Box::pin(async { Err("no commit".into()) })
    }

    fn state(&self) -> &Arc<LogState> {
        &self.0
    }

    fn open_diff(&self, _commit: ObjectId, _file: &ChangedFile) {}
}

struct Opened {
    rt: Runtime<Stage>,
    host: Rc<FakeHost>,
    console: Arc<Console>,
}

fn open(console: &Arc<Console>) -> Opened {
    let view = Rc::new(GitWindow::new(
        Arc::new(NoLog(LogState::new())),
        console.clone(),
    ));
    let (mut rt, host) = stage_of(view, (700., 400.), false);
    rt.state.view.select_tab(CONSOLE_TAB).unwrap();
    rt.invalidate();
    settle(&mut rt, 4);
    focus(&mut rt, CONSOLE);
    let console = console.clone();
    Opened { rt, host, console }
}

fn begin(console: &Arc<Console>, arguments: &[&str]) -> RunLog {
    let arguments: Vec<String> = arguments.iter().map(|&one| one.to_owned()).collect();
    console.begin(Path::new("/work/project"), &arguments, true)
}

impl Opened {
    fn settle(&mut self) {
        settle(&mut self.rt, 4);
    }

    fn write(&mut self, lines: std::ops::Range<usize>) {
        let run = begin(&self.console, &["fetch"]);
        for line in lines {
            run.stdout(format!("line {line}\n").as_bytes());
        }
        run.end(None);
        self.settle();
    }

    fn words(&self) -> Vec<String> {
        words_of(&self.rt, &element(&self.rt, LINES))
    }

    /// The last line of the console is in sight.
    fn is_at_the_end(&self) -> bool {
        let last = self.console.lines().last().unwrap().number;
        let place = element(&self.rt, PLACE).rect;
        found(&self.rt, &line_key(last)).is_some_and(|line| {
            let bottom = line.rect[1] + line.rect[3];
            line.visible[3] > 0. && bottom <= place[1] + place[3] + 0.5
        })
    }
}

/// UI-25: an empty console says what comes here; the lines of a run come with its time and folder muted, its command, what
/// it wrote, the errors in their color.
#[test]
fn rs5_ui25_the_lines_of_a_run() {
    let mut window = open(&Console::new());
    let empty = element(&window.rt, NO_LINES).text.unwrap();
    assert!(
        empty.starts_with("The commands of git that WebCyclone runs"),
        "{empty}"
    );
    let run = begin(&window.console, &["status", "--short"]);
    run.stdout(b" M one.ts\n");
    run.stderr(b"error: it is late\n");
    run.end(None);
    window.settle();
    assert!(found(&window.rt, NO_LINES).is_none());
    let words = window.words();
    assert_eq!(words.len(), 3, "{words:?}");
    assert!(
        words[0].ends_with(": [project] git status --short"),
        "{words:?}"
    );
    assert_eq!(words[1..], [" M one.ts", "error: it is late"]);
    let color = |line: usize| {
        let number = window.console.lines()[line].number;
        element(&window.rt, &format!("{}-text", line_key(number))).text_color
    };
    let look = Look::standard(false);
    assert_eq!(color(1), Some(look.text()));
    assert_eq!(color(2), Some(look.color(ColorRole::Error)));
}

/// UI-25, AR-4: the console follows its end until the person scrolls up; then it stays, whatever comes, and Scroll to the End
/// follows again. The lines in sight only are built.
#[test]
fn rs5_ui25_the_console_follows_its_end_until_the_person_scrolls_up() {
    let mut window = open(&Console::new());
    window.write(0..2_000);
    assert!(window.is_at_the_end());
    assert!(window.words().len() < 80, "{}", window.words().len());
    window.write(2_000..2_010);
    assert!(window.is_at_the_end(), "it follows");
    let place = element(&window.rt, PLACE).rect;
    window.rt.wheel_xy(place[0] + 60., place[1] + 60., 0., 600.);
    window.settle();
    assert!(!window.is_at_the_end());
    let before = window.words();
    window.write(2_010..2_020);
    assert_eq!(window.words(), before, "it stays where the person is");
    window.host.take_ran();
    click(&mut window.rt, &console_button_key(SCROLL_TO_END));
    assert_eq!(window.host.take_ran(), [SCROLL_TO_END]);
    run(&mut window.rt, SCROLL_TO_END);
    window.settle();
    assert!(window.is_at_the_end());
    window.write(2_020..2_030);
    assert!(window.is_at_the_end(), "it follows again");
}

/// UI-25: without soft wrap a long line is one line, wider than the window, and the lines scroll sideways; with it the line
/// takes the lines it needs, in the window.
#[test]
fn rs5_ui25_soft_wrap_wraps_a_long_line() {
    let mut window = open(&Console::new());
    let run_of = begin(&window.console, &["log"]);
    run_of.stdout("word ".repeat(100).as_bytes());
    run_of.stdout(b"\nshort\n");
    run_of.end(None);
    window.settle();
    let long = line_key(window.console.lines()[1].number);
    let of = |window: &Opened| element(&window.rt, &long).rect;
    let place = element(&window.rt, CONSOLE).rect;
    assert!(
        of(&window)[3] < LINE * 1.5 && of(&window)[2] > place[2],
        "{:?}",
        of(&window)
    );
    let button = console_button_key(SOFT_WRAP);
    assert_eq!(
        is_checked(&window.rt, &button).as_deref(),
        Some("unchecked")
    );
    click(&mut window.rt, &button);
    assert_eq!(window.host.take_ran(), [SOFT_WRAP]);
    run(&mut window.rt, SOFT_WRAP);
    window.settle();
    assert_eq!(is_checked(&window.rt, &button).as_deref(), Some("checked"));
    assert!(of(&window)[3] > LINE * 2., "{:?}", of(&window));
    assert!(of(&window)[0] + of(&window)[2] <= place[0] + place[2] + 0.5);
}

/// UI-25: the text is selected with the mouse over the lines and copied by the command; without a selection nothing is.
#[test]
fn rs5_ui25_the_text_is_selected_and_copied() {
    let mut window = open(&Console::new());
    window.write(0..3);
    let copied = |window: &mut Opened| {
        window.rt.state.view.run(COPY, Vec::new()).unwrap();
        window.rt.frame(1. / 60.);
        window.rt.take_copy_request().as_deref().map(str::to_owned)
    };
    assert_eq!(copied(&mut window), None);
    let numbers: Vec<u64> = window
        .console
        .lines()
        .iter()
        .map(|line| line.number)
        .collect();
    let of = |line: usize| element(&window.rt, &format!("{}-text", line_key(numbers[line]))).rect;
    let (from, to) = (of(1), of(2));
    window
        .rt
        .pointer_down(from[0] + 0.5, from[1] + from[3] / 2.);
    window
        .rt
        .pointer_move(from[0] + 20., from[1] + from[3] / 2.);
    window.rt.frame(1. / 60.);
    window.rt.pointer_move(to[0] + 600., to[1] + to[3] / 2.);
    window.rt.frame(1. / 60.);
    window.rt.pointer_up(to[0] + 600., to[1] + to[3] / 2.);
    window.settle();
    assert_eq!(copied(&mut window).as_deref(), Some("line 0\nline 1"));
}

/// UI-25: Clear empties the console by its command; what a run writes afterwards comes.
#[test]
fn rs5_ui25_clear_empties_the_console() {
    let mut window = open(&Console::new());
    window.write(0..3);
    window.host.take_ran();
    click(&mut window.rt, &console_button_key(CLEAR));
    assert_eq!(window.host.take_ran(), [CLEAR]);
    run(&mut window.rt, CLEAR);
    window.settle();
    assert!(found(&window.rt, LINES).is_none());
    assert!(found(&window.rt, NO_LINES).is_some());
    window.write(3..4);
    assert_eq!(window.words().last().map(String::as_str), Some("line 3"));
}

/// UI-25: `git.show-console` brings the tab to the front from the log.
#[test]
fn rs5_ui25_show_console_brings_its_tab() {
    let mut window = open(&Console::new());
    window
        .rt
        .state
        .view
        .select_tab(crate::console::LOG_TAB)
        .unwrap();
    window.rt.invalidate();
    window.settle();
    assert!(found(&window.rt, CONSOLE).is_none());
    window.console.ask_to_show();
    window.settle();
    assert!(found(&window.rt, CONSOLE).is_some());
}

//! The numbers of the editors of the window (RU-5, docs/decisions/0034, 0158): the window of a project as the program
//! builds it, without a screen, on a temporary project with TypeScript of 10 000, 100 000 and 200 000 lines
//! (`editor::sample::typescript`, the files of `0034` are written the same way).
//!
//! ```sh
//! cargo run --release -p webcyclone-ui --features testing --example editor_window [lines…]
//! ```
//!
//! - open: from the command `editor.open-file` (the file is read and decoded on a thread of the core) to the end of the
//!   first frame that draws its text, the median of 5 opens;
//! - typing: a character typed in the middle of the file and the frame after it — the field, the new version of the
//!   document for the core, the view — on the processor of the main thread, 300 of them;
//! - scroll: a wheel step of 120 points and the frame after it, 120 of them.
//!
//! Then what of it are the walks over the whole text (webcyclone-d2x.2): each walk by itself on the same text, the least of
//! 200 runs — a machine with other work makes a run longer, never shorter —, and the key and the frame after it apart, for
//! letters, Return, an arrow and a frame in which nothing happens.

use std::{
    hint::black_box,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    editor::{plugin, sample::typescript, text},
    testing::{TestProject, headless, settle, wait_until},
};

fn main() {
    let lines: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|arg| arg.parse().ok())
        .collect();
    let lines = if lines.is_empty() {
        vec![10_000, 100_000, 200_000]
    } else {
        lines
    };
    println!("lines    open ms   type p50   type p99   type max   scroll p50   scroll p99");
    for lines in &lines {
        measure(*lines);
    }
    for lines in lines {
        walks(lines);
    }
}

fn measure(lines: usize) {
    let name = format!("src/lines-{lines}.ts");
    let project = TestProject::new().file(&name, &typescript(lines));
    let mut opens = Vec::new();
    let mut rt = None;
    for _ in 0..5 {
        let mut window = headless(State::opening(project.startup(), None), false);
        wait_until(&mut window, "the project is open", |s| s.project.is_some());
        settle(&mut window, 2);
        let started = Instant::now();
        window
            .state
            .project
            .as_ref()
            .unwrap()
            .runner
            .execute_by_person(
                plugin::OPEN_FILE.into(),
                vec![Argument::new(plugin::PATH, name.as_str())],
            )
            .unwrap();
        // Frames until the frame that has the tab: the file is read on a thread of the core meanwhile.
        loop {
            window.frame(1. / 60.);
            if window.state.editor.front().is_some() {
                break;
            }
            thread::sleep(Duration::from_micros(200));
        }
        opens.push(ms(started));
        if let Some(old) = rt.replace(window) {
            drop(old);
        }
    }
    let mut rt = rt.unwrap();
    settle(&mut rt, 5);
    // The caret in the middle of the file, at the start of a line.
    let tab = rt.state.editor.front().unwrap();
    let id = tab.id;
    let middle = tab.edit.text[..tab.edit.text.len() / 2]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    if let Some(tab) = rt.state.editor.tab_mut(id) {
        tab.edit.set_caret(middle);
    }
    settle(&mut rt, 2);

    let mut typing = Vec::new();
    for (at, character) in "const текст = `${value}`; // 🚀\n"
        .chars()
        .cycle()
        .take(300)
        .enumerate()
    {
        let key = match character {
            '\n' => Key::Enter,
            other => Key::Text(other.to_string()),
        };
        let started = Instant::now();
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1. / 60.);
        if at >= 10 {
            typing.push(ms(started));
        }
    }
    assert!(
        rt.state.editor.front().unwrap().is_modified(),
        "the typing reached the text"
    );

    let mut scroll = Vec::new();
    for _ in 0..120 {
        let started = Instant::now();
        rt.wheel(900., 400., -120.);
        rt.frame(1. / 60.);
        scroll.push(ms(started));
    }
    println!(
        "{lines:>7} {:>9.1} {:>10.3} {:>10.3} {:>10.3} {:>12.3} {:>12.3}",
        quantile(&mut opens, 0.5),
        quantile(&mut typing, 0.5),
        quantile(&mut typing, 0.99),
        quantile(&mut typing, 1.),
        quantile(&mut scroll, 0.5),
        quantile(&mut scroll, 0.99),
    );
    println!(
        "{:<10} {:>9} {:>9} {:>9} {:>9}",
        "", "key p50", "key p99", "frame p50", "frame p99"
    );
    let letters = "const value = other;".chars().cycle().take(400);
    let letters = letters.map(|letter| Some(Key::Text(letter.to_string())));
    apart(&mut rt, "letters", letters);
    apart(&mut rt, "Return", (0..100).map(|_| Some(Key::Enter)));
    apart(&mut rt, "an arrow", (0..200).map(|_| Some(Key::Down)));
    apart(&mut rt, "nothing", (0..200).map(|_| None));
    drop::<Runtime<State>>(rt);
}

/// The key and the frame after it, each by itself.
fn apart(rt: &mut Runtime<State>, name: &str, keys: impl Iterator<Item = Option<Key>>) {
    let (mut on_key, mut on_frame) = (Vec::new(), Vec::new());
    for key in keys {
        let started = Instant::now();
        if let Some(key) = key {
            let mods = Mods::default();
            rt.key(KeyEvent { key, mods });
        }
        on_key.push(ms(started));
        let started = Instant::now();
        rt.frame(1. / 60.);
        on_frame.push(ms(started));
    }
    println!(
        "{name:<10} {:>9.3} {:>9.3} {:>9.3} {:>9.3}",
        quantile(&mut on_key, 0.5),
        quantile(&mut on_key, 0.99),
        quantile(&mut on_frame, 0.5),
        quantile(&mut on_frame, 0.99),
    );
}

/// The least time of a run, in microseconds.
fn least<T>(mut run: impl FnMut() -> T) -> f64 {
    let runs = (0..200).map(|_| {
        let started = Instant::now();
        black_box(run());
        started.elapsed().as_secs_f64() * 1e6
    });
    runs.fold(f64::INFINITY, f64::min)
}

fn walks(lines: usize) {
    let before = typescript(lines);
    let middle = before[..before.len() / 2]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let mut after = before.clone();
    after.insert(middle, 'x');
    let same: Arc<str> = Arc::from(before.as_str());
    let anchor = (middle, text::count_line_feeds(&before.as_bytes()[..middle]));
    println!(
        "\n{lines} lines, {} bytes, an edit in the middle",
        before.len()
    );
    let print = |name: &str, time: f64| println!("{name:<44} {time:>10.1} us");
    print(
        "the text is the one before (==)",
        least(|| *black_box(&before) == *black_box(&*same)),
    );
    print(
        "text::difference",
        least(|| text::difference(&before, &after)),
    );
    print(
        "text::change, the line of the caret known",
        least(|| text::change(&before, &after, anchor)),
    );
    print(
        "a copy for the store (Arc<str>)",
        least(|| Arc::<str>::from(after.as_str())),
    );
    print(
        "text::position from the start",
        least(|| text::position(&before, middle)),
    );
    print(
        "text::position_near",
        least(|| text::position_near(&before, middle + 40, anchor)),
    );
    let place = text::position(&before, middle);
    print(
        "text::offset from the start",
        least(|| text::offset(&before, place)),
    );
    print(
        "text::offset_near",
        least(|| text::offset_near(&before, place, anchor)),
    );
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.
}

fn quantile(values: &mut [f64], q: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * q).round() as usize]
}

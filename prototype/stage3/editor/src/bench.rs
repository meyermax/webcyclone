//! Numbers without a window: the line diff (`similar` and `imara-diff`), the patch, `DiffFile::parse`,
//! `DiffState::new`, the highlighting of a hunk, the memory.

use std::time::{Duration, Instant};

use gpui_kit::{
    AppContext as _,
    component::{
        diff::{DiffFile, DiffState},
        highlighter::{HighlightTheme, SyntaxHighlighter},
    },
};

use crate::{
    patch::{self, Group},
    texts,
};

/// The best of `runs` runs and the median: the machine is shared with other stations.
pub fn time<T>(runs: usize, mut work: impl FnMut() -> T) -> (Duration, Duration, T) {
    let mut times = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let began = Instant::now();
        let value = work();
        times.push(began.elapsed());
        last = Some(value);
    }
    times.sort();
    (times[0], times[runs / 2], last.expect("one run at least"))
}

pub fn ms(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.)
}

/// Resident memory of this process, KiB, by `ps`.
pub fn rss_kib() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    output
        .ok()
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
        .unwrap_or(0)
}

/// One case: a base and its changed copy.
pub struct Case {
    pub name: &'static str,
    pub old: String,
    pub new: String,
}

pub fn cases() -> Vec<Case> {
    let five = texts::typescript(5_000);
    let hundred = texts::typescript(100_000);
    let plan_5k = texts::plan(5_000, 20, 7);
    let plan_100k = texts::plan(100_000, 100, 11);
    vec![
        Case {
            name: "5k lines, 20 groups",
            new: texts::changed(&five, &plan_5k),
            old: five.clone(),
        },
        Case {
            name: "100k lines, 100 groups",
            new: texts::changed(&hundred, &plan_100k),
            old: hundred.clone(),
        },
        Case {
            name: "100k lines, every 7th line",
            new: texts::dense(&hundred, 7),
            old: hundred.clone(),
        },
        Case {
            name: "8k lines, every 3rd line (patch ~10k lines)",
            new: texts::dense(&texts::typescript(8_000), 3),
            old: texts::typescript(8_000),
        },
        Case {
            name: "100k lines, nothing changed",
            new: hundred.clone(),
            old: hundred,
        },
    ]
}

/// The line diffs of every case by every algorithm.
pub fn algorithms() {
    println!("## Line diff: best / median of 5 runs, ms; groups");
    println!(
        "| Case | similar Myers | similar Patience | imara Histogram | imara Myers | gix-imara Myers | gix-imara Histogram | groups (similar Myers / imara Histogram) |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    for case in cases() {
        let (old, new) = (patch::lines(&case.old), patch::lines(&case.new));
        let deadline = Duration::from_secs(10);
        let (b1, m1, g1) = time(5, || {
            patch::similar_groups(&old, &new, similar::Algorithm::Myers, deadline)
        });
        let (b2, m2, _) = time(5, || {
            patch::similar_groups(&old, &new, similar::Algorithm::Patience, deadline)
        });
        let (b3, m3, g3) = time(5, || {
            patch::imara_groups(&case.old, &case.new, imara_diff::Algorithm::Histogram)
        });
        let (b4, m4, g4) = time(5, || {
            patch::imara_groups(&case.old, &case.new, imara_diff::Algorithm::Myers)
        });
        let (b5, m5, g5) = time(5, || {
            patch::gix_groups(&case.old, &case.new, gix_imara_diff::Algorithm::Myers)
        });
        let (b6, m6, _) = time(5, || {
            patch::gix_groups(&case.old, &case.new, gix_imara_diff::Algorithm::Histogram)
        });
        assert_eq!(g4, g5, "imara-diff and gix-imara-diff agree on Myers");
        println!(
            "| {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} |",
            case.name,
            ms(b1),
            ms(m1),
            ms(b2),
            ms(m2),
            ms(b3),
            ms(m3),
            ms(b4),
            ms(m4),
            ms(b5),
            ms(m5),
            ms(b6),
            ms(m6),
            g1.len(),
            g3.len()
        );
    }
}

/// The cost of a patch for the diff view: groups → text → `DiffFile::parse` → `DiffState::new`, and the
/// highlighting of what the view highlights in the background.
pub fn patches() {
    let theme = HighlightTheme::default_light();
    println!();
    println!("## Patch for the view: best / median of 5 runs, ms");
    println!(
        "| Case | context | patch lines | write patch | DiffFile::parse | highlight (one side, whole hunks) |"
    );
    println!("| --- | --- | --- | --- | --- | --- |");
    for case in cases().into_iter().take(4) {
        let (old, new) = (patch::lines(&case.old), patch::lines(&case.new));
        let groups = patch::imara_groups(&case.old, &case.new, imara_diff::Algorithm::Histogram);
        for context in [Some(3), None] {
            let (b1, m1, text) = time(5, || {
                patch::unified("src/app.ts", &old, &new, &groups, context)
            });
            let (b2, m2, files) = time(5, || DiffFile::parse(&text).expect("the patch parses"));
            // What the view does for each hunk side in the background (FilePresentation::prepare uses the
            // same highlighter, without the injected languages).
            let hunks = hunk_texts(&new, &groups, context);
            let (b3, m3, _) = time(3, || {
                let mut highlighter = SyntaxHighlighter::new("typescript");
                let mut spans = 0;
                for hunk in &hunks {
                    let rope = gpui_kit::component::Rope::from_str(hunk);
                    highlighter.update(None, &rope, None);
                    spans += highlighter.styles(&(0..hunk.len()), &*theme).len();
                }
                spans
            });
            assert_eq!(files.len(), 1);
            println!(
                "| {} | {} | {} | {} / {} | {} / {} | {} / {} |",
                case.name,
                context.map_or("whole file".to_owned(), |c| c.to_string()),
                text.lines().count(),
                ms(b1),
                ms(m1),
                ms(b2),
                ms(m2),
                ms(b3),
                ms(m3)
            );
        }
    }
}

/// The new side of each hunk, as the view highlights it.
fn hunk_texts(new: &[&str], groups: &[Group], context: Option<usize>) -> Vec<String> {
    let Some(context) = context else {
        return vec![new.concat()];
    };
    let mut texts = Vec::new();
    let mut current: Option<std::ops::Range<usize>> = None;
    for group in groups {
        let range =
            group.new.start.saturating_sub(context)..(group.new.end + context).min(new.len());
        current = match current {
            Some(open) if open.end >= range.start => Some(open.start..range.end),
            Some(open) => {
                texts.push(new[open].concat());
                Some(range)
            }
            None => Some(range),
        };
    }
    if let Some(open) = current {
        texts.push(new[open].concat());
    }
    texts
}

/// `DiffState::new` in an application without a window, and the memory it keeps.
pub fn states() {
    gpui_kit::platform::headless().run(|cx| {
        gpui_kit::component::init(cx);
        println!();
        println!("## DiffState::new without a window: ms; resident memory before → after, MiB");
        println!("| Case | context | DiffFile::parse | DiffState::new | memory |");
        println!("| --- | --- | --- | --- | --- |");
        let mut kept = Vec::new();
        for case in cases().into_iter().take(4) {
            let (old, new) = (patch::lines(&case.old), patch::lines(&case.new));
            let groups =
                patch::imara_groups(&case.old, &case.new, imara_diff::Algorithm::Histogram);
            for context in [Some(3), None] {
                let text = patch::unified("src/app.ts", &old, &new, &groups, context);
                let before = rss_kib();
                let began = Instant::now();
                let files = DiffFile::parse(&text).expect("the patch parses");
                let parsed = began.elapsed();
                drop(text);
                let began = Instant::now();
                let state = cx.new(|cx| DiffState::new(files, cx));
                let built = began.elapsed();
                let after = rss_kib();
                println!(
                    "| {} | {} | {} | {} | {:.1} → {:.1} |",
                    case.name,
                    context.map_or("whole file".to_owned(), |c| c.to_string()),
                    ms(parsed),
                    ms(built),
                    before as f64 / 1024.,
                    after as f64 / 1024.
                );
                kept.push(state);
            }
        }
        drop(kept);
        cx.quit();
    });
}

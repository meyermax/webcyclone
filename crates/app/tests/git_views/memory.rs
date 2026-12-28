//! QA-1, GIT-3: the memory of the difference of a file of 100 thousand lines (docs/plans/stage-e/report-diff-memory.md). It
//! was measured once, in `docs/plans/stage-s/report-git-diff-commit.md`, and nothing noticed when it grew.
//!
//! What is counted is what the process holds of the allocator, by `heap` of macOS: neither the load of the machine, nor
//! what the system compresses, nor the pages the allocator keeps for later is in it. The resident memory of `ps` has all
//! three. An allocator that counts would be `unsafe`, which the workspace does without (docs/decisions/0038, 0069).

use std::{
    fmt::Write as _,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use rune::Runtime;
use webcyclone_builtin_git::views::diff::{BODY, DRESSED};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    testing::{rect, settle},
};

use crate::git_views::kit::{FILE, HEAD, execute, git, lines, repository, window, words, write};

const BIG_FILE: &str = "src/big.ts";
const LINES: usize = 100_000;
/// One change every twenty lines, as in the file of the benchmark (`scripts/benchmark/repository.sh`).
const CHANGES: usize = LINES / 20;

/// The most a tab holds, in bytes, with every line shown, dressed and scrolled through: 98.8 MB on 2026-12-28, the same
/// to a tenth of a thousandth in two runs side by side.
const OPEN: usize = 110_000_000;
/// The most the window keeps when the first of them is closed: what it drew the lines with, 31.8 MB. The next one takes
/// its place.
const KEPT: usize = 45_000_000;
/// The most that one more of them leaves behind: less than the text of a side. It was nothing.
const LEFT: usize = 2_000_000;

/// How long the test waits for a thread of the program: a machine that builds beside it takes its time. The lines and their
/// colors come in two seconds; before the place of a line was counted on the way (`webcyclone_ui::editor::code::tokens`),
/// the colors took more than three minutes, and this test waited in vain.
const WAIT: Duration = Duration::from_secs(120);

/// The bytes this process holds of the allocator now: "All zones: 191 nodes (10160 bytes)".
fn held() -> usize {
    let output = Command::new("/usr/bin/heap")
        .args(["-q", &std::process::id().to_string()])
        .output()
        .expect("heap runs");
    let text = String::from_utf8_lossy(&output.stdout);
    let bytes = text.lines().find_map(|line| {
        let (_, bytes) = line.strip_prefix("All zones: ")?.split_once(" nodes (")?;
        bytes.strip_suffix(" bytes)")?.parse().ok()
    });
    bytes.unwrap_or_else(|| {
        let said = String::from_utf8_lossy(&output.stderr);
        panic!(
            "heap does not say how many bytes: {}, {said}",
            output.status
        )
    })
}

/// The file of the benchmark, ten times as long: HEAD and the working tree, with lines changed, added, deleted and
/// rewritten.
fn sides() -> [String; 2] {
    let (mut old, mut new) = (String::new(), String::new());
    for n in 1..=LINES {
        let line = match n % 7 {
            0 => format!("// Step {n}: what the service keeps of a payment."),
            1 => format!("export function step{n}(value: number, name = \"step\"): string {{"),
            2 => format!("    const total = value * {n} + name.length;"),
            3 => format!(
                "    if (total > {}) {{ return `${{name}}: ${{total}}`; }}",
                n * 3
            ),
            4 => format!("    return String(total - {n});"),
            5 => "}".to_owned(),
            _ => String::new(),
        };
        writeln!(old, "{line}").expect("written");
        let change = (n % 20 == 10).then_some(n / 20 % 4);
        let written = match change {
            None => writeln!(new, "{line}"),
            Some(0) => writeln!(new, "{line} // changed"),
            Some(1) => writeln!(
                new,
                "{line}\n    log(\"added after {n}\");\n    audit(total);"
            ),
            Some(2) => Ok(()),
            Some(_) => {
                let line = line.replace("total", "sum").replace("value", "amount");
                writeln!(new, "{line} // rewritten")
            }
        };
        written.expect("written");
    }
    [old, new]
}

#[track_caller]
fn wait_for(rt: &mut Runtime<State>, what: &str, holds: impl Fn(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !holds(rt) {
        assert!(Instant::now() < deadline, "waited {WAIT:?} in vain: {what}");
        thread::sleep(Duration::from_millis(5));
        settle(rt, 1);
    }
    settle(rt, 2);
}

/// Opens the difference of a file, and waits for its lines, their colors and their changed words.
fn show(rt: &mut Runtime<State>, path: &str, differences: &str) {
    execute(rt, "git.show-diff", vec![Argument::new("path", path)]);
    wait_for(rt, differences, |rt| {
        words(rt, "diff-differences").as_deref() == Some(differences)
    });
    wait_for(rt, "the colors", |rt| {
        let mut elements = rt.elements().into_iter();
        elements.any(|element| element.test_id.as_deref() == Some(DRESSED))
    });
}

/// Opens the difference of the big file and goes through its lines, a page after a page, then to the end: a row that is
/// kept after it was drawn is in the count.
fn open(rt: &mut Runtime<State>) {
    show(rt, BIG_FILE, &format!("{CHANGES} differences"));
    let [x, y, width, height] = rect(rt, BODY);
    let mut wheel = |points: f32| {
        rt.wheel(x + width / 4., y + height / 2., -points);
        settle(rt, 1);
    };
    for _ in 0..200 {
        wheel(height);
    }
    wheel(LINES as f32 * 100.);
    settle(rt, 2);
    let last = format!("Step {}:", LINES / 7 * 7);
    let shown = lines(rt, "diff-code-new");
    assert!(shown.iter().any(|it| it.contains(&last)), "{shown:?}");
}

/// Closes the tab. The threads of it end a little after it.
fn close(rt: &mut Runtime<State>) {
    execute(rt, "editor.close-tab", Vec::new());
    wait_for(rt, "no tab", |rt| rt.state.editor.views.is_empty());
    thread::sleep(Duration::from_millis(500));
    settle(rt, 2);
}

/// QA-1, GIT-3: a tab with 100 thousand lines and 5000 changes holds no more than [`OPEN`]; the window keeps no more than
/// [`KEPT`] of the first one, and no more than [`LEFT`] of the one after it.
#[test]
fn qa1_git3_the_difference_of_100_thousand_lines_keeps_the_memory_down() {
    let project = repository();
    let [old, new] = sides();
    write(&project, BIG_FILE, &old);
    git(project.root(), &["add", "."]);
    git(project.root(), &["commit", "-q", "-m", "big"]);
    write(&project, BIG_FILE, &new);
    write(&project, FILE, &HEAD.replace("let b;", "let B;"));
    drop((old, new));
    let mut rt = window(&project);
    // What a process makes once — the lexer, the letters, the repository — is there before the count.
    show(&mut rt, FILE, "1 difference");
    execute(&mut rt, "git.diff-collapse-unchanged", Vec::new());
    close(&mut rt);
    let before = held();
    open(&mut rt);
    close(&mut rt);
    let kept = held();
    open(&mut rt);
    let with_the_tab = held();
    close(&mut rt);
    let after = held();

    let holds = with_the_tab.saturating_sub(kept);
    let keeps = kept.saturating_sub(before);
    let leaves = after.saturating_sub(kept);
    let counted = format!(
        "{before} before, {kept} after the first one, {with_the_tab} with the second one, {after} after it"
    );
    println!("{counted}");
    assert!(
        holds <= OPEN,
        "the tab holds {holds}, at most {OPEN}: {counted}"
    );
    assert!(
        keeps <= KEPT,
        "the window keeps {keeps}, at most {KEPT}: {counted}"
    );
    assert!(
        leaves <= LEFT,
        "one more leaves {leaves}, at most {LEFT}: {counted}"
    );
}

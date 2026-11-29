//! A large document costs no more per keystroke than a small one: the fold candidates around an edit are
//! found, not looked for in the whole document.

use std::time::{Duration, Instant};

use gpui_kit::{
    TestAppContext,
    component::{
        highlighter::SyntaxHighlighter,
        input::{FoldRange, Rope},
    },
};

use crate::harness::{Probe, nth, open};

const SOURCE: &str = "\
class Товар {
  цена() {
    return {
      сумма: 1,
      налог: 2,
    };
  }

  имя() {
    // 🚀
    return 1;
  }
}

function total(цены) {
  for (const цена of цены) {
    log(цена);
    log(1);
  }
}

log(1);
";

fn folds(probe: &Probe, cx: &TestAppContext) -> Vec<FoldRange> {
    probe.read(cx, |editor| editor.fold_candidates().to_vec())
}

/// Every node with a name and three lines or more, the outermost one of those that start in the same line.
fn folds_from_scratch(text: &str) -> Vec<FoldRange> {
    let mut highlighter = SyntaxHighlighter::new("typescript");
    assert!(highlighter.update(None, &Rope::from(text), None));
    let tree = highlighter.tree().expect("the text is parsed");
    let mut folds = Vec::new();
    let mut parents = vec![tree.root_node()];
    for index in 0.. {
        let Some(&parent) = parents.get(index) else {
            break;
        };
        for child in parent.named_children(&mut parent.walk()) {
            let (start, end) = (child.start_position().row, child.end_position().row);
            if end - start >= 2 {
                folds.push(FoldRange::new(start, end));
                parents.push(child);
            }
        }
    }
    folds.sort_by_key(|fold| fold.start_line);
    folds.dedup_by_key(|fold| fold.start_line);
    folds
}

/// Before the text is parsed, the candidates are the ones of the tree as it was, moved.
#[gpui_kit::test]
async fn ed4_the_fold_candidates_around_an_edit_stay(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    let before = folds(&probe, cx);
    assert_eq!(before, folds_from_scratch(SOURCE));
    assert_eq!(before.len(), 6);
    for (at, typed, lines) in [
        // In the innermost block, in the line a block starts and in the one it ends, between two of them.
        (nth(SOURCE, "сумма", 0).start, "я", 0),
        (nth(SOURCE, "return {", 0).end, " // 🚀", 0),
        (nth(SOURCE, "    };", 0).end, " // 🚀", 0),
        (nth(SOURCE, "\n  имя", 0).start, "\n", 1),
        (0, "// первая 🚀\n\n", 2),
        (SOURCE.len(), "log(2);\n", 1),
    ] {
        let probe = open("typescript", SOURCE, cx);
        probe.edit(cx, |editor, window, cx| {
            editor.set_selected_range(at..at, cx);
            editor.insert(typed, window, cx);
        });
        let line = SOURCE[..at].matches('\n').count();
        let starts = SOURCE[..at].ends_with('\n') || at == 0;
        let moved = |number: usize| {
            let is_behind = number > line || number == line && starts;
            if is_behind { number + lines } else { number }
        };
        // A candidate that starts in an edited line may wait for the parse: the tree that is moved does not
        // have it there yet.
        let is_kept = |fold: &FoldRange| !(line..=line + lines).contains(&fold.start_line);
        let expected = before
            .iter()
            .map(|fold| FoldRange::new(moved(fold.start_line), moved(fold.end_line)));
        let expected: Vec<_> = expected.filter(is_kept).collect();
        let kept: Vec<_> = folds(&probe, cx).into_iter().filter(is_kept).collect();
        assert_eq!(kept, expected, "{typed:?} at {at}");
        cx.run_until_parked();
        let text = probe.text(cx);
        assert_eq!(
            folds(&probe, cx),
            folds_from_scratch(&text),
            "{typed:?} at {at}"
        );
    }
}

#[gpui_kit::test]
async fn ed4_the_fold_candidates_of_any_text_are_the_ones_of_its_tree(cx: &mut TestAppContext) {
    // The same numbers in every run: xorshift.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let probe = open("typescript", SOURCE, cx);
    let parts = [
        "{\n",
        "\n}",
        "\n\n",
        "я",
        "🚀",
        "f(\n\n)",
        "// ",
        "x = [\n1,\n];\n",
    ];
    for _ in 0..80 {
        let text = probe.text(cx);
        let offsets: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
        let offset = |index: usize| offsets.get(index).copied().unwrap_or(text.len());
        let start = random(offsets.len() + 1);
        let end = start + [0, 0, 3][random(3)];
        probe.edit(cx, |editor, window, cx| {
            editor.set_selected_range(offset(start)..offset(end), cx);
            editor.insert(parts[random(parts.len())], window, cx);
        });
        if random(3) == 0 {
            // A character more before anything was parsed.
            probe.type_text("1", cx);
        }
        cx.run_until_parked();
        let text = probe.text(cx);
        assert_eq!(folds(&probe, cx), folds_from_scratch(&text), "{text}");
    }
}

/// The shortest of many: the machine may be busy with something else.
fn shortest(count: usize, mut run: impl FnMut()) -> Duration {
    let times = (0..count).map(|_| {
        let began = Instant::now();
        run();
        began.elapsed()
    });
    times.min().expect("it ran")
}

/// A keystroke took about 10 ms more when every reading of the fold candidates walked all the statements.
#[gpui_kit::test]
async fn ed4_a_keystroke_does_not_walk_a_large_document(cx: &mut TestAppContext) {
    let time = |statements: usize, cx: &mut TestAppContext| {
        let source: String = (0..statements)
            .map(|n| format!("const value{n} = {n};\n"))
            .collect();
        let probe = open("typescript", &source, cx);
        let middle = source[..source.len() / 2].rfind('\n').unwrap() + 1;
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(middle..middle, cx)
        });
        shortest(30, || {
            probe.edit(cx, |editor, window, cx| editor.insert("1", window, cx));
        })
    };
    let small = time(100, cx);
    let large = time(104_000, cx);
    assert!(
        large < small + Duration::from_millis(3),
        "{large:?} in a large document, {small:?} in a small one"
    );
}

/// A large document that is folded whole: every reading of it looked for every fold among all the
/// candidates. Read folded and unfolded in turns, so that both are measured as busy as the machine is
/// (docs/plans/stage-2a/report-step-4-flaky-2.md); the shortest of each.
#[gpui_kit::test]
async fn ed4_the_folds_of_a_large_document_are_kept_without_a_stall(cx: &mut TestAppContext) {
    let block = "function f() {\n  a();\n  b();\n}\n";
    let probe = open("typescript", &block.repeat(5_000), cx);
    let candidates = folds(&probe, cx);
    assert_eq!(candidates.len(), 5_000);
    let read = |cx: &mut TestAppContext| {
        let candidates = candidates.clone();
        let began = Instant::now();
        probe.edit(cx, |editor, _, cx| {
            editor.apply_highlighter_fold_candidates(candidates, cx);
        });
        began.elapsed()
    };
    let (mut unfolded, mut folded) = (Duration::MAX, Duration::MAX);
    for _ in 0..9 {
        probe.edit(cx, |editor, _, cx| editor.unfold_all(cx));
        unfolded = unfolded.min(read(cx));
        probe.edit(cx, |editor, _, cx| editor.fold_all(cx));
        folded = folded.min(read(cx));
    }
    assert!(
        folded < unfolded * 3 + Duration::from_millis(2),
        "{folded:?} with every candidate folded, {unfolded:?} without"
    );
}

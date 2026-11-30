//! Two texts → the groups of changed lines → a unified patch that `DiffFile::parse` of gpui-kit reads.
//!
//! The diff of gpui-kit is built from the text of a patch only. `similar`'s own unified writer loses `\r\n`
//! (the tests of gpui-kit say so and write their patch by hand), so the patch is written here from the
//! groups: every line keeps its own line break, a last line without one gets `\ No newline at end of file`.

use std::{ops::Range, time::Duration};

use similar::{Algorithm, DiffTag, TextDiff};

/// A run of changed lines: lines of the old text that go, lines of the new one that come. Zero-based,
/// half-open; an empty side is the place where the other side's lines are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The lines of a text, each with its line break.
pub fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Joins neighbouring changes (a replacement comes as a deletion and an insertion) into one group.
fn push(groups: &mut Vec<Group>, old: Range<usize>, new: Range<usize>) {
    if let Some(last) = groups.last_mut()
        && last.old.end == old.start
        && last.new.end == new.start
    {
        last.old.end = old.end;
        last.new.end = new.end;
        return;
    }
    groups.push(Group { old, new });
}

/// The groups by `similar`, the crate the product has. A diff that takes longer than `deadline` gives up on
/// the details: the groups become bigger, not wrong.
pub fn similar_groups(
    old: &[&str],
    new: &[&str],
    algorithm: Algorithm,
    deadline: Duration,
) -> Vec<Group> {
    let diff = TextDiff::configure()
        .algorithm(algorithm)
        .timeout(deadline)
        .diff_slices(old, new);
    let mut groups = Vec::new();
    for op in diff.ops() {
        let (tag, old, new) = op.as_tag_tuple();
        if tag != DiffTag::Equal {
            push(&mut groups, old, new);
        }
    }
    groups
}

/// The groups by `imara-diff`, with the line heuristics of git (`postprocess_lines`).
pub fn imara_groups(old: &str, new: &str, algorithm: imara_diff::Algorithm) -> Vec<Group> {
    let input = imara_diff::InternedInput::new(old, new);
    let mut diff = imara_diff::Diff::compute(algorithm, &input);
    diff.postprocess_lines(&input);
    let mut groups = Vec::new();
    for hunk in diff.hunks() {
        push(
            &mut groups,
            hunk.before.start as usize..hunk.before.end as usize,
            hunk.after.start as usize..hunk.after.end as usize,
        );
    }
    groups
}

/// The same by `gix-imara-diff`, the copy of imara-diff in gitoxide.
pub fn gix_groups(old: &str, new: &str, algorithm: gix_imara_diff::Algorithm) -> Vec<Group> {
    let input = gix_imara_diff::InternedInput::new(old, new);
    let mut diff = gix_imara_diff::Diff::compute(algorithm, &input);
    diff.postprocess_lines(&input);
    let mut groups = Vec::new();
    for hunk in diff.hunks() {
        push(
            &mut groups,
            hunk.before.start as usize..hunk.before.end as usize,
            hunk.after.start as usize..hunk.after.end as usize,
        );
    }
    groups
}

/// Git's rule for a binary file: a zero byte in the first 8000 bytes.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|byte| *byte == 0)
}

/// The header of a hunk side: a side without lines names the line before them.
fn side(range: &Range<usize>) -> String {
    if range.is_empty() {
        format!("{},0", range.start)
    } else {
        format!("{},{}", range.start + 1, range.len())
    }
}

/// A unified patch of `groups` with `context` unchanged lines around them, `None` for the whole file in one
/// hunk (then the diff can show every unchanged line on request).
pub fn unified(
    path: &str,
    old: &[&str],
    new: &[&str],
    groups: &[Group],
    context: Option<usize>,
) -> String {
    let mut patch = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n");
    if groups.is_empty() {
        return patch;
    }
    let context = context.unwrap_or(usize::MAX / 4);
    for hunk in hunks(groups, context) {
        let (first, last) = (&groups[hunk.start], &groups[hunk.end - 1]);
        let before = first.old.start.min(context);
        let after = (old.len() - last.old.end).min(context);
        let old_range = first.old.start - before..last.old.end + after;
        let new_range = first.new.start - before..last.new.end + after;
        patch.push_str(&format!(
            "@@ -{} +{} @@\n",
            side(&old_range),
            side(&new_range)
        ));
        let mut line = |prefix: char, text: &str| {
            patch.push(prefix);
            patch.push_str(text);
            if !text.ends_with('\n') {
                patch.push_str("\n\\ No newline at end of file\n");
            }
        };
        let mut at = old_range.start;
        for group in &groups[hunk.clone()] {
            for text in &old[at..group.old.start] {
                line(' ', text);
            }
            for text in &old[group.old.clone()] {
                line('-', text);
            }
            for text in &new[group.new.clone()] {
                line('+', text);
            }
            at = group.old.end;
        }
        for text in &old[at..old_range.end] {
            line(' ', text);
        }
    }
    patch
}

/// The hunks: groups whose context touches go together. Ranges of `groups`.
pub fn hunks(groups: &[Group], context: usize) -> Vec<Range<usize>> {
    let mut hunks: Vec<Range<usize>> = Vec::new();
    for (ix, group) in groups.iter().enumerate() {
        match hunks.last_mut() {
            Some(hunk)
                if groups[hunk.end - 1].old.end.saturating_add(2 * context) >= group.old.start =>
            {
                hunk.end = ix + 1;
            }
            _ => hunks.push(ix..ix + 1),
        }
    }
    hunks
}

/// The patch of a binary file, as git writes it without `--binary`.
pub fn binary(path: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex 1111111..2222222 100644\nBinary files a/{path} and b/{path} differ\n"
    )
}

/// The text after the groups `keep` of `groups` are applied to `old`, the others not: what the index has after
/// staging the chosen fragments (GIT-2), or the document after reverting the others (GIT-1, GIT-3).
pub fn apply_some(old: &[&str], new: &[&str], groups: &[Group], keep: &[bool]) -> String {
    let mut text = String::new();
    let mut at = 0;
    for (group, keep) in groups.iter().zip(keep) {
        text.extend(old[at..group.old.start].iter().copied());
        if *keep {
            text.extend(new[group.new.clone()].iter().copied());
        } else {
            text.extend(old[group.old.clone()].iter().copied());
        }
        at = group.old.end;
    }
    text.extend(old[at..].iter().copied());
    text
}

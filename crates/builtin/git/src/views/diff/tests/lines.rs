//! The flags of the lines of a tab of a commit (G5, GT-26, docs/decisions/0196).

use rune::{KeyEvent, Mods};

use super::*;
use crate::{
    diff::{
        Ignore, Lines,
        commands::{BY_LINES, OF_A_COMMIT},
    },
    views::{diff::lines::line_key, testing::focus},
};

/// Two lines changed, and a line that comes after them.
const OLD: &str = "0\n1\n2\n3\n4\n5\n";
const NEW: &str = "0\nONE\nTWO\n3\nnew\n4\n5\n";

fn a_tab(old: &str, new: &str) -> (Arc<Fake>, Arc<Commit>) {
    let (_, commit) = a_tab_of_a_commit();
    let source = Fake::new(old, new);
    *source.commit.lock().unwrap() = Some(commit.clone());
    (source, commit)
}

fn flags(rt: &Runtime<Stage>, lines: &[(usize, usize)]) -> Vec<String> {
    let flags = lines.iter();
    flags
        .map(|(group, line)| is_checked(rt, &line_key(*group, *line)).unwrap_or("none".into()))
        .collect()
}

fn state(view: &DiffView, group: usize) -> Resolved {
    view.core.group_states().unwrap()[group].clone()
}

fn left_out(old: &[usize], new: &[usize]) -> Resolved {
    Resolved::Part(Lines {
        old: old.iter().copied().collect(),
        new: new.iter().copied().collect(),
    })
}

/// G5, GT-26: Split Chunks into Smaller Parts gives each changed line a flag beside the one of its group; a line that is
/// left out makes the group, the file and the window Commit partly chosen, and the flag of the group takes it whole again.
/// In one column the line that goes and the one that comes have a flag each. The next tab has them too.
#[test]
fn g5_gt26_the_lines_have_flags() {
    let (source, commit) = a_tab(OLD, NEW);
    let (mut rt, view, _) = open(&source, &DiffKey::for_commit(PATH));
    let all = [(0, 0), (0, 1), (1, 0)];
    assert_eq!(flags(&rt, &all), ["none"; 3], "not at first");
    run(&mut rt, BY_LINES);
    assert_eq!(flags(&rt, &all), ["checked"; 3]);
    assert_eq!(
        label(&rt, &line_key(0, 0)).as_deref(),
        Some("Include line 2 in the commit")
    );
    let (group, line) = (
        element(&rt, &choose_key(0)).rect,
        element(&rt, &line_key(0, 0)).rect,
    );
    assert!(group[0] + group[2] <= line[0] && group[1] == line[1]);

    click(&mut rt, &line_key(0, 1));
    assert_eq!(flags(&rt, &all), ["checked", "unchecked", "checked"]);
    assert_eq!(state(&view, 0), left_out(&[1], &[1]));
    let mixed = Some("mixed".to_owned());
    assert_eq!(is_checked(&rt, &choose_key(0)), mixed);
    assert_eq!(is_checked(&rt, "diff-file-flag"), mixed);
    assert_eq!(
        label(&rt, "diff-differences").as_deref(),
        Some("2 differences, 2 included")
    );
    assert_eq!(current(&view), Some(0));
    click(&mut rt, &choose_key(0));
    assert_eq!(state(&view, 0), Resolved::In, "a part becomes the whole");

    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    let of_the_first = [(0, 0), (0, 1), (0, 2), (0, 3)];
    assert_eq!(flags(&rt, &of_the_first), ["checked"; 4]);
    assert_eq!(
        label(&rt, &line_key(0, 0)).as_deref(),
        Some("Include the deletion of line 2 in the commit")
    );
    click(&mut rt, &line_key(0, 0));
    assert_eq!(state(&view, 0), left_out(&[0], &[]));
    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    assert_eq!(flags(&rt, &all), ["mixed", "checked", "checked"]);
    click(&mut rt, &line_key(0, 0));
    assert_eq!(state(&view, 0), Resolved::In);

    let (mut next, _, _) = open(&source, &DiffKey::for_commit(PATH));
    assert_eq!(flags(&next, &all), ["checked"; 3], "the next tab");
    commit.set_operation(Some(crate::repository::Operation::Merge));
    wait_until(&mut next, "the flags are off", |rt| {
        is_off(rt, &line_key(0, 0))
    });
    run(&mut rt, BY_LINES);
    assert_eq!(flags(&rt, &all), ["none"; 3]);
    assert!(!source.by_lines());
}

/// G5, UI-4: the arrows go from line to line over the unchanged ones, Space chooses the line and Shift+Space its group.
#[test]
fn g5_ui4_the_keys_choose_the_lines() {
    let (source, _) = a_tab(OLD, NEW);
    let (mut rt, view, _) = open(&source, &DiffKey::for_commit(PATH));
    let space = || Key::Text(" ".into());
    run(&mut rt, BY_LINES);
    focus(&mut rt, ROOT);
    press(&mut rt, Key::Down);
    press(&mut rt, space());
    assert_eq!(state(&view, 0), left_out(&[0], &[0]), "the first line");
    press(&mut rt, Key::Down);
    press(&mut rt, space());
    assert_eq!(state(&view, 0), Resolved::Out);
    press(&mut rt, Key::Down);
    assert_eq!(current(&view), Some(1), "over the unchanged one");
    press(&mut rt, space());
    assert_eq!(state(&view, 1), Resolved::Out);
    press(&mut rt, Key::Down);
    assert_eq!(current(&view), Some(1), "the last one");
    press(&mut rt, Key::Up);
    press(&mut rt, space());
    assert_eq!(state(&view, 0), left_out(&[0], &[0]), "the second line");
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    rt.key(KeyEvent {
        key: space(),
        mods: shift,
    });
    settle(&mut rt, 2);
    assert_eq!(state(&view, 0), Resolved::In, "the group");
    press(&mut rt, space());
    assert_eq!(
        state(&view, 0),
        Resolved::Out,
        "the keys are at the group now"
    );
}

/// G5: a line out of sight is shown when the keys come to it, at the edge it comes from.
#[test]
fn g5_ui4_the_line_of_the_keys_is_in_sight() {
    let old = numbered(200);
    let new =
        old.replacen("line2 = 2;", "line2 = 0;", 1)
            .replacen("line150 = 150;", "line150 = 0;", 1);
    let (source, _) = a_tab(&old, &new);
    source.set_collapsed(false);
    source.set_by_lines(true);
    let (mut rt, _, _) = open(&source, &DiffKey::for_commit(PATH));
    focus(&mut rt, ROOT);
    let is_in_sight = |rt: &Runtime<Stage>, group: usize| {
        let body = element(rt, BODY).rect;
        let flag = found(rt, &line_key(group, 0)).map(|flag| flag.rect);
        flag.is_some_and(|flag| flag[1] >= body[1] && flag[1] + flag[3] <= body[1] + body[3])
    };
    press(&mut rt, Key::Down);
    assert_eq!(rt.scroll_offset_f64(BODY).unwrap().1, 0., "it is in sight");
    press(&mut rt, Key::Down);
    settle(&mut rt, 2);
    assert!(is_in_sight(&rt, 1) && !is_in_sight(&rt, 0));
    press(&mut rt, Key::Up);
    settle(&mut rt, 2);
    assert!(is_in_sight(&rt, 0));
}

/// G5: a tab that is not of a commit has nothing to choose: no flags, and the command is not for it.
#[test]
fn g5_only_a_tab_of_a_commit_has_flags() {
    let (source, _) = a_tab(OLD, NEW);
    let is_of_a_commit = |rt: &Runtime<Stage>| rt.active_key_context().has_tag(OF_A_COMMIT);
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    focus(&mut rt, ROOT);
    assert!(!is_of_a_commit(&rt) && found(&rt, BY_LINES).is_none());
    run(&mut rt, BY_LINES);
    assert_eq!(flags(&rt, &[(0, 0)]), ["none"]);
    assert!(!source.by_lines());
    let (mut rt, _, _) = open(&source, &DiffKey::for_commit(PATH));
    focus(&mut rt, ROOT);
    assert!(is_of_a_commit(&rt) && found(&rt, BY_LINES).is_some());
}

/// G5, G19: a difference that is shown may be a part of a group of git, and the flag of a line is about the line in the whole
/// group: the lines that are not shown stay in the commit.
#[test]
fn g19_g5_a_line_of_a_part_of_a_group() {
    let (source, _) = a_tab("0\na\nb\nc\n9\n", "0\n a\n b\nC\n9\n");
    source.options.lock().unwrap().ignore = Ignore::Trim;
    let (mut rt, view, _) = open(&source, &DiffKey::for_commit(PATH));
    run(&mut rt, BY_LINES);
    assert_eq!(groups(&view), 1);
    assert_eq!(flags(&rt, &[(0, 0)]), ["checked"]);
    click(&mut rt, &line_key(0, 0));
    assert_eq!(state(&view, 0), left_out(&[2], &[2]));
    assert_eq!(flags(&rt, &[(0, 0)]), ["unchecked"]);
    assert_eq!(is_checked(&rt, &choose_key(0)).as_deref(), Some("mixed"));
}

//! Compact Mode in the windows of git (U14, docs/decisions/0188, 0195): the rows and the bars are lower, and the rows stand
//! one under another as before.

use rune::Runtime;
use webcyclone_builtin_git::views::{BRANCHES, LIST, branch_key, commit_key};
use webcyclone_ui::{
    State,
    shell::compact::TOGGLE,
    testing::{rect, settle},
};

use crate::git_views::{
    kit::{execute, wait_for},
    log::{MAIN, TOPIC, repository, started, wait_for_commits},
};

/// The heights of the bar of the log, of a row of a commit and of a branch.
fn heights(rt: &Runtime<State>) -> [f32; 3] {
    let keys = ["git-log-bar".to_owned(), commit_key(1), branch_key(TOPIC)];
    keys.map(|key| rect(rt, &key)[3])
}

fn stand_together(rt: &Runtime<State>) {
    for (above, below) in [
        (commit_key(0), commit_key(1)),
        (commit_key(3), commit_key(4)),
    ] {
        let ([_, y, _, height], [_, next, ..]) = (rect(rt, &above), rect(rt, &below));
        assert!(
            (y + height - next).abs() < 0.5,
            "{above}: {y} {height} {next}"
        );
    }
    // The step of the list of the branches is the height of its rows.
    let ([_, y, _, height], [_, next, ..]) = (
        rect(rt, &branch_key("group:local")),
        rect(rt, &branch_key(MAIN)),
    );
    assert!(
        (y + height - next).abs() < 0.5,
        "branches: {y} {height} {next}"
    );
    let inside = rect(rt, LIST);
    assert!(rect(rt, &commit_key(0))[1] >= inside[1] - 0.5);
    assert!(rect(rt, &branch_key(MAIN))[1] >= rect(rt, BRANCHES)[1] - 0.5);
}

#[test]
fn u14_the_rows_and_the_bars_of_git_are_lower_in_compact_mode() {
    let project = repository();
    let mut rt = started(&project);
    wait_for_commits(&mut rt, 6);
    assert_eq!(heights(&rt), [32., 22., 24.]);
    stand_together(&rt);
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for(&mut rt, "the mode", |rt| rt.state.look.is_compact);
    settle(&mut rt, 40);
    assert_eq!(heights(&rt), [26., 20., 20.]);
    stand_together(&rt);
}

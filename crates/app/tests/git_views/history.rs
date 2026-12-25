//! U18, UI-159 on Rune (docs/decisions/0193): Local History with the views of git, which draw its differences, and with
//! the watcher of the project, which tells it of the changes.

use rune::Runtime;
use webcyclone_core::{
    api::commands::Argument,
    local_history::{Condition, LocalHistory},
};
use webcyclone_ui::{State, local_history, testing::open_file};

use crate::git_views::{
    diff::wait_for_differences,
    kit::{execute, wait_for, window, words, write},
    support,
};

fn history(rt: &Runtime<State>) -> LocalHistory {
    rt.state.project.as_ref().unwrap().local_history.clone()
}

fn header(rt: &Runtime<State>, side: &str) -> String {
    words(rt, &format!("diff-header-{side}")).unwrap_or_default()
}

/// UI-159: what another program did to a file is in its history by itself. A state is compared with the file as it is
/// now; Show This Change has the file before it and after it; a file that is gone is compared with nothing.
#[test]
fn u18_ui159_a_state_is_compared_with_the_file() {
    let project = support::project().file("a.ts", "one\ntwo\n");
    let mut rt = window(&project);
    wait_for(&mut rt, "the history begins", |rt| {
        history(rt).condition() == Condition::Ready
    });
    for (text, count) in [("1\ntwo\n", 1), ("1\n2\n", 2)] {
        write(&project, "a.ts", text);
        wait_for(&mut rt, "the change is kept", |rt| {
            history(rt).records().len() == count
        });
    }
    open_file(&mut rt, "a.ts");
    execute(&mut rt, local_history::SHOW, Vec::new());
    let row = |node: &str| vec![Argument::new("element", node)];
    execute(&mut rt, local_history::COMPARE, row("first"));
    wait_for_differences(&mut rt, 1);
    assert_eq!(
        header(&rt, "old"),
        "a.ts (when the history began), read-only"
    );
    assert_eq!(header(&rt, "new"), "a.ts, a.ts");

    let last = history(&rt).records()[1].number;
    execute(
        &mut rt,
        local_history::SHOW_CHANGE,
        row(&format!("state:{last}")),
    );
    wait_for(&mut rt, "the change", |rt| {
        header(rt, "old") == "a.ts (before), read-only"
    });
    wait_for_differences(&mut rt, 1);
    assert!(header(&rt, "new").starts_with("a.ts (20"));

    // A file that is open nowhere: the document of an open one stays with its text.
    write(&project, "gone.ts", "one\n");
    wait_for(&mut rt, "the new file is kept", |rt| {
        history(rt).records().len() == 3
    });
    std::fs::remove_file(project.root().join("gone.ts")).unwrap();
    wait_for(&mut rt, "the deletion is kept", |rt| {
        history(rt).records().len() == 4
    });
    execute(&mut rt, local_history::SHOW_PROJECT, Vec::new());
    let gone = history(&rt).records()[2].number;
    execute(
        &mut rt,
        local_history::COMPARE,
        row(&format!("file:{gone}:gone.ts")),
    );
    wait_for_differences(&mut rt, 1);
}

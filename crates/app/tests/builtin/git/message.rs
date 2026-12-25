//! What Claude Code is given for the message of a commit (L36, LG-127, docs/decisions/0212) on real repositories, with a
//! program of the test in its place. The button and the field are in `crates/app/tests/git_views/commit.rs`.

use std::time::{Duration, Instant};

use super::{
    commit::{changes_become, start_on},
    support::{Fixture, Running, executable, write},
};
use webcyclone_builtin_git::{
    commit::group_keys,
    diff::{self, DiffKey, Difference},
};
use webcyclone_core::{
    TrustLevel,
    api::{
        settings::Setting,
        values::{Value, ValueKind},
    },
    testing::{plugins::plugin, wait},
};

/// The setting with the program of Claude Code.
const PROGRAM: &str = "agent.claude-path";

/// The program answers with `Written` and keeps what it was given.
fn with_an_agent(fixture: &Fixture, running: &Running) {
    let (program, input) = (fixture.path("claude"), fixture.path("input"));
    let script = format!("#!/bin/sh\ncat > '{}'\nprintf Written\n", input.display());
    executable(&program, &script);
    // The plugin `agent` has the setting; here only its setting is there.
    let setting = Setting {
        key: PROGRAM.into(),
        kind: ValueKind::Text,
        default: Value::Text("claude".into()),
        description_key: "title".into(),
        choices: Vec::new(),
        program: true,
    };
    let agent = plugin("agent", vec![setting.into()]);
    let registry = &running.host.registry;
    registry.register(agent, TrustLevel::BuiltIn).unwrap();
    let program = program.display().to_string();
    running.host.settings.set(PROGRAM, program);
}

fn until(what: &str, is_so: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_so() {
        assert!(Instant::now() < deadline, "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs the command; what the program was given.
fn given(fixture: &Fixture, running: &Running) -> String {
    running
        .command("git.write-commit-message", Vec::new())
        .unwrap();
    until("the message", || {
        let state = running.git.commit().lock();
        state.message == "Written" && !state.writing
    });
    std::fs::read_to_string(fixture.path("input")).unwrap()
}

fn choose(running: &Running, path: &str) {
    let mut state = running.git.commit().lock();
    let tree = state.tree.clone().unwrap();
    state.choice.set(tree.change(path).unwrap(), true);
}

/// The groups of a file that the person left out are not in what the agent is given, nor is a file left out whole, even
/// when the name of a chosen one is a pattern for it.
#[test]
fn l36_lg127_the_agent_is_given_the_chosen_lines() {
    let fixture = Fixture::new();
    let root = fixture.repository("chosen");
    let ten = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    fixture.commit(&root, "ten.txt", ten, "ten");
    fixture.commit(&root, "[ab]b.txt", "b\n", "a pattern");
    fixture.commit(&root, "bb.txt", "b\n", "b");
    write(
        &root.join("ten.txt"),
        &ten.replace("2\n", "two\n").replace("9\n", "nine\n"),
    );
    write(&root.join("[ab]b.txt"), "chosen\n");
    write(&root.join("bb.txt"), "left out\n");
    let running = start_on(&fixture, &root);
    with_an_agent(&fixture, &running);
    changes_become(
        &running,
        &["[ab]b.txt Modified", "bb.txt Modified", "ten.txt Modified"],
    );
    let sides = wait(diff::source(&running.git).read(&DiffKey::for_commit("ten.txt"))).unwrap();
    let keys = group_keys(&Difference::new(sides.old, sides.new));
    running
        .git
        .commit()
        .set_group("ten.txt", &keys, keys[1], false);
    running.git.commit().toggle("file:bb.txt");

    let input = given(&fixture, &running);
    for words in ["\n-2\n", "\n+two\n", "\n+chosen\n", "a pattern\n"] {
        assert!(input.contains(words), "{words}: {input}");
    }
    for words in ["nine", "left out"] {
        assert!(!input.contains(words), "{words}: {input}");
    }
}

/// Before the first commit there is nothing to compare with: the files are given as they are.
#[test]
fn l36_lg127_the_message_of_the_first_commit() {
    let fixture = Fixture::new();
    let root = fixture.path("first");
    std::fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    write(&root.join("a.txt"), "added\n");
    write(&root.join("new.txt"), "not in git yet\n");
    fixture.git(&root, &["add", "a.txt"]);
    let running = start_on(&fixture, &root);
    with_an_agent(&fixture, &running);
    changes_become(&running, &["a.txt Added", "new.txt Untracked"]);
    choose(&running, "new.txt");
    let input = given(&fixture, &running);
    assert!(input.contains("New file a.txt\nadded\n"), "{input}");
    assert!(
        input.contains("New file new.txt\nnot in git yet\n"),
        "{input}"
    );
}

/// With Amend on the agent knows that the changes go into the last commit, and what it says.
#[test]
fn l36_lg127_the_message_of_an_amended_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("amended");
    fixture.commit(&root, "b.txt", "b\n", "Add b");
    write(&root.join("b.txt"), "B\n");
    let running = start_on(&fixture, &root);
    with_an_agent(&fixture, &running);
    changes_become(&running, &["b.txt Modified"]);
    until("the last commit", || running.git.commit().set_amend(true));
    let input = given(&fixture, &running);
    let words =
        "The changes go into the last commit, write the message for both. It has now:\n\nAdd b\n";
    assert!(input.contains(words), "{input}");
}

/// Nothing is chosen: the window says so, as for a commit, and no program runs.
#[test]
fn l36_lg127_there_is_nothing_to_give() {
    let fixture = Fixture::new();
    let root = fixture.repository("nothing");
    write(&root.join("a.txt"), "ONE\ntwo\nthree\n");
    let running = start_on(&fixture, &root);
    with_an_agent(&fixture, &running);
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().toggle("file:a.txt");
    running
        .command("git.write-commit-message", Vec::new())
        .unwrap();
    let state = running.git.commit().lock();
    assert!(state.said.is_some() && !state.writing);
    assert!(!fixture.path("input").exists());
}

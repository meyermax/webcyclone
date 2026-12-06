//! Question 5: the rollback. One command takes the last change of an agent, a change by its id, or every change
//! of an agent after a mark; it is a reverse commit, the history is not rewritten, and it never writes over an
//! edit of a person.

use std::fs;

use super::support::{World, agent, copy_example};
use crate::{Actor, Kind, Scope, Target};

/// AG-4: the last change of an agent is rolled back by one command, and the files are as before it.
#[test]
fn ag4_the_last_change_of_an_agent_is_rolled_back_by_one_command() {
    let world = World::new();
    world.write("settings.toml", "editor.fontSize = 12\n");
    world.set("editor.fontSize", "14").unwrap();
    let before = world.changes().len();
    let applied = world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 12\n");
    assert_eq!(applied.paths, ["settings.toml"]);
    let changes = world.changes();
    assert_eq!(
        changes.len(),
        before + 1,
        "a reverse commit, nothing rewritten"
    );
    let marks = changes[0].marks.clone().unwrap();
    assert_eq!(marks.kind, Kind::Rollback);
    assert_eq!(
        marks.rolls_back.first().map(String::as_str),
        Some(changes[1].id.as_str())
    );
    assert_eq!(
        changes[1].rolled_back_by.as_deref(),
        Some(changes[0].id.as_str())
    );
    assert_eq!(world.dirty(), "", "index and files are the commit");
    // The next "last" is the change before, not the rollback.
    let refusal = world.repo.rollback(&agent(), &Target::Last).unwrap_err();
    assert_eq!(
        refusal.code,
        super::codes::NOTHING_TO_ROLL_BACK,
        "{refusal}"
    );
}

/// AG-4: a change that is not the last: later changes in other lines and files stay.
#[test]
fn ag4_a_change_that_is_not_the_last_is_rolled_back_when_its_lines_are_its_own() {
    let world = World::new();
    world.write("settings.toml", "a = 1\nb = 1\nc = 1\nd = 1\ne = 1\n");
    let first = world.set("a", "2").unwrap().commit.unwrap();
    world.set("e", "2").unwrap();
    world.bind("cmd-k", "\"x\"").unwrap();
    world.write("plugins/acme.p/plugin.toml", "id = \"acme.p\"\n");
    world.set("c", "2").unwrap();
    world
        .repo
        .rollback(&agent(), &Target::Change(first[..8].to_owned()))
        .unwrap();
    assert_eq!(
        world.read("settings.toml"),
        "a = 1\nb = 1\nc = 2\nd = 1\ne = 2\n"
    );
    assert_eq!(world.read("keymap.toml"), "cmd-k = \"x\"\n");
    assert!(world.exists("plugins/acme.p/plugin.toml"));
}

/// AG-4, AG-6: the lines of a change were changed later — by a person, or by another change of an agent: the
/// rollback is refused with the paths and the later changes, and nothing is written.
#[test]
fn ag4_ag6_a_rollback_whose_lines_were_changed_later_is_refused_with_what_changed_them() {
    let world = World::new();
    world.write("settings.toml", "editor.fontSize = 12\n");
    let first = world.set("editor.fontSize", "14").unwrap().commit.unwrap();
    // A person changes the same line.
    world.write("settings.toml", "editor.fontSize = 16\n");
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Change(first.clone()))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::CONFLICT, "{refusal}");
    assert!(refusal.place.contains("settings.toml"), "{refusal}");
    assert!(refusal.message.contains("edits found"), "{refusal}");
    assert!(refusal.fix.contains("nothing was changed"), "{refusal}");
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 16\n");
    assert_eq!(
        world.kinds()[0],
        Kind::Found,
        "the person's edit is safe in the history"
    );

    // Another change of an agent on the same line.
    world.set("editor.fontSize", "18").unwrap();
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Change(first))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::CONFLICT);
    assert!(
        refusal.message.contains("agent test-agent settings.set"),
        "{refusal}"
    );
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 18\n");
    // The last one is its own: it goes.
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 16\n");
}

/// AG-4: a rollback is rolled back by its id (a redo); the change is in effect again and is the last one again.
#[test]
fn ag4_a_rollback_is_rolled_back_by_its_id() {
    let world = World::new();
    world.set("editor.fontSize", "14").unwrap();
    let rollback = world
        .repo
        .rollback(&agent(), &Target::Last)
        .unwrap()
        .commit
        .unwrap();
    assert!(!world.exists("settings.toml"));
    world
        .repo
        .rollback(&agent(), &Target::Change(rollback.clone()))
        .unwrap();
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 14\n");
    let changes = world.changes();
    assert_eq!(changes[1].id, rollback);
    assert!(
        changes[1].rolled_back_by.is_some(),
        "the rollback is undone"
    );
    assert!(
        changes[2].rolled_back_by.is_none(),
        "the change is in effect again"
    );
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Change(rollback))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::ALREADY_ROLLED_BACK, "{refusal}");
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(!world.exists("settings.toml"));
}

/// AG-4: the creation of a plugin rolled back: its folder is gone. A hidden file a program left in it keeps the
/// folder, without the files of the plugin.
#[test]
fn ag4_rolling_back_the_creation_of_a_plugin_removes_its_folder() {
    let world = World::new();
    world.create_plugin("acme.new", "acme.todo").unwrap();
    assert!(world.exists("plugins/acme.new/src/scan.ts"));
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(
        !world.exists("plugins/acme.new"),
        "{:?}",
        fs::read_dir(world.path("plugins")).map(|d| d.count())
    );

    world.create_plugin("acme.new", "acme.todo").unwrap();
    world.write("plugins/acme.new/.DS_Store", "finder");
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(!world.exists("plugins/acme.new/plugin.toml"));
    assert!(
        world.exists("plugins/acme.new/.DS_Store"),
        "not ours to remove"
    );
}

/// AG-4, PL-21: a freeze rolled back: `frozen/` is gone, the draft is as it was.
#[test]
fn ag4_pl21_rolling_back_a_freeze_removes_frozen() {
    let world = World::new();
    copy_example(&world, "acme.hello");
    world.freeze("acme.hello").unwrap();
    assert!(world.exists("plugins/acme.hello/frozen/frozen.toml"));
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(!world.exists("plugins/acme.hello/frozen"));
    assert!(world.exists("plugins/acme.hello/src/main.ts"));
}

/// AG-4, AG-5: an edit of `plugin.toml` that narrowed the permissions, rolled back: the file asks for the wider
/// ones again. Whether a person is asked is the decision of the host (`Answers`: by id and place); the
/// repository only brings the file back (the application probe shows the rest).
#[test]
fn ag4_ag5_rolling_back_a_narrowing_of_permissions_brings_the_request_back() {
    let world = World::new();
    copy_example(&world, "acme.todo");
    world.repo.ensure().unwrap();
    let manifest = "plugins/acme.todo/plugin.toml";
    let wide = world.read(manifest);
    assert!(wide.contains("[permissions]"), "{wide}");
    let narrow: String = wide
        .lines()
        .filter(|line| !line.starts_with("files"))
        .map(|line| format!("{line}\n"))
        .collect();
    world.write(manifest, &narrow);
    world
        .repo
        .commit_agent(
            &agent(),
            "Ask for less",
            "",
            &Scope::Paths(vec![manifest.into()]),
        )
        .unwrap();
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read(manifest), wide);
}

/// AG-4: everything of agents since a mark goes in one command and one commit, newest first; the edits found
/// meanwhile stay.
#[test]
fn ag4_every_change_of_an_agent_since_a_mark_is_rolled_back_and_found_edits_stay() {
    let world = World::new();
    world.write("settings.toml", "a = 1\nb = 1\nc = 1\n");
    world.repo.ensure().unwrap();
    let mark = world.changes()[0].id.clone();
    world.set("a", "2").unwrap();
    world.create_plugin("acme.new", "acme.hello").unwrap();
    world.write("keymap.toml", "\"cmd-1\" = \"person\"\n");
    world.set("c", "2").unwrap();
    let applied = world.repo.rollback(&agent(), &Target::Since(mark)).unwrap();
    assert_eq!(world.read("settings.toml"), "a = 1\nb = 1\nc = 1\n");
    assert!(!world.exists("plugins/acme.new"));
    assert_eq!(
        world.read("keymap.toml"),
        "\"cmd-1\" = \"person\"\n",
        "found, so it stays"
    );
    assert!(applied.paths.contains(&"settings.toml".to_owned()));
    // One commit rolls back the three, the latest first: one change, and one rollback of it brings all back.
    let changes = world.changes();
    let marks = changes[0].marks.clone().expect("marks");
    assert_eq!(marks.kind, Kind::Rollback);
    let agents: Vec<String> = changes
        .iter()
        .filter(|change| {
            change
                .marks
                .as_ref()
                .is_some_and(|marks| marks.kind == Kind::Agent)
        })
        .map(|change| change.id.clone())
        .collect();
    assert_eq!(marks.rolls_back, agents, "{changes:#?}");
    assert_eq!(applied.rolled_back, agents);
    assert_eq!(world.dirty(), "");
}

/// AG-4, AG-6: everything since a mark stops at the first conflict and writes nothing.
#[test]
fn ag4_ag6_a_rollback_since_a_mark_with_a_conflict_writes_nothing() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    let mark = world.changes()[0].id.clone();
    world.bind("cmd-1", "\"x\"").unwrap();
    world.set("a", "2").unwrap();
    world.write("settings.toml", "a = 3\n");
    let head = world.repo.record_found().unwrap().found.unwrap();
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Since(mark))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::CONFLICT, "{refusal}");
    assert_eq!(world.repo.head().unwrap(), head, "no commit");
    assert_eq!(
        world.read("keymap.toml"),
        "cmd-1 = \"x\"\n",
        "nothing written, the keymap neither"
    );
}

/// AG-5: an agent rolls back changes of agents and its rollbacks; not edits found, not the first commit, not a
/// rollback a person made. A person may roll back a rollback of an agent.
#[test]
fn ag5_what_an_agent_and_a_person_may_roll_back() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    let initial = world.changes()[0].id.clone();
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Change(initial))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::NOT_ROLLABLE);

    world.set("a", "2").unwrap();
    let by_person = world
        .repo
        .rollback(&Actor::Person, &Target::Last)
        .unwrap()
        .commit
        .unwrap();
    assert_eq!(world.read("settings.toml"), "a = 1\n");
    let refusal = world
        .repo
        .rollback(&agent(), &Target::Change(by_person.clone()))
        .unwrap_err();
    assert_eq!(
        refusal.code,
        super::codes::NOT_ROLLABLE,
        "the person's decision: {refusal}"
    );
    assert!(refusal.message.contains("person"), "{refusal}");

    world.set("a", "3").unwrap();
    let by_agent = world
        .repo
        .rollback(&agent(), &Target::Last)
        .unwrap()
        .commit
        .unwrap();
    world
        .repo
        .rollback(&Actor::Person, &Target::Change(by_agent))
        .unwrap();
    assert_eq!(world.read("settings.toml"), "a = 3\n");
}

/// AG-6: an id that is no change, too short, or names more than one.
#[test]
fn ag6_an_unknown_change_is_refused() {
    let world = World::new();
    world.set("a", "1").unwrap();
    for id in ["0000000000", "abc", "../../etc", "HEAD", "main"] {
        let refusal = world
            .repo
            .rollback(&agent(), &Target::Change(id.into()))
            .unwrap_err();
        assert_eq!(
            refusal.code,
            super::codes::UNKNOWN_CHANGE,
            "{id}: {refusal}"
        );
    }
}

/// AG-4, REL-1: a file written on the disk after the rollback found the edits and before it wrote: nothing is
/// written, the write stays, the agent is told to try again.
#[test]
fn ag4_rel1_a_rollback_does_not_write_over_a_file_changed_meanwhile() {
    let world = World::new();
    world.write("settings.toml", "a = 1\nb = 1\nc = 1\n");
    world.set("a", "2").unwrap();
    let file = world.path("settings.toml");
    world.repo.before_writing(move || {
        fs::write(&file, "a = 2\nb = 1\nc = 1\nperson = 1\n").unwrap();
    });
    let refusal = world.repo.rollback(&agent(), &Target::Last).unwrap_err();
    assert_eq!(refusal.code, super::codes::CHANGED_MEANWHILE, "{refusal}");
    assert_eq!(
        world.read("settings.toml"),
        "a = 2\nb = 1\nc = 1\nperson = 1\n"
    );
    assert_eq!(world.kinds()[0], Kind::Agent, "no rollback commit");
    world.repo.before_writing(|| {});
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read("settings.toml"),
        "a = 1\nb = 1\nc = 1\nperson = 1\n",
        "then the person's line is found and kept"
    );
}

/// AG-4: what an agent edited with its own tools before the repository existed is in the first commit, as the
/// configuration it found: it cannot be rolled back. So the repository is made before an agent can change
/// anything — when the control API starts, not at the first change.
#[test]
fn ag4_edits_of_an_agent_before_the_repository_exists_are_the_first_commit() {
    let world = World::new();
    world.write("plugins/acme.early/plugin.toml", "id = \"acme.early\"\n");
    let refusal = world
        .repo
        .commit_agent(&agent(), "Early", "", &Scope::Plugin("acme.early".into()))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::NOTHING, "{refusal}");
    assert_eq!(world.kinds(), [Kind::Initial]);
    assert_eq!(world.paths_of("HEAD"), ["plugins/acme.early/plugin.toml"]);
}

/// AG-4: a person saved the file of the change after it, in other lines: the rollback finds the save first, then
/// takes only the lines of the agent.
#[test]
fn ag4_a_rollback_after_a_save_of_a_person_in_the_same_file_keeps_their_lines() {
    let world = World::new();
    world.write("settings.toml", "a = 1\nb = 1\nc = 1\n");
    world.set("a", "2").unwrap();
    world.write("settings.toml", "a = 2\nb = 1\nc = 1\nperson = 1\n");
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read("settings.toml"),
        "a = 1\nb = 1\nc = 1\nperson = 1\n"
    );
    assert_eq!(
        &world.kinds()[..3],
        [Kind::Rollback, Kind::Found, Kind::Agent]
    );
}

/// AG-4, REL-1 (item 10 of the fixes of review A, docs/decisions/0102): a reader of the settings and of the keymap
/// while rollbacks write them sees the old text or the new one — never no file and never an empty one, as it would
/// while git writes a file by removing it and making it anew; a rollback of a file of a plugin is still written by
/// git.
#[test]
fn ag4_rel1_a_reader_never_sees_the_settings_missing_during_a_rollback() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    let world = World::new();
    let padding = "# a comment that makes the file long enough to be read in more than one piece\n"
        .repeat(200);
    world.write("settings.toml", &format!("{padding}editor.fontSize = 12\n"));
    world.write("keymap.toml", &format!("{padding}\"cmd-1\" = \"a.one\"\n"));
    world.repo.ensure().unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let (missing, empty, reads) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    );
    let readers: Vec<_> = ["settings.toml", "keymap.toml"]
        .into_iter()
        .map(|name| {
            let file = world.path(name);
            let (done, missing, empty, reads) =
                (done.clone(), missing.clone(), empty.clone(), reads.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::SeqCst) {
                    match fs::read(&file) {
                        Ok(bytes) if bytes.is_empty() => empty.fetch_add(1, Ordering::SeqCst),
                        Ok(_) => reads.fetch_add(1, Ordering::SeqCst),
                        Err(_) => missing.fetch_add(1, Ordering::SeqCst),
                    };
                }
            })
        })
        .collect();
    for size in 13..33 {
        world.set("editor.fontSize", &size.to_string()).unwrap();
        world.bind("\"cmd-1\"", "\"a.two\"").unwrap();
        world.repo.rollback(&agent(), &Target::Last).unwrap();
        world.repo.rollback(&agent(), &Target::Last).unwrap();
    }
    done.store(true, Ordering::SeqCst);
    for reader in readers {
        reader.join().unwrap();
    }
    assert!(reads.load(Ordering::SeqCst) > 0);
    assert_eq!(
        (missing.load(Ordering::SeqCst), empty.load(Ordering::SeqCst)),
        (0, 0),
        "reads that found no file, and an empty one, of {}",
        reads.load(Ordering::SeqCst)
    );
    assert!(
        world
            .read("settings.toml")
            .ends_with("editor.fontSize = 12\n")
    );
    assert!(
        world
            .read("keymap.toml")
            .ends_with("\"cmd-1\" = \"a.one\"\n")
    );
    // Nothing is left of the partial files, and the index agrees with the disk.
    let names: Vec<String> = fs::read_dir(&world.settings)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|name| !name.ends_with(".tmp")),
        "{names:?}"
    );
    assert_eq!(
        world.git(&["status", "--porcelain", "--untracked-files=no"]),
        ""
    );
}

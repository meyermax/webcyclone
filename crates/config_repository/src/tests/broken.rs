//! Questions 6 and 7: two agents at once, a lock left behind, a repository a person deleted, broke, or left in
//! the middle of a merge or a rebase. Actions refuse with advice (AG-6); the list still reads where git can.

use std::{
    fs,
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use super::support::{World, agent, git};
use crate::{Kind, Layout, Limits, Repository, Target};

/// AG-4, REL-1: two agents at once in one process: one after the other, every change a commit.
#[test]
fn ag4_rel1_two_agents_at_once_are_one_after_the_other() {
    let world = Arc::new(World::new());
    world.repo.ensure().unwrap();
    let agents: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|name| {
            let world = world.clone();
            thread::spawn(move || {
                for number in 0..15 {
                    world.set(&format!("{name}{number}"), "1").unwrap();
                }
            })
        })
        .collect();
    for agent in agents {
        agent.join().unwrap();
    }
    let kinds = world.kinds();
    assert_eq!(
        kinds.iter().filter(|kind| **kind == Kind::Agent).count(),
        30,
        "{kinds:?}"
    );
    assert_eq!(world.read("settings.toml").lines().count(), 30);
    assert_eq!(world.dirty(), "");
}

/// AG-4, REL-1: two processes of WebCyclone at once: the lock between processes makes them take turns.
#[test]
fn ag4_rel1_two_processes_at_once_take_turns() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let children: Vec<_> = ["p", "q"]
        .into_iter()
        .map(|prefix| {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::broken::child_sets_keys",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PROBE_SETTINGS", &world.settings)
                .env("PROBE_DATA", &world.data)
                .env("PROBE_PREFIX", prefix)
                .spawn()
                .unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(
        world
            .kinds()
            .iter()
            .filter(|kind| **kind == Kind::Agent)
            .count(),
        20
    );
    assert_eq!(world.read("settings.toml").lines().count(), 20);
}

/// Not a test by itself: a child of `ag4_rel1_two_processes_at_once_take_turns`.
#[test]
#[ignore]
fn child_sets_keys() {
    let (Some(settings), Some(data), Ok(prefix)) = (
        std::env::var_os("PROBE_SETTINGS"),
        std::env::var_os("PROBE_DATA"),
        std::env::var("PROBE_PREFIX"),
    ) else {
        return;
    };
    let settings = std::path::PathBuf::from(settings);
    let data = std::path::PathBuf::from(data);
    let world = World {
        _root: tempfile::tempdir().unwrap(),
        repo: Repository::new(git(), Layout::separate(&settings, &data)),
        settings,
        data,
    };
    for number in 0..10 {
        world.set(&format!("{prefix}{number}"), "1").unwrap();
    }
}

/// AG-6, REL-1: another WebCyclone holds the lock past the limit: a refusal, not a wait without end.
#[test]
fn ag6_rel1_a_lock_held_too_long_is_a_refusal() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let held = fs::File::options()
        .write(true)
        .open(world.repo.layout().git_dir.join("webcyclone.lock"))
        .unwrap();
    held.lock().unwrap();
    let impatient = Repository::with_limits(
        git(),
        world.repo.layout().clone(),
        Limits {
            wait: Duration::from_millis(300),
            ..Limits::default()
        },
    );
    let started = Instant::now();
    let refusal = impatient
        .change(
            &agent(),
            "settings.set",
            "x",
            &["settings.toml".to_owned()],
            |_| Ok(Vec::new()),
        )
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::BUSY, "{refusal}");
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(held);
    world.set("a", "1").unwrap();
}

/// AG-6: `index.lock` left by a `git` that was killed, or held by a person's `git`: refused with its age and
/// advice; nothing is removed by WebCyclone.
#[test]
fn ag6_an_index_lock_is_refused_with_its_age() {
    let world = World::new();
    world.set("a", "1").unwrap();
    let lock = world.repo.layout().git_dir.join("index.lock");
    fs::write(&lock, "").unwrap();
    let refusal = world.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, super::codes::INDEX_LOCKED, "{refusal}");
    assert!(
        refusal.message.contains("0 s old") && refusal.fix.contains("index.lock"),
        "{refusal}"
    );
    assert!(lock.exists());
    assert_eq!(world.changes().len(), 2, "the list reads");
    fs::remove_file(&lock).unwrap();
    world.set("a", "2").unwrap();
}

/// AG-6: the directory of git deleted by a person: the next change makes a new one; the history is gone, the
/// files are not.
#[test]
fn ag6_a_deleted_repository_is_made_again() {
    let world = World::new();
    world.set("a", "1").unwrap();
    fs::remove_dir_all(&world.repo.layout().git_dir).unwrap();
    assert_eq!(world.changes().len(), 0, "no repository, no changes");
    world.set("b", "2").unwrap();
    assert_eq!(world.kinds(), [Kind::Agent, Kind::Initial]);
    assert_eq!(world.show("HEAD~1", "settings.toml"), "a = 1\n");
}

/// AG-6: a broken repository — `HEAD` not a branch, a branch to no commit, objects lost — refuses with advice.
#[test]
fn ag6_a_broken_repository_refuses_with_advice() {
    let detached = World::new();
    detached.set("a", "1").unwrap();
    let head = detached.repo.head().unwrap();
    fs::write(
        detached.repo.layout().git_dir.join("HEAD"),
        format!("{head}\n"),
    )
    .unwrap();
    let refusal = detached.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, super::codes::BROKEN, "{refusal}");
    assert!(
        refusal.message.contains("not a branch") && refusal.fix.contains("moves"),
        "{refusal}"
    );

    let lost = World::new();
    lost.set("a", "1").unwrap();
    fs::write(
        lost.repo.layout().git_dir.join("refs/heads/main"),
        "0123456789012345678901234567890123456789\n",
    )
    .unwrap();
    let refusal = lost.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, super::codes::BROKEN, "{refusal}");

    let objects = World::new();
    objects.set("a", "1").unwrap();
    fs::remove_dir_all(objects.repo.layout().git_dir.join("objects")).unwrap();
    fs::create_dir_all(objects.repo.layout().git_dir.join("objects")).unwrap();
    let refusal = objects.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, super::codes::BROKEN, "{refusal}");
    assert_eq!(objects.read("settings.toml"), "a = 1\n", "nothing written");
}

/// AG-6: a merge or a rebase of a person not finished in the repository: actions refuse and say how to finish
/// it; the list reads.
#[test]
fn ag6_a_merge_or_a_rebase_in_the_middle_refuses_actions_and_the_list_reads() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    world.git(&["branch", "other"]);
    world.set("a", "2").unwrap();
    world.git(&["checkout", "-q", "other"]);
    fs::write(world.path("settings.toml"), "a = 3\n").unwrap();
    world.git(&[
        "-c",
        "user.name=P",
        "-c",
        "user.email=p@x",
        "commit",
        "-qam",
        "other",
    ]);
    world.git(&["checkout", "-q", "main"]);
    let _ = Command::new("git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .arg(format!(
            "--git-dir={}",
            world.repo.layout().git_dir.display()
        ))
        .arg(format!("--work-tree={}", world.settings.display()))
        .args([
            "-c",
            "user.name=P",
            "-c",
            "user.email=p@x",
            "merge",
            "other",
        ])
        .output()
        .unwrap();
    assert!(world.repo.layout().git_dir.join("MERGE_HEAD").exists());
    let refusal = world.set("b", "1").unwrap_err();
    assert_eq!(refusal.code, super::codes::IN_THE_MIDDLE, "{refusal}");
    assert!(
        refusal.message.contains("a merge") && refusal.fix.contains("--git-dir"),
        "{refusal}"
    );
    let refusal = world.repo.rollback(&agent(), &Target::Last).unwrap_err();
    assert_eq!(refusal.code, super::codes::IN_THE_MIDDLE);
    assert!(world.repo.changes(10).unwrap().len() >= 2, "the list reads");
    world.git(&["merge", "--abort"]);

    fs::create_dir_all(world.repo.layout().git_dir.join("rebase-merge")).unwrap();
    let refusal = world.set("b", "1").unwrap_err();
    assert!(refusal.message.contains("a rebase"), "{refusal}");
}

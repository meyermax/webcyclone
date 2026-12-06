//! How much of the history an operation reads (AG-4, REL-1): the list — the latest N; a rollback — from its target
//! to `HEAD`; the last change of an agent — a page from `HEAD`. The probe read all of it (636 ms with 1000 changes).

use super::support::{World, agent};
use crate::{Kind, Target};

/// Commits of agents made fast by the git of the test, without files: their kind is what counts here.
fn old_changes(world: &World, count: usize) {
    for number in 0..count {
        world.git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            &format!("settings.set: old {number}"),
            "-m",
            "WebCyclone-Change: agent\nWebCyclone-By: agent old\nWebCyclone-Method: settings.set",
        ]);
    }
}

/// The ids from `HEAD`, the latest first, as the git of the test sees them.
fn ids(world: &World) -> Vec<String> {
    world
        .git(&["rev-list", "HEAD"])
        .lines()
        .map(str::to_owned)
        .collect()
}

/// REL-1, AG-4: in a history of 250 commits, the list of 20 reads 20, the rollback of the last change of an agent
/// reads one page, a rollback by an id reads the change and what came after it, a rollback since a mark the same.
#[test]
fn rel1_ag4_an_operation_reads_only_the_history_it_needs() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    old_changes(&world, 240);
    // In folders of their own: a rollback of one does not meet the lines of another.
    for number in 0..9 {
        world
            .create_plugin(&format!("acme.p{number}"), "acme.no-console")
            .unwrap();
    }
    let all = ids(&world);
    assert_eq!(all.len(), 250);
    let read = |work: &dyn Fn()| {
        let before = world.repo.commits_read();
        work();
        world.repo.commits_read() - before
    };

    assert_eq!(
        read(&|| assert_eq!(world.repo.changes(20).unwrap().len(), 20)),
        20
    );

    let last = read(&|| {
        let applied = world.repo.rollback(&agent(), &Target::Last).unwrap();
        assert_eq!(applied.rolled_back, [all[0].clone()]);
    });
    assert!(last <= 100, "the last change read {last} commits");

    // After the rollback: the target, the five changes after it, and the rollback, which is HEAD.
    let target = all[5].clone();
    let by_id = read(&|| {
        world
            .repo
            .rollback(&agent(), &Target::Change(target[..12].to_owned()))
            .unwrap();
    });
    assert_eq!(
        by_id,
        1 + 5 + 1,
        "the target, the five after it, the rollback"
    );

    let mark = all[8].clone();
    let since = read(&|| {
        let applied = world
            .repo
            .rollback(&agent(), &Target::Since(mark.clone()))
            .unwrap();
        assert_eq!(applied.rolled_back.len(), 6, "{applied:?}");
    });
    assert_eq!(
        since,
        1 + 8 + 2,
        "the mark, the eight after it, the two rollbacks"
    );
    let kinds = world.kinds();
    assert_eq!(kinds[0], Kind::Rollback);
}

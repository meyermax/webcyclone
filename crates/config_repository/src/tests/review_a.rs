//! Review A of stage 5 (step 10): ways an agent's rollback writes over what a person did that the repository of step 6
//! did not try. A test marked `#[ignore = "review A: …"]` fails now and passes after the fix the report
//! `docs/plans/stage-5/review-a.md` proposes.

use super::{
    codes,
    support::{World, agent, git},
};
use crate::{Kind, Layout, Repository, Scope};

/// AG-4 (review A): what a person saves in WebCyclone is theirs, also in a second process of WebCyclone with the same
/// directory of settings — a project opened from the command line while one runs is a process of its own. The saves
/// a process hears are kept in its memory: the agent of the first process commits the person's save of the second as
/// its own, and its rollback takes it away.
#[test]
#[ignore = "review A: a save of the person in another process of WebCyclone is committed as the agent's"]
fn ag4_review_a_a_save_of_the_person_in_another_process_is_theirs() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    // The second process, where the person works, on the same directories.
    let other = Repository::new(git(), Layout::separate(&world.settings, &world.data));
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the person\n");
    other.saved_by_person(&world.path(main));
    let committed =
        world
            .repo
            .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()));
    match committed {
        Err(error) => assert_eq!(error.code, codes::NOTHING, "{error}"),
        Ok(applied) => panic!(
            "the agent of one process committed the save of the person in the other as its own: {:?}",
            applied.paths
        ),
    }
    assert_eq!(world.kinds()[0], Kind::Found);
}

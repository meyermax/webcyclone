//! What a person did stays theirs (AG-4, AG-5, AG-6): the saves of the editor of WebCyclone, however it names the
//! file; "Undo" of what agents did after a mark; "Redo" of what a person rolled back; a method that writes beyond
//! what it declared.

use std::{fs, os::unix::fs::symlink};

use super::{
    codes,
    support::{World, agent, copy_example},
};
use crate::{Actor, Kind, Scope, Target, write_file};

/// AG-4: the editor names a file of the settings through a link to their directory (a project opened by another
/// path): it is the person's save all the same.
#[test]
fn ag4_a_save_named_through_a_link_to_the_settings_is_the_persons() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    let link = world.base().join("link-to-settings");
    symlink(&world.settings, &link).unwrap();
    world.write(main, "// the person\n");
    world.repo.saved_by_person(&link.join(main));
    let error = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap_err();
    assert_eq!(error.code, codes::NOTHING, "{error}");
    assert!(error.message.contains(main), "{error}");
    assert_eq!(world.kinds()[0], Kind::Found);
}

/// AG-4: a save outside of the directory of the settings, or of a file that is not configuration, changes nothing:
/// the agent's own edits are its commit.
#[test]
fn ag4_a_save_outside_of_the_configuration_is_left_alone() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the agent\n");
    world
        .repo
        .saved_by_person(&world.base().join("project/src/main.ts"));
    world
        .repo
        .saved_by_person(&world.path("plugins/acme.mine/.main.ts.swp"));
    world
        .repo
        .saved_by_person(&world.path("plugin-permissions.toml"));
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, [main]);
    assert!(applied.saved_by_person.is_empty());
}

/// AG-4: a save counts until the next operation commits it as found; after that the agent's next edit of the file
/// is the agent's again.
#[test]
fn ag4_a_save_of_a_person_counts_until_the_next_operation() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the person\n");
    world.saved(main);
    world.set("a", "1").unwrap();
    assert_eq!(&world.kinds()[..2], [Kind::Agent, Kind::Found]);
    assert!(world.paths_of("HEAD~1").contains(&main.to_owned()));
    world.write(main, "// the person\n// the agent\n");
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, [main]);
    assert!(applied.saved_by_person.is_empty());
}

/// AG-4, AG-6: the agent's commit names what of its scope a person saved meanwhile, beside its own files.
#[test]
fn ag4_ag6_the_commit_names_the_files_of_the_scope_a_person_saved() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    let readme = "plugins/acme.mine/README.md";
    world.write(main, "// the agent\n");
    world.write(readme, "# the person\n");
    world.saved(readme);
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, [main]);
    assert_eq!(applied.saved_by_person, [readme]);
    assert_eq!(applied.found_paths, [readme]);
    // The rollback of the agent's commit leaves the person's file.
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read(readme), "# the person\n");
}

/// AG-4: an agent changed something after the mark and rolled it back itself: "Undo" since the mark has nothing
/// to do, and writes nothing.
#[test]
fn ag4_a_change_and_its_rollback_after_a_mark_cancel_each_other() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    let mark = world.changes()[0].id.clone();
    let changed = world.set("a", "2").unwrap().commit.unwrap();
    world
        .repo
        .rollback(&agent(), &Target::Change(changed))
        .unwrap();
    let error = world
        .repo
        .rollback(&Actor::Person, &Target::Since(mark))
        .unwrap_err();
    assert_eq!(error.code, codes::NOTHING_TO_ROLL_BACK, "{error}");
    assert_eq!(world.read("settings.toml"), "a = 1\n");
}

/// AG-4: after the mark an agent rolled back a change made before it: "Undo" since the mark brings that change
/// back, and rolls back what the agent did after the mark.
#[test]
fn ag4_undo_since_a_mark_brings_back_what_an_agent_rolled_back_after_it() {
    let world = World::new();
    world.write("settings.toml", "a = 1\nb = 1\n");
    world.repo.ensure().unwrap();
    let before = world.set("b", "2").unwrap().commit.unwrap();
    let mark = world.changes()[0].id.clone();
    world
        .repo
        .rollback(&agent(), &Target::Change(before))
        .unwrap();
    world.set("a", "2").unwrap();
    assert_eq!(world.read("settings.toml"), "a = 2\nb = 1\n");
    let applied = world
        .repo
        .rollback(&Actor::Person, &Target::Since(mark))
        .unwrap();
    assert_eq!(applied.rolled_back.len(), 2, "{applied:?}");
    assert_eq!(world.read("settings.toml"), "a = 1\nb = 2\n");
}

/// AG-4, AG-5: "Redo" of a person: their rollback rolled back by its id brings the change back; once more is
/// refused, and an agent cannot redo it.
#[test]
fn ag4_ag5_a_person_rolls_back_their_rollback() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    world.set("a", "2").unwrap();
    let rollback = world
        .repo
        .rollback(&Actor::Person, &Target::Last)
        .unwrap()
        .commit
        .unwrap();
    assert_eq!(world.read("settings.toml"), "a = 1\n");
    let error = world
        .repo
        .rollback(&agent(), &Target::Changes(vec![rollback.clone()]))
        .unwrap_err();
    assert_eq!(error.code, codes::NOT_ROLLABLE, "{error}");
    world
        .repo
        .rollback(&Actor::Person, &Target::Changes(vec![rollback.clone()]))
        .unwrap();
    assert_eq!(world.read("settings.toml"), "a = 2\n");
    let error = world
        .repo
        .rollback(&Actor::Person, &Target::Changes(vec![rollback]))
        .unwrap_err();
    assert_eq!(error.code, codes::ALREADY_ROLLED_BACK, "{error}");
}

/// AG-4, AG-5: a method that writes a file it did not declare is refused and nothing of it is the agent's commit;
/// the file is found by the next operation. The folder of a plugin is declared with or without its slash.
#[test]
fn ag4_ag5_a_method_that_writes_beyond_what_it_declared_is_refused() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let error = world
        .repo
        .change(
            &agent(),
            "settings.set",
            "x",
            &["settings.toml".to_owned()],
            |root| {
                Ok(vec![
                    write_file(root, "settings.toml", b"a = 1\n")?,
                    write_file(root, "keymap.toml", b"\"cmd-1\" = \"x\"\n")?,
                ])
            },
        )
        .unwrap_err();
    assert_eq!(error.code, codes::NOT_CONFIGURATION, "{error}");
    assert!(error.message.contains("did not declare"), "{error}");
    assert_eq!(world.kinds(), [Kind::Initial]);
    world.set("b", "1").unwrap();
    assert_eq!(&world.kinds()[..2], [Kind::Agent, Kind::Found]);

    copy_example(&world, "acme.hello");
    let applied = world
        .repo
        .change(
            &agent(),
            "plugins.freeze",
            "freeze",
            &["plugins/acme.hello/".to_owned()],
            |root| {
                Ok(vec![write_file(
                    root,
                    "plugins/acme.hello/frozen/frozen.toml",
                    b"format = 1\n",
                )?])
            },
        )
        .unwrap();
    assert_eq!(applied.paths, ["plugins/acme.hello/frozen/frozen.toml"]);
    assert!(fs::metadata(world.path("plugins/acme.hello/frozen")).is_ok());
}

/// AG-4: WebCyclone froze a plugin for the person (the window Plugins) while the agent edited it: the folder
/// `frozen/` is the person's, the agent's commit takes its own file only.
#[test]
fn ag4_a_folder_written_for_a_person_is_theirs() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    world.write("plugins/acme.mine/frozen/frozen.toml", "format = 1\n");
    world.write("plugins/acme.mine/frozen/src/main.ts", "// frozen\n");
    world
        .repo
        .saved_by_person(&world.path("plugins/acme.mine/frozen"));
    world.write("plugins/acme.mine/README.md", "# the agent\n");
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, ["plugins/acme.mine/README.md"]);
    assert_eq!(
        applied.saved_by_person,
        [
            "plugins/acme.mine/frozen/frozen.toml",
            "plugins/acme.mine/frozen/src/main.ts"
        ]
    );
}

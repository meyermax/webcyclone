//! Question 4: whose edits a commit holds. A change of an agent is only what the agent made; everything else found
//! on the disk is a commit of its own before it, and no rollback of an agent takes it along.

use std::{fs, io::Write as _, sync::mpsc, thread, time::Duration};

use super::{
    codes,
    support::{World, agent, copy_example},
};
use crate::{Kind, Scope, Target, repository::write_file};

/// AG-4: a call of an action method is one commit of the agent with exactly what the method wrote.
#[test]
fn ag4_a_change_of_a_method_is_one_commit_of_the_agent() {
    let world = World::new();
    world.write("settings.toml", "ui.theme = \"dark\"\n");
    let applied = world.set("editor.fontSize", "14").unwrap();
    assert_eq!(world.kinds(), [Kind::Agent, Kind::Initial]);
    assert_eq!(applied.paths, ["settings.toml"]);
    assert_eq!(
        applied.found, None,
        "the first commit took the file as it was"
    );
    let commit = applied.commit.unwrap();
    assert_eq!(world.paths_of(&commit), ["settings.toml"]);
    assert_eq!(
        world.show(&commit, "settings.toml"),
        "ui.theme = \"dark\"\neditor.fontSize = 14\n"
    );
    let change = &world.changes()[0];
    let marks = change.marks.as_ref().unwrap();
    assert_eq!(marks.method.as_deref(), Some("settings.set"));
    assert_eq!(marks.by, agent());
    assert_eq!(world.dirty(), "", "the disk is the commit");
}

/// AG-4: a person saved `keymap.toml`, then the agent set a setting: two commits, the person's first.
#[test]
fn ag4_edits_found_before_a_change_are_a_commit_of_their_own() {
    let world = World::new();
    world.repo.ensure().unwrap();
    world.write("keymap.toml", "\"cmd-k\" = \"app.find-action\"\n");
    let applied = world.set("editor.fontSize", "14").unwrap();
    assert_eq!(world.kinds(), [Kind::Agent, Kind::Found, Kind::Initial]);
    assert_eq!(applied.found_paths, ["keymap.toml"]);
    assert_eq!(
        world.paths_of(applied.found.as_deref().unwrap()),
        ["keymap.toml"]
    );
    assert_eq!(
        world.paths_of(applied.commit.as_deref().unwrap()),
        ["settings.toml"]
    );

    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read("keymap.toml"),
        "\"cmd-k\" = \"app.find-action\"\n",
        "the person's edit stays"
    );
    assert!(
        !world.exists("settings.toml"),
        "the agent's file is gone: it was not there before"
    );
}

/// AG-4: `changes.commit` of a plugin takes the files of that plugin; a key binding a person saved meanwhile is
/// found and committed before it.
#[test]
fn ag4_changes_commit_takes_the_plugin_of_the_agent_and_nothing_else() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    // The agent edits its plugin with its own tools; a person edits the key bindings.
    let main = "plugins/acme.mine/src/main.ts";
    let text = world.read(main) + "// the agent greets shorter\n";
    world.write(main, &text);
    world.write("plugins/acme.mine/src/extra.ts", "export const x = 1;\n");
    world.write("keymap.toml", "\"cmd-j\" = \"acme.mine.hello\"\n");

    let applied = world
        .repo
        .commit_agent(
            &agent(),
            "Greet shorter",
            "The greeting says Hi.",
            &Scope::Plugin("acme.mine".into()),
        )
        .unwrap();
    assert_eq!(
        applied.paths,
        [main.replace("main", "extra"), main.to_owned()]
    );
    assert_eq!(applied.found_paths, ["keymap.toml"]);
    assert_eq!(
        world.kinds(),
        [Kind::Agent, Kind::Found, Kind::Agent, Kind::Initial]
    );
    let marks = world.changes()[0].marks.clone().unwrap();
    assert_eq!(marks.method.as_deref(), Some("changes.commit"));

    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read("keymap.toml"),
        "\"cmd-j\" = \"acme.mine.hello\"\n"
    );
    assert!(
        !world.read(main).contains("shorter"),
        "the agent's edit is gone"
    );
    assert!(!world.exists("plugins/acme.mine/src/extra.ts"));
}

/// AG-4: an edit a person has not saved is not on the disk: no commit holds it, and a rollback of the agent leaves
/// the file the person edits alone when the change of the agent was elsewhere. When it is saved, the next commit
/// finds it.
#[test]
fn ag4_an_unsaved_edit_of_a_person_is_in_no_commit_until_it_is_saved() {
    let world = World::new();
    world.write("keymap.toml", "\"cmd-1\" = \"a\"\n");
    world.set("editor.fontSize", "14").unwrap();
    // The person types in the editor of WebCyclone: the text is in memory only.
    let unsaved = "\"cmd-1\" = \"a\"\n\"cmd-2\" = \"b\"\n";
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read("keymap.toml"), "\"cmd-1\" = \"a\"\n");
    assert_eq!(world.kinds(), [Kind::Rollback, Kind::Agent, Kind::Initial]);
    // Saved now.
    world.write("keymap.toml", unsaved);
    let applied = world.set("editor.tabSize", "4").unwrap();
    assert_eq!(applied.found_paths, ["keymap.toml"]);
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read("keymap.toml"), unsaved);
}

/// AG-4: a file a person's editor is writing while the agent changes something else: the half that is on the disk
/// is found, the rest is found by the next commit; no change of the agent holds a byte of it.
#[test]
fn ag4_a_file_half_written_by_a_person_is_found_not_taken_by_the_agent() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let file = world.path("keymap.toml");
    let (half, written) = mpsc::channel();
    let (go_on, wait) = mpsc::channel::<()>();
    let writer = thread::spawn(move || {
        let mut out = fs::File::create(&file).unwrap();
        out.write_all(b"\"cmd-1\" = \"first\"\n").unwrap();
        out.flush().unwrap();
        half.send(()).unwrap();
        wait.recv().unwrap();
        out.write_all(b"\"cmd-2\" = \"second\"\n").unwrap();
    });
    written.recv().unwrap();
    let applied = world.set("editor.fontSize", "14").unwrap();
    go_on.send(()).unwrap();
    writer.join().unwrap();
    assert_eq!(applied.found_paths, ["keymap.toml"]);
    assert_eq!(
        world.show(applied.found.as_deref().unwrap(), "keymap.toml"),
        "\"cmd-1\" = \"first\"\n"
    );
    assert_eq!(
        world.paths_of(applied.commit.as_deref().unwrap()),
        ["settings.toml"]
    );

    world.repo.rollback(&agent(), &Target::Last).unwrap();
    let whole = "\"cmd-1\" = \"first\"\n\"cmd-2\" = \"second\"\n";
    assert_eq!(
        world.read("keymap.toml"),
        whole,
        "the rest of the save stays"
    );
    let found = world.changes()[1].clone();
    assert_eq!(
        found.marks.unwrap().kind,
        Kind::Found,
        "the rollback found the rest first"
    );
    assert_eq!(world.show(&found.id, "keymap.toml"), whole);
}

/// AG-4: a person and the agent change one file, the person first: the person's line is found, the agent's
/// commit holds only its own line, and its rollback leaves the person's.
#[test]
fn ag4_the_agent_after_a_person_in_one_file_rolls_back_only_its_line() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    world.repo.ensure().unwrap();
    world.write("settings.toml", "a = 1\nperson = true\n");
    let applied = world.set("agent", "true").unwrap();
    assert_eq!(applied.found_paths, ["settings.toml"]);
    let commit = applied.commit.unwrap();
    let diff = world.git(&[
        "diff",
        &format!("{commit}^"),
        &commit,
        "--",
        "settings.toml",
    ]);
    assert!(
        diff.contains("+agent = true") && !diff.contains("+person"),
        "{diff}"
    );
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(world.read("settings.toml"), "a = 1\nperson = true\n");
}

/// AG-4: the same key: the person's value is found, the agent's replaces it, the rollback brings the person's back.
#[test]
fn ag4_the_agent_after_a_person_on_one_key_brings_the_persons_value_back() {
    let world = World::new();
    world.write("settings.toml", "editor.fontSize = 12\n");
    world.repo.ensure().unwrap();
    world.write("settings.toml", "editor.fontSize = 13\n");
    world.set("editor.fontSize", "20").unwrap();
    assert_eq!(world.read("settings.toml"), "editor.fontSize = 20\n");
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read("settings.toml"),
        "editor.fontSize = 13\n",
        "the person's value, not the first"
    );
}

/// AG-4: the agent edits a file of its plugin with its own tools and a person saves the same file in the editor
/// of WebCyclone before `changes.commit`: the file is the person's too, so it is found, and the agent is told.
#[test]
fn ag4_ag6_a_file_of_the_scope_a_person_saved_is_found_and_the_agent_is_told() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the agent\n// the person\n");
    world.saved(main);
    let refusal = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap_err();
    assert_eq!(refusal.code, super::codes::NOTHING, "{refusal}");
    assert!(refusal.message.contains(main), "{refusal}");
    assert_eq!(world.kinds(), [Kind::Found, Kind::Agent, Kind::Initial]);
    // The creation of the plugin cannot be rolled back now: its file holds the person's edit.
    let refusal = world.repo.rollback(&agent(), &Target::Last).unwrap_err();
    assert_eq!(refusal.code, super::codes::CONFLICT, "{refusal}");
    assert!(
        refusal.place.contains(main) && refusal.message.contains("edits found"),
        "{refusal}"
    );
    assert_eq!(world.read(main), "// the agent\n// the person\n");
}

/// AG-4, what the rule cannot see: a person edits a file of the scope in another editor and the agent commits
/// the scope: one file, one commit of the agent. The person's line is in the history, but the rollback takes it.
#[test]
fn ag4_a_person_editing_the_same_file_of_the_scope_outside_of_webcyclone_is_not_seen() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the agent\n// the person in vim\n");
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, [main]);
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(
        !world.read(main).contains("vim"),
        "taken along: the known limit of the rule"
    );
    let commit = applied.commit.unwrap();
    assert!(
        world.show(&commit, main).contains("vim"),
        "but kept in the history"
    );
}

/// AG-4 (review B of stage 5, finding A2, docs/decisions/0104; before: the edit was found, which no agent rolls back):
/// the agent edited the plugin it made and has not called `changes.commit`. The edit is the agent's, not found: the
/// next change leaves it on the disk as it is, uncommitted; the rollback of that change leaves it too; the rollback of
/// a change of the plugin takes it along, committed as the agent's change first; `since` the start, nothing of the
/// agent is left.
#[test]
fn ag4_an_edit_an_agent_did_not_commit_in_its_plugin_stays_its_own_and_rolls_back_with_the_plugin()
{
    let world = World::new();
    let made = world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// left behind\n");
    let applied = world.set("editor.fontSize", "14").unwrap();
    assert_eq!(applied.found, None, "not found: {applied:?}");
    assert_eq!(world.dirty(), format!(" M {main}\n"), "left as it is");
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(
        world.read(main),
        "// left behind\n",
        "not a part of that change"
    );
    let rolled = world
        .repo
        .rollback(&agent(), &Target::Change(made.commit.unwrap()))
        .unwrap();
    assert_eq!(rolled.rolled_back.len(), 2, "its edit with it: {rolled:?}");
    assert!(
        !world.exists(main),
        "the plugin is gone with the agent's edit"
    );
    let edits = &world.changes()[1];
    let marks = edits
        .marks
        .as_ref()
        .map(|marks| (marks.kind, marks.by.clone()));
    assert_eq!(
        marks,
        Some((Kind::Agent, agent())),
        "committed as the agent's: {edits:?}"
    );
    let rollback = world
        .repo
        .rollback(&agent(), &Target::Since(made.before.clone()));
    assert!(
        rollback.is_err(),
        "nothing of the agent is in effect: {rollback:?}"
    );
}

/// AG-4: the data of the application in the same directory (`WEBCYCLONE_CONFIG_DIR`) is in no commit: the answers
/// about permissions are never rolled back or brought back (AG-5).
#[test]
fn ag4_ag5_the_data_of_the_application_is_in_no_commit() {
    let world = World::new();
    for data in [
        "plugin-permissions.toml",
        "plugin-permissions.toml.lock",
        "trusted-projects.toml",
        "plugin-cache/bytecode/acme.hello/x.wcbc",
        "plugin-data/acme.hello/global.json",
        "downloads/typescript/package.json",
        "session.toml",
        ".settings.toml.1-0.tmp",
        "plugins/acme.hello/.DS_Store",
        "plugins/acme.hello/.frozen-new-1/frozen.toml",
        "plugins/acme.hello/node_modules/x/index.js",
    ] {
        world.write(data, "x");
    }
    copy_example(&world, "acme.hello");
    world.set("editor.fontSize", "14").unwrap();
    let tracked = world.git(&["ls-files"]);
    assert!(
        !tracked.contains("permissions")
            && !tracked.contains("plugin-cache")
            && !tracked.contains(".DS_Store")
    );
    assert!(
        !tracked.contains("node_modules")
            && !tracked.contains(".frozen-new")
            && !tracked.contains(".tmp")
    );
    assert!(
        tracked.contains("plugins/acme.hello/plugin.toml"),
        "{tracked}"
    );
    let applied = world
        .record_found_after(|| world.write("plugin-permissions.toml", "granted = [\"secrets\"]"));
    assert_eq!(
        applied.found, None,
        "a new answer is not an edit of the configuration"
    );
}

trait AfterEdit {
    fn record_found_after(&self, edit: impl FnOnce()) -> crate::Applied;
}

impl AfterEdit for World {
    fn record_found_after(&self, edit: impl FnOnce()) -> crate::Applied {
        edit();
        thread::sleep(Duration::from_millis(5));
        self.repo.record_found().unwrap()
    }
}

/// AG-4: a write of a person that lands in the file right after the method wrote it is not in the commit of the
/// agent: the commit holds the bytes the method wrote, and the person's write is found by the next commit.
#[test]
fn ag4_the_commit_of_a_method_holds_the_bytes_it_wrote_not_a_later_write() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let applied = world
        .repo
        .change(
            &agent(),
            "settings.set",
            "a = 1",
            &["settings.toml".to_owned()],
            |root| {
                let written = write_file(root, "settings.toml", b"a = 1\n")?;
                // The person's editor, a moment later.
                fs::write(root.join("settings.toml"), "a = 1\nperson = 1\n").unwrap();
                Ok(vec![written])
            },
        )
        .unwrap();
    assert_eq!(
        world.show(applied.commit.as_deref().unwrap(), "settings.toml"),
        "a = 1\n"
    );
    assert_eq!(world.read("settings.toml"), "a = 1\nperson = 1\n");
    let found = world.repo.record_found().unwrap();
    assert_eq!(found.found_paths, ["settings.toml"]);
    assert_eq!(world.show("HEAD", "settings.toml"), "a = 1\nperson = 1\n");
}

/// AG-6, AG-4 (review A of stage 5, docs/decisions/0102): a name of a file of the configuration written another way —
/// absolute, with `./` or doubled `/` — is refused as before, and the refusal names the name to give; a name with `..`
/// or outside of the directory names none.
#[test]
fn ag6_ag4_a_refused_name_of_the_configuration_says_the_name_to_give() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let absolute = world
        .path("plugins/acme.mine/plugin.toml")
        .display()
        .to_string();
    for (given, name) in [
        (absolute.as_str(), "plugins/acme.mine/plugin.toml"),
        (
            "./plugins/acme.mine/plugin.toml",
            "plugins/acme.mine/plugin.toml",
        ),
        (
            "plugins//acme.mine/./plugin.toml",
            "plugins/acme.mine/plugin.toml",
        ),
        ("./settings.toml", "settings.toml"),
    ] {
        let refused = world
            .repo
            .commit_agent(&agent(), "x", "", &Scope::Paths(vec![given.to_owned()]))
            .unwrap_err();
        assert_eq!(refused.code, codes::NOT_CONFIGURATION, "{given}");
        assert_eq!(
            refused.fix,
            format!("name it `{name}`"),
            "{given}: {refused}"
        );
    }
    for given in [
        "plugins/../plugin-permissions.toml",
        "/etc/hosts",
        "plugin-permissions.toml",
        "./plugin-permissions.toml",
    ] {
        let refused = world
            .repo
            .commit_agent(&agent(), "x", "", &Scope::Paths(vec![given.to_owned()]))
            .unwrap_err();
        assert_eq!(refused.code, codes::NOT_CONFIGURATION, "{given}");
        assert_eq!(
            refused.fix, "change only the files of the configuration",
            "{given}: {refused}"
        );
    }
}

/// AG-4 (review B, A2): a file of the plugin an agent made that the person saved in WebCyclone is theirs: found, and
/// a rollback of the plugin does not take it along — it is refused with what the person's edit is and what the agent
/// can do, and nothing is written.
#[test]
fn ag4_a_file_the_person_saved_in_the_plugin_of_an_agent_is_found_and_no_rollback_takes_it() {
    let world = World::new();
    let made = world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the person's\n");
    world.saved(main);
    let applied = world.set("editor.fontSize", "14").unwrap();
    assert_eq!(applied.found_paths, [main]);
    let refused = world
        .repo
        .rollback(&agent(), &Target::Since(made.before.clone()))
        .unwrap_err();
    assert_eq!(refused.code, "changes.rollback-conflict", "{refused}");
    assert!(
        refused.fix.contains("not a change of an agent") && refused.fix.contains("Ask the person"),
        "{refused}"
    );
    assert_eq!(world.read(main), "// the person's\n", "nothing written");
}

/// AG-4 (review B, A2): a plugin the person made is theirs: an edit in it that nobody committed is found.
#[test]
fn ag4_an_edit_in_a_plugin_the_person_made_is_found() {
    let world = World::new();
    world.repo.ensure().unwrap();
    copy_example(&world, "acme.hello");
    world.repo.record_found().unwrap();
    let main = "plugins/acme.hello/src/main.ts";
    world.write(main, "// edited\n");
    let applied = world.set("editor.fontSize", "14").unwrap();
    assert_eq!(applied.found_paths, [main]);
}

/// AG-4, AG-6 (review B, A2): the refusal of a rollback whose lines a later change of an agent changed says how to
/// roll them back together, and doing so works.
#[test]
fn ag4_ag6_a_rollback_conflict_with_a_later_change_of_an_agent_says_how_to_roll_back_both() {
    let world = World::new();
    let made = world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the agent's second thought\n");
    let edited = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    let refused = world
        .repo
        .rollback(&agent(), &Target::Change(made.commit.clone().unwrap()))
        .unwrap_err();
    assert_eq!(refused.code, "changes.rollback-conflict", "{refused}");
    let later = &edited.commit.unwrap()[..10];
    assert!(
        refused.fix.contains("`since`") && refused.fix.contains(later),
        "{refused}"
    );
    world
        .repo
        .rollback(&agent(), &Target::Since(made.before.clone()))
        .expect("as the fix says");
    assert!(!world.exists(main));
}

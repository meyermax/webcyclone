//! Question 2: the directory. Where the repository is, what happens when the directory of the settings is a
//! repository of a person or lies inside one, what is configuration, big and binary files, names of files.

mod support;

use std::{fs, os::unix::fs::symlink, process::Command};

use support::{World, agent, copy_example};
use webcyclone_stage5_config_repo::{Kind, Layout, Scope, Target, codes};

/// Runs the `git` of the machine as a person in a directory: their own repository.
fn person_git(dir: &std::path::Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Person")
        .env("GIT_AUTHOR_EMAIL", "person@example.com")
        .env("GIT_COMMITTER_NAME", "Person")
        .env("GIT_COMMITTER_EMAIL", "person@example.com")
        .current_dir(dir)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every name below `dir`, relative, sorted.
fn names(dir: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, prefix: &str, into: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{name}/"), into);
            } else {
                into.push(name);
            }
        }
    }
    let mut all = Vec::new();
    walk(dir, "", &mut all);
    all.sort();
    all
}

/// AG-4: the repository in the data directory writes nothing into the directory of the settings but the files of
/// the configuration: no `.git`, no lock, no temporary file.
#[test]
fn ag4_the_repository_in_the_data_directory_writes_nothing_beside_the_configuration() {
    let world = World::new();
    world.set("editor.fontSize", "14").unwrap();
    world.create_plugin("acme.new", "acme.hello").unwrap();
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(names(&world.settings), ["settings.toml"]);
    assert!(world.data.join("configuration.git/HEAD").exists());
    assert!(
        !world.data.join("configuration.git/hooks").exists(),
        "no template, no sample hooks"
    );
}

/// AG-4: the directory of the settings inside a repository of a person (dotfiles): nothing is committed into
/// theirs; their repository sees the files change as it always did.
#[test]
fn ag4_the_settings_inside_a_repository_of_a_person_leave_it_theirs() {
    let world = World::new();
    world.write("settings.toml", "a = 1\n");
    let base = world.base();
    person_git(&base, &["init", "-q", "--initial-branch=main"]);
    person_git(&base, &["add", "settings/settings.toml"]);
    person_git(&base, &["commit", "-qm", "dotfiles"]);
    let head = person_git(&base, &["rev-parse", "HEAD"]);
    world.set("a", "2").unwrap();
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    world.set("b", "3").unwrap();
    assert_eq!(
        person_git(&base, &["rev-parse", "HEAD"]),
        head,
        "no commit in the person's repository"
    );
    // The data directory is in their repository here too: untracked, as `plugin-cache/` always was.
    let status = person_git(&base, &["status", "--porcelain", "--", "settings"]);
    assert_eq!(status.trim(), "M settings/settings.toml", "{status}");
    // They commit the file as they like; its content is the file.
    person_git(&base, &["commit", "-qam", "settings"]);
    assert_eq!(
        person_git(&base, &["show", "HEAD:settings/settings.toml"]),
        "a = 1\nb = 3\n"
    );
}

/// AG-4: with `.git` inside the directory of the settings (the variant of the plan), the repository of the
/// person around it stops seeing the files: it holds a link to another repository instead of them.
#[test]
fn ag4_a_git_inside_the_settings_hides_them_from_the_repository_around() {
    let world = World::inside();
    world.write("settings.toml", "a = 1\n");
    let base = world.base();
    person_git(&base, &["init", "-q", "--initial-branch=main"]);
    world.set("a", "2").unwrap();
    let added = Command::new("git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .current_dir(&base)
        .args(["add", "settings"])
        .output()
        .unwrap();
    let words = String::from_utf8_lossy(&added.stderr);
    assert!(words.contains("embedded git repository"), "{words}");
    let staged = person_git(&base, &["ls-files", "-s", "settings"]);
    assert!(
        staged.starts_with("160000 "),
        "a link, not the files: {staged}"
    );
}

/// AG-4, AG-6: `.git` of a person in the directory of the settings: the variant of the plan refuses and writes
/// nothing into it; the repository in the data directory works beside it and leaves it as it was.
#[test]
fn ag4_ag6_a_directory_of_settings_that_is_a_repository_of_a_person() {
    let inside = World::inside();
    inside.write("settings.toml", "a = 1\n");
    person_git(&inside.settings, &["init", "-q", "--initial-branch=main"]);
    let before = names(&inside.settings.join(".git"));
    let refusal = inside.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, codes::FOREIGN, "{refusal}");
    assert_eq!(
        names(&inside.settings.join(".git")),
        before,
        "nothing written into theirs"
    );
    assert_eq!(inside.read("settings.toml"), "a = 1\n");

    let separate = World::new();
    separate.write("settings.toml", "a = 1\n");
    person_git(&separate.settings, &["init", "-q", "--initial-branch=main"]);
    person_git(&separate.settings, &["add", "."]);
    person_git(&separate.settings, &["commit", "-qm", "mine"]);
    let head = person_git(&separate.settings, &["rev-parse", "HEAD"]);
    separate.set("a", "2").unwrap();
    separate.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(person_git(&separate.settings, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        person_git(&separate.settings, &["status", "--porcelain"]),
        ""
    );
    assert!(!separate.git(&["ls-files"]).contains(".git"));
}

/// AG-4: the directory of the settings inside a project (`WEBCYCLONE_CONFIG_DIR`): the repository of the project
/// gets no commit and no change of its index.
#[test]
fn ag4_settings_inside_a_project_leave_its_repository_alone() {
    let world = World::new();
    let base = world.base();
    fs::write(base.join("index.ts"), "export {};\n").unwrap();
    person_git(&base, &["init", "-q", "--initial-branch=main"]);
    person_git(&base, &["add", "index.ts"]);
    person_git(&base, &["commit", "-qm", "project"]);
    let index = fs::read(base.join(".git/index")).unwrap();
    world.set("a", "1").unwrap();
    world.create_plugin("acme.new", "acme.hello").unwrap();
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert_eq!(fs::read(base.join(".git/index")).unwrap(), index);
    assert_eq!(person_git(&base, &["log", "--format=%s"]).trim(), "project");
}

/// AG-4, AG-6: `settings.toml` as a symbolic link to a file of dotfiles elsewhere: a change there is not in the
/// repository and could not be rolled back, so it is refused; so is a folder of a plugin linked from elsewhere.
#[test]
fn ag4_ag6_a_symbolic_link_out_of_the_directory_is_refused() {
    let world = World::new();
    let dotfiles = world.base().join("dotfiles");
    fs::create_dir_all(dotfiles.join("plugin")).unwrap();
    fs::write(dotfiles.join("settings.toml"), "a = 1\n").unwrap();
    symlink(dotfiles.join("settings.toml"), world.path("settings.toml")).unwrap();
    let refusal = world.set("a", "2").unwrap_err();
    assert_eq!(refusal.code, codes::OUTSIDE, "{refusal}");
    assert!(refusal.message.contains("dotfiles"), "{refusal}");
    assert_eq!(
        fs::read_to_string(dotfiles.join("settings.toml")).unwrap(),
        "a = 1\n"
    );

    fs::create_dir_all(world.path("plugins")).unwrap();
    symlink(dotfiles.join("plugin"), world.path("plugins/acme.linked")).unwrap();
    fs::write(
        dotfiles.join("plugin/plugin.toml"),
        "id = \"acme.linked\"\n",
    )
    .unwrap();
    let refusal = world
        .repo
        .commit_agent(
            &agent(),
            "Edit",
            "",
            &Scope::Plugin("acme.linked".into()),
            &[],
        )
        .unwrap_err();
    assert_eq!(refusal.code, codes::OUTSIDE, "{refusal}");
    // A link inside the directory is a link: committed as one.
    world.write("plugins/acme.in/a.ts", "x\n");
    symlink("a.ts", world.path("plugins/acme.in/b.ts")).unwrap();
    world.repo.record_found().unwrap();
    assert!(
        world
            .git(&["ls-files", "-s", "plugins/acme.in/b.ts"])
            .starts_with("120000 ")
    );
}

/// AG-4, AG-6: a folder of a plugin that is a git repository of its own (cloned by an agent): `changes.commit`
/// of it is refused with advice; found edits leave it out and commit the rest.
#[test]
fn ag4_ag6_a_folder_of_a_plugin_that_is_a_repository_of_its_own() {
    let world = World::new();
    world.repo.ensure().unwrap();
    world.write("plugins/acme.cloned/plugin.toml", "id = \"acme.cloned\"\n");
    person_git(&world.path("plugins/acme.cloned"), &["init", "-q"]);
    world.write("keymap.toml", "x = 1\n");
    let refusal = world
        .repo
        .commit_agent(
            &agent(),
            "Clone",
            "",
            &Scope::Plugin("acme.cloned".into()),
            &[],
        )
        .unwrap_err();
    assert_eq!(refusal.code, codes::NESTED, "{refusal}");
    let found = world.repo.record_found().unwrap();
    assert_eq!(found.found_paths, ["keymap.toml"]);
    assert_eq!(found.left_out, ["plugins/acme.cloned/"]);
}

/// AG-4: a `.gitignore` of a plugin hides none of its files: the module of a grammar, a whole folder.
#[test]
fn ag4_a_gitignore_of_a_plugin_hides_none_of_its_files() {
    let world = World::new();
    world.repo.ensure().unwrap();
    world.write("plugins/acme.lines/.gitignore", "*.wasm\nsrc/\n");
    world.write("plugins/acme.lines/plugin.toml", "id = \"acme.lines\"\n");
    world.write("plugins/acme.lines/grammar.wasm", "\0asm");
    world.write("plugins/acme.lines/src/main.ts", "export {};\n");
    world.write("plugins/acme.lines/src/deep/more.ts", "export {};\n");
    let applied = world
        .repo
        .commit_agent(
            &agent(),
            "Grammar",
            "",
            &Scope::Plugin("acme.lines".into()),
            &[],
        )
        .unwrap();
    assert_eq!(
        applied.paths,
        [
            "plugins/acme.lines/grammar.wasm",
            "plugins/acme.lines/plugin.toml",
            "plugins/acme.lines/src/deep/more.ts",
            "plugins/acme.lines/src/main.ts"
        ]
    );
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    assert!(
        !world.exists("plugins/acme.lines/grammar.wasm") && !world.exists("plugins/acme.lines/src")
    );
}

/// AG-4, REL-1: a binary module is kept byte for byte; a file over the limit is refused for an agent and left out
/// of found edits.
#[test]
fn ag4_rel1_binary_and_big_files() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let module: Vec<u8> = (0..3_000_000u32)
        .map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    fs::create_dir_all(world.path("plugins/acme.lines")).unwrap();
    fs::write(world.path("plugins/acme.lines/grammar.wasm"), &module).unwrap();
    world
        .repo
        .commit_agent(
            &agent(),
            "Module",
            "",
            &Scope::Plugin("acme.lines".into()),
            &[],
        )
        .unwrap();
    let rollback = world
        .repo
        .rollback(&agent(), &Target::Last)
        .unwrap()
        .commit
        .unwrap();
    world
        .repo
        .rollback(&agent(), &Target::Change(rollback))
        .unwrap();
    assert_eq!(
        fs::read(world.path("plugins/acme.lines/grammar.wasm")).unwrap(),
        module
    );

    let big = vec![7u8; 33 * 1024 * 1024];
    fs::write(world.path("plugins/acme.lines/big.bin"), &big).unwrap();
    let refusal = world
        .repo
        .commit_agent(
            &agent(),
            "Big",
            "",
            &Scope::Plugin("acme.lines".into()),
            &[],
        )
        .unwrap_err();
    assert_eq!(refusal.code, codes::TOO_BIG, "{refusal}");
    let found = world.repo.record_found().unwrap();
    assert_eq!(found.left_out, ["plugins/acme.lines/big.bin"]);
}

/// AG-4: names an agent chooses are names: a new line, Cyrillic, spaces, a dash first, the signs of pathspecs.
#[test]
fn ag4_any_name_of_a_file_is_a_name() {
    let world = World::new();
    world.repo.ensure().unwrap();
    let names = [
        "plugins/acme.names/src/a\nb.ts",
        "plugins/acme.names/src/имя файла.ts",
        "plugins/acme.names/src/-rf.ts",
        "plugins/acme.names/src/*.ts",
        "plugins/acme.names/src/:(exclude)x.ts",
        "plugins/acme.names/src/[ab].ts",
    ];
    for name in names {
        world.write(name, "export {};\n");
    }
    let applied = world
        .repo
        .commit_agent(
            &agent(),
            "Names",
            "",
            &Scope::Plugin("acme.names".into()),
            &[],
        )
        .unwrap();
    assert_eq!(applied.paths.len(), names.len(), "{:?}", applied.paths);
    world.repo.rollback(&agent(), &Target::Last).unwrap();
    for name in names {
        assert!(!world.exists(name), "{name}");
    }
}

/// AG-4: the first commit holds what was there; an empty directory gets an empty first commit.
#[test]
fn ag4_the_first_commit_holds_what_was_there() {
    let empty = World::new();
    empty.repo.ensure().unwrap();
    assert_eq!(empty.kinds(), [Kind::Initial]);
    assert!(empty.git(&["ls-files"]).is_empty());

    let full = World::new();
    copy_example(&full, "acme.hello");
    full.write("settings.toml", "a = 1\n");
    full.repo.ensure().unwrap();
    assert_eq!(full.kinds(), [Kind::Initial]);
    assert!(
        full.git(&["ls-files"])
            .contains("plugins/acme.hello/src/main.ts")
    );
    let changes = full.changes();
    assert!(
        changes[0].marks.as_ref().unwrap().by == webcyclone_stage5_config_repo::Actor::WebCyclone
    );
    // Again: nothing new.
    full.repo.ensure().unwrap();
    assert_eq!(full.kinds(), [Kind::Initial]);
    let _ = Layout::inside(&full.settings);
}

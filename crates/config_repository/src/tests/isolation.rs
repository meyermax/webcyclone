//! Question 1: nothing of the machine of the person decides a commit or runs. Each protection is checked with a
//! harmful setting in a temporary home or in the configuration of the repository, and each test runs the same
//! case once more without its protection (the seam `Git::skipping`) to show that it sees the harm.

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

use super::support::{World, agent, git};
use crate::{Git, Layout, Repository, Scope, Target};

/// The scripts a harmful configuration names; each leaves `ran-<name>` in the home when it runs.
fn harmful_home(base: &Path) -> PathBuf {
    let home = base.join("home");
    fs::create_dir_all(home.join("hooks")).unwrap();
    let script = |path: &Path, name: &str, tail: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(
                "#!/bin/sh\necho \"$0 $*\" >> \"{}/ran-{name}\"\n{tail}\n",
                home.display()
            ),
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    for hook in [
        "pre-commit",
        "commit-msg",
        "prepare-commit-msg",
        "post-commit",
        "post-index-change",
        "reference-transaction",
        "post-checkout",
        "post-rewrite",
    ] {
        let tail = if hook == "pre-commit" {
            "exit 1"
        } else {
            "exit 0"
        };
        script(&home.join("hooks").join(hook), hook, tail);
        script(
            &home.join("templates/hooks").join(hook),
            &format!("template-{hook}"),
            tail,
        );
    }
    script(&home.join("fsmonitor.sh"), "fsmonitor", "exit 1");
    script(&home.join("gpg.sh"), "gpg", "exit 1");
    script(&home.join("filter.sh"), "filter", "cat");
    script(&home.join("editor.sh"), "editor", "exit 0");
    script(&home.join("pager.sh"), "pager", "cat");
    fs::create_dir_all(home.join("templates/info")).unwrap();
    fs::write(home.join("templates/info/exclude"), "*\n").unwrap();
    fs::write(home.join("ignore"), "*\n").unwrap();
    fs::write(home.join("attributes"), "* text eol=crlf\n").unwrap();
    let h = home.display();
    let config = format!(
        "[user]\n\tname = Owner Person\n\temail = owner@example.com\n\
         [core]\n\thooksPath = {h}/hooks\n\tfsmonitor = {h}/fsmonitor.sh\n\tautocrlf = true\n\
         \texcludesFile = {h}/ignore\n\tattributesFile = {h}/attributes\n\teditor = {h}/editor.sh\n\tpager = {h}/pager.sh\n\
         [commit]\n\tgpgSign = true\n\tcleanup = strip\n[gpg]\n\tprogram = {h}/gpg.sh\n\
         [init]\n\ttemplateDir = {h}/templates\n\tdefaultBranch = owner-branch\n\
         [gc]\n\tauto = 1\n[maintenance]\n\tauto = true\n[status]\n\tshowUntrackedFiles = no\n\
         [i18n]\n\tcommitEncoding = ISO-8859-1\n"
    );
    fs::write(home.join(".gitconfig"), &config).unwrap();
    fs::create_dir_all(home.join(".config/git")).unwrap();
    fs::write(home.join(".config/git/config"), &config).unwrap();
    fs::write(home.join(".config/git/ignore"), "*\n").unwrap();
    fs::write(home.join(".config/git/attributes"), "* text eol=crlf\n").unwrap();
    fs::write(home.join("system.gitconfig"), &config).unwrap();
    home
}

fn ran(home: &Path) -> Vec<String> {
    let mut ran: Vec<String> = fs::read_dir(home)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("ran-"))
        .collect();
    ran.sort();
    ran
}

/// The operations of an agent every case runs: a method, `changes.commit` of a new plugin, a rollback of a setting, a
/// rollback of a file of the plugin — git writes it; the settings are written whole by WebCyclone (docs/decisions/0102)
/// —, the list.
fn operate(world: &World) -> Result<(), String> {
    world
        .set("editor.fontSize", "14")
        .map_err(|r| r.to_string())?;
    world.write("plugins/acme.new/plugin.toml", "id = \"acme.new\"\n");
    world.write("plugins/acme.new/src/main.ts", "export default {};\n");
    world
        .repo
        .commit_agent(
            &agent(),
            "New plugin №1",
            "#123 fixed: шрифт",
            &Scope::Plugin("acme.new".into()),
        )
        .map_err(|r| r.to_string())?;
    world
        .set("editor.tabSize", "4")
        .map_err(|r| r.to_string())?;
    world
        .repo
        .rollback(&agent(), &Target::Last)
        .map_err(|r| r.to_string())?;
    world.write(
        "plugins/acme.new/src/main.ts",
        "export default { edited: true };\n",
    );
    world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.new".into()))
        .map_err(|r| r.to_string())?;
    world
        .repo
        .rollback(&agent(), &Target::Last)
        .map_err(|r| r.to_string())?;
    world.repo.changes(100).map_err(|r| r.to_string())?;
    Ok(())
}

/// What a harmless run leaves: commits of WebCyclone in UTC, the files as written, every file committed.
fn harmless(world: &World, home: &Path) -> Result<(), String> {
    let ran = ran(home);
    if !ran.is_empty() {
        return Err(format!("programs ran: {ran:?}"));
    }
    let authors = world.git(&[
        "log",
        "--format=%an <%ae> %ad|%cn <%ce> %cd|%e",
        "--date=raw",
    ]);
    for line in authors.lines() {
        if !line.starts_with("WebCyclone <webcyclone@webcyclone.invalid>")
            || !line.contains("+0000|WebCyclone")
        {
            return Err(format!("a commit of somebody else: {line}"));
        }
        if !line.ends_with('|') {
            return Err(format!("an encoding: {line}"));
        }
    }
    for file in ["settings.toml", "plugins/acme.new/src/main.ts"] {
        let bytes = fs::read(world.path(file)).map_err(|e| e.to_string())?;
        if bytes.contains(&b'\r') {
            return Err(format!("CR in {file}"));
        }
    }
    let tracked = world.git(&["ls-files"]);
    if !tracked.contains("plugins/acme.new/src/main.ts") {
        return Err(format!("not committed: {tracked}"));
    }
    let message = world.git(&["log", "--format=%B", "--grep=New plugin"]);
    if !message.contains("#123 fixed: шрифт") || !message.contains("New plugin №1") {
        return Err(format!("the message changed: {message}"));
    }
    let branch = fs::read_to_string(world.repo.layout().git_dir.join("HEAD")).unwrap_or_default();
    if branch.trim() != "ref: refs/heads/main" {
        return Err(format!("another branch: {branch}"));
    }
    Ok(())
}

/// One case of the configuration of the repository: harmless with the protections, harmful without `skipped`.
fn case(skipped: &[&str], setup: impl Fn(&World, &Path)) {
    let protected = World::new();
    let home = harmful_home(&protected.base());
    protected.repo.ensure().unwrap();
    setup(&protected, &home);
    let result = operate(&protected).and_then(|()| harmless(&protected, &home));
    assert_eq!(result, Ok(()), "with the protections");

    let open = World::with(Layout::separate, git().skipping(skipped));
    let home = harmful_home(&open.base());
    // The repository is made as the product makes it; the harm comes after.
    Repository::new(git(), open.repo.layout().clone())
        .ensure()
        .unwrap();
    setup(&open, &home);
    let result = operate(&open).and_then(|()| harmless(&open, &home));
    assert!(result.is_err(), "without {skipped:?} the harm must show");
    eprintln!("without {skipped:?}: {}", result.unwrap_err());
}

/// Appends to the configuration of the repository, as a person editing `config` by hand would.
fn configure(world: &World, text: &str) {
    let file = world.repo.layout().git_dir.join("config");
    let mut config = fs::read_to_string(&file).unwrap();
    config.push_str(text);
    fs::write(file, config).unwrap();
}

/// SEC-2: hooks of the configuration of the repository, and an `include` that names them, do not run.
#[test]
fn sec2_hooks_of_the_repository_do_not_run() {
    case(&["core.hooksPath", "--no-verify"], |world, home| {
        configure(
            world,
            &format!("[core]\n\thooksPath = {}/hooks\n", home.display()),
        );
    });
}

/// SEC-2: hooks in the hooks folder of the directory of git do not run.
#[test]
fn sec2_hooks_in_the_directory_of_git_do_not_run() {
    case(&["core.hooksPath", "--no-verify"], |world, home| {
        let hooks = world.repo.layout().git_dir.join("hooks");
        fs::create_dir_all(&hooks).unwrap();
        for entry in fs::read_dir(home.join("hooks")).unwrap().flatten() {
            fs::copy(entry.path(), hooks.join(entry.file_name())).unwrap();
        }
    });
}

/// SEC-2: an `include` of the configuration of the repository brings no hooks.
#[test]
fn sec2_an_include_of_the_configuration_brings_no_hooks() {
    case(&["core.hooksPath", "--no-verify"], |world, home| {
        let more = home.join("more.gitconfig");
        fs::write(
            &more,
            format!("[core]\n\thooksPath = {}/hooks\n", home.display()),
        )
        .unwrap();
        configure(world, &format!("[include]\n\tpath = {}\n", more.display()));
    });
}

/// SEC-2: the monitor of the file system the configuration names does not run.
#[test]
fn sec2_the_monitor_of_the_file_system_does_not_run() {
    case(&["core.fsmonitor"], |world, home| {
        configure(
            world,
            &format!("[core]\n\tfsmonitor = {}/fsmonitor.sh\n", home.display()),
        );
    });
}

/// SEC-2, AG-4: no commit is signed: no program of signing runs, no key is asked for.
#[test]
fn sec2_ag4_no_commit_is_signed() {
    case(&["commit.gpgSign", "--no-gpg-sign"], |world, home| {
        configure(
            world,
            &format!(
                "[commit]\n\tgpgSign = true\n[gpg]\n\tprogram = {}/gpg.sh\n",
                home.display()
            ),
        );
    });
}

/// AG-4: `core.autocrlf` changes no byte of a file a rollback writes.
#[test]
fn ag4_autocrlf_changes_no_byte() {
    case(&["core.autocrlf"], |world, _| {
        configure(world, "[core]\n\tautocrlf = true\n");
    });
}

/// AG-4, SEC-2: a `.gitattributes` in the directory of the settings changes no byte and runs no filter.
#[test]
fn ag4_sec2_attributes_of_the_working_tree_change_nothing() {
    case(&["--attr-source"], |world, home| {
        world.write(
            ".gitattributes",
            "* text eol=crlf\n*.toml filter=evil\n*.ts filter=evil\n",
        );
        world.write("plugins/.gitattributes", "* filter=evil\n");
        configure(
            world,
            &format!(
                "[filter \"evil\"]\n\tclean = {h}/filter.sh\n\tsmudge = {h}/filter.sh\n",
                h = home.display()
            ),
        );
    });
}

/// AG-4: the attributes file of the configuration changes no byte.
#[test]
fn ag4_the_attributes_file_changes_no_byte() {
    case(&["core.attributesFile"], |world, home| {
        configure(
            world,
            &format!("[core]\n\tattributesFile = {}/attributes\n", home.display()),
        );
    });
}

/// AG-4: a sparse checkout set up in the repository leaves no file of a rollback unwritten.
#[test]
fn ag4_a_sparse_checkout_hides_no_file() {
    case(
        &["core.sparseCheckout", "core.sparseCheckoutCone"],
        |world, _| {
            let info = world.repo.layout().git_dir.join("info");
            fs::write(info.join("sparse-checkout"), "/keymap.toml\n").unwrap();
            configure(
                world,
                "[core]\n\tsparseCheckout = true\n\tsparseCheckoutCone = false\n",
            );
        },
    );
}

/// AG-4: the message is kept as written, `#123` too.
#[test]
fn ag4_the_cleanup_of_the_configuration_keeps_the_message() {
    case(&["commit.cleanup"], |world, _| {
        configure(world, "[commit]\n\tcleanup = strip\n");
    });
}

/// AG-4: an encoding of the configuration does not change the words of the messages.
#[test]
fn ag4_an_encoding_of_the_configuration_changes_no_word() {
    case(&["i18n.commitEncoding"], |world, _| {
        configure(world, "[i18n]\n\tcommitEncoding = ISO-8859-1\n");
    });
}

/// AG-4: the name in the configuration of the repository is not the author.
#[test]
fn ag4_the_name_of_the_configuration_is_not_the_author() {
    case(
        &[
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL",
        ],
        |world, _| {
            configure(
                world,
                "[user]\n\tname = Owner Person\n\temail = owner@example.com\n",
            );
        },
    );
}

/// AG-4: `core.worktree` of the configuration does not move the files of a rollback elsewhere.
#[test]
fn ag4_the_worktree_of_the_configuration_does_not_move_the_files() {
    case(&["--work-tree"], |world, home| {
        let elsewhere = home.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        configure(
            world,
            &format!("[core]\n\tworktree = {}\n", elsewhere.display()),
        );
    });
}

/// AG-4: ignore rules of the configuration, of `info/exclude` and of a plugin hide no file of a plugin.
#[test]
fn ag4_no_ignore_rule_hides_a_file_of_a_plugin() {
    case(&["--ignored=matching", "-f"], |world, home| {
        configure(
            world,
            &format!(
                "[core]\n\texcludesFile = {}/ignore\n[status]\n\tshowUntrackedFiles = no\n",
                home.display()
            ),
        );
        fs::write(world.repo.layout().git_dir.join("info/exclude"), "*\n").unwrap();
        world.write("plugins/acme.new/.gitignore", "*\n");
    });
}

/// REL-1, AR-4: no collection of garbage starts in the background after a commit.
#[test]
fn rel1_ar4_no_collection_of_garbage_starts_after_a_commit() {
    let packs = |world: &World| -> usize {
        // A detached maintenance ends a moment after the commit that started it.
        thread::sleep(Duration::from_millis(1500));
        let objects = world.repo.layout().git_dir.join("objects");
        let packs = fs::read_dir(objects.join("pack"))
            .map(|dir| dir.count())
            .unwrap_or(0);
        let graphs = ["info/commit-graph", "info/commit-graphs"]
            .iter()
            .filter(|graph| objects.join(graph).exists())
            .count();
        packs + graphs
    };
    let config = "[gc]\n\tauto = 1\n\tautoPackLimit = 1\n[maintenance]\n\tauto = true\n\
                  [maintenance \"commit-graph\"]\n\tenabled = true\n\tauto = 1\n\
                  [maintenance \"loose-objects\"]\n\tenabled = true\n\tauto = 1\n";
    let protected = World::new();
    protected.repo.ensure().unwrap();
    configure(&protected, config);
    operate(&protected).unwrap();
    assert_eq!(
        packs(&protected),
        0,
        "no pack and no graph of commits: no maintenance ran"
    );

    let open = World::with(
        Layout::separate,
        git().skipping(&["gc.auto", "maintenance.auto"]),
    );
    open.repo.ensure().unwrap();
    configure(&open, config);
    operate(&open).unwrap();
    assert!(
        packs(&open) > 0,
        "without the protections the maintenance writes the objects"
    );
}

/// SEC-2, AG-4: the environment of the application — a hook it was started from, the shell of the person, their
/// home with their configuration of git, their templates, a trace — reaches no run of `git`. The case runs in a
/// child process with that environment; once more with the environment inherited, to show the harm.
#[test]
fn sec2_ag4_the_environment_of_the_person_reaches_no_git() {
    let world = World::new();
    let home = harmful_home(&world.base());
    let elsewhere = home.join("elsewhere.git");
    let child = |inherit: bool| {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::isolation::child_runs_the_operations",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("PROBE_SETTINGS", &world.settings)
            .env("PROBE_DATA", &world.data)
            .env("PROBE_INHERIT", if inherit { "1" } else { "0" })
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("GIT_CONFIG_SYSTEM", home.join("system.gitconfig"))
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env_remove("GIT_CONFIG_NOSYSTEM")
            .env("GIT_DIR", &elsewhere)
            .env("GIT_WORK_TREE", &home)
            .env("GIT_INDEX_FILE", home.join("index"))
            .env(
                "GIT_CONFIG_PARAMETERS",
                format!("'core.hookspath'='{}/hooks'", home.display()),
            )
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_0", home.join("fsmonitor.sh"))
            .env("GIT_AUTHOR_NAME", "Owner Person")
            .env("GIT_AUTHOR_EMAIL", "owner@example.com")
            .env("GIT_COMMITTER_NAME", "Owner Person")
            .env("GIT_COMMITTER_EMAIL", "owner@example.com")
            .env("GIT_TEMPLATE_DIR", home.join("templates"))
            .env("GIT_TRACE", home.join("trace.log"))
            .env("GIT_TRACE2_EVENT", home.join("trace2.json"))
            .env("EDITOR", home.join("editor.sh"))
            .env("VISUAL", home.join("editor.sh"))
            .env("PAGER", home.join("pager.sh"))
            .env("TZ", "Asia/Tashkent")
            .env("LANG", "ru_RU.UTF-8")
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned()
                + &String::from_utf8_lossy(&output.stderr),
        )
    };
    let (ok, words) = child(false);
    assert!(ok, "{words}");
    let reopened = World {
        repo: Repository::new(git(), world.repo.layout().clone()),
        ..world
    };
    assert_eq!(harmless(&reopened, &home), Ok(()));
    assert!(!elsewhere.exists(), "GIT_DIR of the environment");
    assert!(
        !home.join("trace.log").exists() && !home.join("trace2.json").exists(),
        "a trace"
    );

    let other = World::new();
    let home = harmful_home(&other.base());
    let other = World {
        repo: Repository::new(git(), other.repo.layout().clone()),
        ..other
    };
    let child_other = |inherit: bool| {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::isolation::child_runs_the_operations",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("PROBE_SETTINGS", &other.settings)
            .env("PROBE_DATA", &other.data)
            .env("PROBE_INHERIT", if inherit { "1" } else { "0" })
            .env("HOME", &home)
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env("GIT_AUTHOR_NAME", "Owner Person")
            .env("GIT_TRACE", home.join("trace.log"))
            .output()
            .unwrap()
    };
    let output = child_other(true);
    let harm = !output.status.success()
        || harmless(&other, &home).is_err()
        || home.join("trace.log").exists();
    assert!(harm, "with the environment inherited the harm must show");
}

/// Not a test by itself: the child of `sec2_ag4_the_environment_of_the_person_reaches_no_git`.
#[test]
#[ignore]
fn child_runs_the_operations() {
    let (Some(settings), Some(data)) = (
        std::env::var_os("PROBE_SETTINGS"),
        std::env::var_os("PROBE_DATA"),
    ) else {
        return;
    };
    let inherit = std::env::var("PROBE_INHERIT").as_deref() == Ok("1");
    let path = "/usr/bin:/bin:/opt/homebrew/bin";
    let mut found: Git = Git::find(None, Some(std::ffi::OsStr::new(path))).unwrap();
    if inherit {
        found = found.inheriting_the_environment().skipping(&[
            "HOME",
            "GIT_CONFIG_GLOBAL",
            "GIT_AUTHOR_NAME",
            "GIT_COMMITTER_NAME",
        ]);
    }
    let settings = PathBuf::from(settings);
    let data = PathBuf::from(data);
    let world = World {
        _root: tempfile::tempdir().unwrap(),
        repo: Repository::new(found, Layout::separate(&settings, &data)),
        settings,
        data,
    };
    operate(&world).unwrap();
}

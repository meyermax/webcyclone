//! Several repositories in one project (G51, GT-179, GT-180, docs/decisions/0199): the ones in its directories and its
//! submodules have statuses, bases and annotations of their own, and the one around them says nothing of their files.

use std::{path::Path, sync::Arc};

use webcyclone_builtin_git::{
    PROVIDER,
    diff::{self, Content, DiffKey},
    history::{
        CHECKOUT,
        pick::CHERRY_PICK,
        show::{SHOW_HISTORY, SHOW_REPOSITORY},
    },
    log::{
        self, Fed, Filter, ObjectId, References,
        commands::{CHOOSE_ROOT, FILTER_ROOT, LOG_ROOTS},
    },
    push,
    repository::Kind,
    roots::{CHOOSE, INSIDE, REPOSITORIES, WORK_WITH},
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label, values::Value, vcs_handler::VcsHandler},
    testing::{eventually, wait},
};

use super::{
    branching::start_in,
    network::{clone, reference, server},
    support::{Fixture, Running, Start, write},
};

/// The files of the window Commit, by their paths in the repository.
fn to_commit(running: &Running) -> Vec<String> {
    let state = running.git.commit().lock();
    let changes = state.tree.as_ref().map(|tree| tree.changes().to_vec());
    let mut paths: Vec<String> = changes
        .unwrap_or_default()
        .into_iter()
        .map(|change| change.path)
        .collect();
    paths.sort();
    paths
}

fn places(running: &Running) -> Vec<String> {
    let locations = running.git.locations();
    locations.into_iter().map(|it| it.inside).collect()
}

fn head(fixture: &Fixture, repository: &Path) -> String {
    fixture.git(repository, &["rev-parse", "HEAD"])
}

/// GT-179: a repository in a directory of the project is found. The status, the base and the annotations of a file come
/// from the innermost repository; the directory around it is not one untracked thing any more.
#[test]
fn g51_gt179_a_repository_in_a_directory_has_its_files() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/libs/ui");
    fixture.repository("shop/node_modules/patched");
    fixture.repository("shop/one/two/three/four");
    std::fs::create_dir_all(root.join("libs/broken/.git")).unwrap();
    write(
        &root.join(".git/info/exclude"),
        "node_modules/\none/\nbroken/\n",
    );
    write(&library.join("b.txt"), "library\n");
    fixture.git(&library, &["add", "."]);
    fixture.git(&library, &["commit", "-q", "-m", "second"]);
    write(&library.join("b.txt"), "changed\n");
    write(&root.join("libs/notes.txt"), "notes\n");
    write(&root.join("a.txt"), "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(
        places(&running),
        ["", "libs/ui"],
        "neither a package nor one too deep"
    );
    let own = |running: &Running| {
        let mut statuses = running.statuses();
        statuses.retain(|status| !status.ends_with(" ignored"));
        statuses
    };
    eventually(|| {
        own(&running)
            == [
                "a.txt modified",
                "libs/notes.txt untracked",
                "libs/ui/b.txt modified",
            ]
    });
    assert_eq!(
        to_commit(&running),
        ["a.txt", "libs/notes.txt"],
        "of the one the window works with"
    );
    let location = running.git.location().unwrap();
    assert_eq!(
        (location.workdir, location.inside),
        (root.clone(), String::new())
    );

    let base = running.base("libs/ui/b.txt").unwrap().expect("a base");
    assert_eq!(base.content, b"library\n");
    assert!(head(&fixture, &library).starts_with(&base.revision));
    let outer = running.base("a.txt").unwrap().expect("a base");
    assert!(head(&fixture, &root).starts_with(&outer.revision));
    let author = || {
        let path = "libs/ui/b.txt".to_owned();
        let lines = running.git.annotations(PROVIDER.into(), path);
        wait(lines).unwrap()[0].revision.clone()
    };
    assert_eq!(author(), head(&fixture, &library));
    // A commit of the one around it that is hidden from the annotations is unknown to this one (GT-132).
    let hidden = vec![
        Argument::new("path", "a.txt"),
        Argument::new("revision", head(&fixture, &root).as_str()),
    ];
    running.command("git.hide-revision", hidden).unwrap();
    assert_eq!(author(), head(&fixture, &library));
}

/// GT-179: a commit in a repository inside of the project is seen: its files have no change left and another base.
#[test]
fn g51_gt179_a_commit_in_a_repository_inside_is_seen() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&library.join("a.txt"), "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    running.statuses_become(&["ui/a.txt modified"]);
    let before = running.git.snapshot().unwrap();
    fixture.git(&library, &["commit", "-q", "-am", "second"]);
    running.statuses_become(&[]);
    eventually(|| {
        let base = running.base("ui/a.txt").unwrap().expect("a base");
        base.content == b"changed\n"
    });
    assert_eq!(
        running.git.snapshot().unwrap(),
        before,
        "the other one is as it was"
    );
}

/// GT-180: a submodule is a repository of the project. Its files have their own statuses, and another commit of it is a
/// change of the repository around it, not of every file in it.
#[test]
fn g51_gt180_a_submodule_is_a_repository_of_the_project() {
    let fixture = Fixture::new();
    let library = fixture.repository("library");
    let icons = fixture.repository("icons");
    let add = ["submodule", "add", "-q", icons.to_str().unwrap(), "icons"];
    fixture.git(&library, &add);
    fixture.git(&library, &["commit", "-q", "-m", "a submodule"]);
    let root = fixture.repository("shop");
    let add = [
        "submodule",
        "add",
        "-q",
        library.to_str().unwrap(),
        "deep/in/the/project/lib",
    ];
    fixture.git(&root, &add);
    fixture.git(&root, &["commit", "-q", "-m", "a submodule"]);
    let whole = ["submodule", "update", "-q", "--init", "--recursive"];
    fixture.git(&root, &whole);
    let inside = root.join("deep/in/the/project/lib");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(
        places(&running),
        [
            "",
            "deep/in/the/project/lib",
            "deep/in/the/project/lib/icons"
        ],
        "at any depth, and one in another"
    );
    assert_eq!(running.git.locations()[1].kind, Kind::Submodule);
    assert_eq!(running.statuses(), Vec::<String>::new());

    write(&inside.join("a.txt"), "changed\n");
    running.statuses_become(&["deep/in/the/project/lib/a.txt modified"]);
    assert_eq!(
        to_commit(&running),
        Vec::<String>::new(),
        "nothing to commit around it"
    );
    fixture.git(&inside, &["commit", "-q", "-am", "second"]);
    eventually(|| to_commit(&running) == ["deep/in/the/project/lib"]);
    assert_eq!(running.statuses(), Vec::<String>::new());
}

/// GT-179: a directory with several projects, which is in no repository itself.
#[test]
fn g51_gt179_a_project_without_a_repository_has_the_ones_inside() {
    let fixture = Fixture::new();
    let first = fixture.repository("work/first");
    let second = fixture.repository("work/second");
    let root = fixture.path("work");
    write(&first.join("a.txt"), "changed\n");
    write(&second.join("new.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    running.statuses_become(&["first/a.txt modified", "second/new.txt untracked"]);
    assert_eq!(places(&running), ["first", "second"]);
    assert_eq!(
        running.git.location().unwrap().workdir,
        first,
        "the window works with one"
    );
    assert_eq!(to_commit(&running), ["a.txt"]);

    // The root becomes a repository: the window works with that one.
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    eventually(|| running.git.location().is_some_and(|it| it.workdir == root));
}

/// GT-179: what git ignores around a repository stays ignored, and the files of the repository are not.
#[test]
fn g51_gt179_an_ignored_directory_with_a_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/vendor/lib");
    write(&root.join(".git/info/exclude"), "vendor/\n");
    write(&root.join("vendor/list.txt"), "list\n");
    write(&root.join("vendor/other/a.txt"), "other\n");
    write(&library.join("a.txt"), "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    running.statuses_become(&[
        "vendor/lib/a.txt modified",
        "vendor/list.txt ignored",
        "vendor/other ignored",
    ]);
}

/// GT-179: without the setting there is one repository, as before.
#[test]
fn g51_gt179_the_setting_leaves_one_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&library.join("a.txt"), "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    running.statuses_become(&["ui/a.txt modified"]);
    running.host.settings.set(INSIDE, Value::Boolean(false));
    eventually(|| places(&running) == [""]);
    running.settled();
    assert!(!running.statuses().contains(&"ui/a.txt modified".to_owned()));
    assert_eq!(running.base("ui/a.txt").unwrap(), None);
    running.host.settings.set(INSIDE, Value::Boolean(true));
    running.statuses_become(&["ui/a.txt modified"]);
}

/// SEC-2: the programs that the configuration of a repository inside names wait for trust, as the ones of the repository
/// of the project do.
#[test]
fn g51_sec2_the_programs_of_a_repository_inside_wait_for_trust() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    let ran = fixture.path("ran");
    let clean = format!("touch {} && cat", ran.display());
    write(&library.join(".gitattributes"), "*.txt filter=probe\n");
    fixture.git(&library, &["config", "filter.probe.clean", &clean]);
    write(&library.join("a.txt"), "changed\n");
    let how = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    running.statuses_become(&["ui/.gitattributes untracked", "ui/a.txt modified"]);
    let _ = running.base("ui/a.txt").unwrap();
    let _ = wait(running.git.annotations(PROVIDER.into(), "ui/a.txt".into()));
    assert!(!ran.exists(), "a program of the repository ran");
}

fn work_with(running: &Running, place: &str) {
    let place = vec![Argument::new("path", place)];
    running.command(WORK_WITH, place).unwrap();
    running.settled();
}

/// The list of the repositories: the current one is marked.
fn listed(running: &Running) -> Vec<String> {
    listed_in(running, REPOSITORIES)
}

fn listed_in(running: &Running, list: &str) -> Vec<String> {
    let items = running.host.calls.pick_list_items(list, None);
    let items = wait(items.unwrap()).unwrap().into_iter();
    let shown = items.map(|item| {
        let label = match &item.label {
            Label::Message(message) => running.host.registry.message("git", message, "en"),
            Label::Data(data) => data.clone(),
        };
        let detail = item.detail.unwrap_or_default();
        format!("{label} {detail}")
    });
    shown.collect()
}

/// GT-179: the window works with one repository of several, which the person chooses: the branch, the changes and the
/// difference of a commit are of that one; the message the person typed stays, what Amend did does not.
#[test]
fn g51_gt179_the_window_works_with_the_chosen_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    fixture.git(&library, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&library, "b.txt", "library\n", "in the library");
    write(&library.join("a.txt"), "changed\n");
    write(&root.join("new.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("shop: main"));
    assert_eq!(running.picks(None)[0], "!Repository: shop…");
    assert_eq!(listed(&running), ["shop (current) ", "ui ui"]);
    running.command(CHOOSE, Vec::new()).unwrap();
    assert!(
        running
            .host
            .take_log()
            .iter()
            .any(|line| line.contains(REPOSITORIES))
    );

    running.git.commit().set_message("Half a message".into());
    assert!(running.git.commit().set_amend(true));
    work_with(&running, "ui");
    assert_eq!(running.git.location().unwrap().workdir, library);
    assert_eq!(running.branch_item().as_deref(), Some("ui: topic"));
    eventually(|| to_commit(&running) == ["a.txt"]);
    {
        let state = running.git.commit().lock();
        assert_eq!(
            (state.message.as_str(), state.amend),
            ("Half a message", false)
        );
        assert_eq!(
            state.last_commit.as_ref().unwrap().message.trim(),
            "in the library"
        );
    }
    running.statuses_become(&["new.txt untracked", "ui/a.txt modified"]);

    // A tab with a commit of the other repository still has it.
    work_with(&running, "");
    assert_eq!(running.git.location().unwrap().workdir, root);
    let key = DiffKey::in_commit(&head(&fixture, &library), "b.txt", None);
    let sides = wait(diff::source(&running.git).read(&key)).unwrap();
    assert_eq!(
        sides.new.content,
        Content::Bytes(b"library\n".as_slice().into())
    );
}

/// GT-179: one repository has nothing to choose from, and its branch is said as before.
#[test]
fn g51_gt179_one_repository_is_not_chosen() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("main"));
    assert!(!running.picks(None)[0].contains("Repository"));
    running.command(CHOOSE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.one-repository: "));
    running.command(CHOOSE_ROOT, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.one-repository: "));
    let (rows, refs) = logged(&running, &Filter::default());
    assert_eq!((rows, refs.roots.len()), (vec![" first".to_owned()], 0));
}

/// A commit of a new file so many minutes after the first ones of the fixture.
fn commit_at(fixture: &Fixture, root: &Path, file: &str, minute: i64) -> String {
    write(&root.join(file), file);
    fixture.git(root, &["add", file]);
    let date = format!("@{} +0000", 1_900_000_000 + 60 * minute);
    let made = std::process::Command::new("git")
        .args(["commit", "-q", "-m", file])
        .current_dir(root)
        .envs(fixture.environment())
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .status();
    assert!(made.unwrap().success());
    head(fixture, root)
}

/// The subjects of the log with the names of their repositories, and the references.
fn logged(running: &Running, filter: &Filter) -> (Vec<String>, Arc<References>) {
    let reading = log::source(&running.git).read(filter);
    let (mut rows, mut refs) = (Vec::new(), Arc::<References>::default());
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Start { refs: there, .. } => refs = there,
            Fed::Part(part) => rows.extend(part.commits.iter().map(|commit| {
                let root = refs.roots.get(usize::from(commit.root));
                let name = root.map_or("", |root| root.name.as_str());
                format!("{name} {}", commit.subject)
            })),
            Fed::Done { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    (rows, refs)
}

fn id(commit: &str) -> ObjectId {
    ObjectId::from_hex(commit.as_bytes()).unwrap()
}

/// GT-179: the log has the commits of every repository of the project by their time, each with its own; the filter leaves
/// one of them, a branch the ones that have it, a path the one that the window works with. What a commit has is read in its
/// repository.
#[test]
fn g51_gt179_the_log_has_the_commits_of_every_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    fixture.git(&library, &["switch", "-q", "-c", "topic"]);
    commit_at(&fixture, &root, "one", 1);
    commit_at(&fixture, &library, "two", 2);
    let three = commit_at(&fixture, &root, "three", 3);
    let four = commit_at(&fixture, &library, "four", 4);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let (rows, refs) = logged(&running, &Filter::default());
    let newest = ["ui four", "shop three", "ui two", "shop one"];
    assert_eq!(rows[..4], newest);
    assert_eq!(rows.len(), 6, "{rows:?}");
    let roots = refs.roots.iter();
    let roots = roots.map(|it| (it.name.as_str(), it.place.as_str(), it.current.as_deref()));
    let roots: Vec<_> = roots.collect();
    assert_eq!(
        roots,
        [("shop", "", Some("main")), ("ui", "ui", Some("topic"))]
    );
    assert!(refs.is_head(&id(&three)) && refs.is_head(&id(&four)));
    assert_eq!(refs.head, Some(id(&three)));

    let of = |filter: Filter| logged(&running, &filter).0;
    let of_the_library = ["ui four", "ui two", "ui first"];
    let only = Filter {
        root: Some("ui".into()),
        ..Filter::default()
    };
    assert_eq!(of(only), of_the_library);
    let topic = Filter {
        branch: Some("refs/heads/topic".into()),
        ..Filter::default()
    };
    assert_eq!(of(topic), of_the_library);
    let path = Filter {
        path: Some("one".into()),
        ..Filter::default()
    };
    assert_eq!(of(path), ["shop one"]);
    let in_both = Filter {
        path: Some("a.txt".into()),
        ..Filter::default()
    };
    assert_eq!(
        of(in_both),
        ["shop first"],
        "the window works with this one"
    );

    let source = log::source(&running.git);
    let details = wait(source.details(id(&four))).unwrap();
    assert_eq!(details.files[0].path, "four");
    assert_eq!(source.root_name(1).as_deref(), Some("ui"));
    let path = library.join("four");
    assert_eq!(source.absolute_path(1, "four").as_deref(), path.to_str());
    let containing = wait(source.containing(id(&four))).unwrap();
    assert_eq!(containing.branches, ["topic"]);

    // The window works with another one: the log is the same, only its references name that one first.
    work_with(&running, "ui");
    let (rows, refs) = logged(&running, &Filter::default());
    assert_eq!(rows[..4], newest);
    assert_eq!(refs.head, Some(id(&four)));
}

/// GT-179: a repository inside that git does not read has no commits; the log of the others is there.
#[test]
fn g51_gt179_a_repository_that_cannot_be_read_does_not_take_the_log() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    commit_at(&fixture, &library, "two", 2);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let objects = library.join(".git/objects");
    std::fs::rename(&objects, library.join(".git/gone")).unwrap();
    std::fs::create_dir(&objects).unwrap();
    let (rows, _) = logged(&running, &Filter::default());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].ends_with(" first"), "{rows:?}");
}

/// GT-179: a repository inside with a commit that is gone has no more commits; the log goes on without it.
#[test]
fn g51_gt179_a_commit_that_is_gone_does_not_take_the_log() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    commit_at(&fixture, &root, "one", 1);
    let gone = commit_at(&fixture, &library, "two", 2);
    commit_at(&fixture, &library, "three", 3);
    let object = library
        .join(".git/objects")
        .join(&gone[..2])
        .join(&gone[2..]);
    let aside = fixture.path("aside");
    std::fs::rename(&object, &aside).unwrap();
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let (rows, _) = logged(&running, &Filter::default());
    let of_the_root: Vec<_> = rows.iter().filter(|row| row.starts_with("shop ")).collect();
    assert_eq!(of_the_root, ["shop one", "shop first"], "{rows:?}");
    assert!(!rows.contains(&"ui two".to_owned()), "{rows:?}");
    // With the graph of git the walk begins, and finds only on its way that the commit is gone.
    std::fs::rename(&aside, &object).unwrap();
    fixture.git(&library, &["commit-graph", "write", "--reachable"]);
    std::fs::rename(&object, &aside).unwrap();
    let (rows, _) = logged(&running, &Filter::default());
    assert_eq!(rows, ["ui three", "shop one", "shop first"]);
}

/// GT-179: what is done with a commit of the log is done in its repository, which the window works with from then on;
/// commits of several repositories are not taken together.
#[test]
fn g51_gt179_a_command_of_a_commit_goes_to_its_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    let own = commit_at(&fixture, &root, "one", 1);
    let before = commit_at(&fixture, &library, "two", 2);
    let last = commit_at(&fixture, &library, "three", 3);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let both = vec![own.clone(), last.clone()];
    let both = vec![Argument::new("elements", both)];
    running.command(CHERRY_PICK, both).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.commits-of-several: "), "{told}");
    assert_eq!(running.git.location().unwrap().workdir, root);

    let element = vec![Argument::new("element", before.as_str())];
    running.command(CHECKOUT, element).unwrap();
    assert_eq!(head(&fixture, &library), before);
    assert_eq!(head(&fixture, &root), own);
    assert_eq!(running.git.location().unwrap().workdir, library);

    // So are the files at a commit, and the history of a file.
    running.told();
    let source = log::source(&running.git);
    let element = vec![Argument::new("element", own.as_str())];
    running.command(SHOW_REPOSITORY, element).unwrap();
    assert_eq!(
        (source.root(), running.git.location().unwrap().workdir),
        (0, root)
    );
    let entries = wait(source.files_at(id(&last), "")).unwrap();
    assert!(
        entries.contains(&("three".to_owned(), false)),
        "{entries:?}"
    );
    let seen = source.state().seen();
    let path = vec![Argument::new("path", "ui/two")];
    running.command(SHOW_HISTORY, path).unwrap();
    assert_eq!(source.root(), 1);
    let asked = source.state().news(seen).file.expect("the history");
    assert_eq!(asked.path, "two");
    assert_eq!(running.told(), [""; 0]);
}

/// GT-179: the filter of the repositories by its command and its list; a path takes it away, and it takes a path away.
#[test]
fn g51_gt179_the_filter_of_the_repositories() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    fixture.repository("shop/ui");
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let state = log::source(&running.git).state().clone();
    let choose = |root: &str| {
        let root = vec![Argument::new("root", root)];
        running.command(FILTER_ROOT, root).unwrap();
        state.filter().root
    };
    let listed = || listed_in(&running, LOG_ROOTS);
    assert_eq!(listed(), ["All Repositories ", "shop ", "ui ui"]);
    assert_eq!(choose("/ui").as_deref(), Some("ui"));
    assert_eq!(listed(), ["All Repositories ", "shop ", "ui (shown) ui"]);
    assert_eq!(choose("/").as_deref(), Some(""));
    assert_eq!(choose(""), None);
    choose("/ui");
    state.set_path(Some("a.txt".into()));
    assert_eq!(state.filter().root, None);
    choose("/ui");
    assert_eq!(state.filter().path, None);
}

/// GT-179: a click on an annotation shows the commit in the repository of the file.
#[test]
fn g51_gt179_an_annotation_leads_to_its_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    let running = start_in(&fixture, &root, Start::default());
    let show = |path: &str, revision: String| {
        let place = vec![
            Argument::new("path", path),
            Argument::new("revision", revision),
        ];
        running.command("git.show-commit", place).unwrap();
        running.settled();
        running.git.location().unwrap().workdir
    };
    assert_eq!(show("a.txt", head(&fixture, &root)), root);
    assert_eq!(show("ui/a.txt", head(&fixture, &library)), library);
}

/// GT-179: a push the person looked at in one repository does nothing in another one.
#[test]
fn g51_gt179_a_push_is_for_the_repository_it_was_shown_for() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let library = clone(&fixture, &origin, "work/library");
    fixture.commit(&work, "one.txt", "1\n", "one");
    fixture.commit(&library, "two.txt", "2\n", "two");
    let before = reference(&fixture, &origin, "refs/heads/main");
    let running = start_in(&fixture, &work, Start::default());
    running.settled();
    let source = push::source(&running.git);
    let plan = wait(source.plan("", None)).unwrap();
    assert_eq!(plan.commits[0].subject, "one");
    let order = push::Order {
        repository: plan.repository,
        branch: plan.branch,
        target: plan.goes.unwrap().target,
        up_to: None,
    };
    work_with(&running, "library");
    source.push(order.clone());
    running.operated();
    let told = running.the_told();
    assert!(told.starts_with("git.push-another-repository: "), "{told}");
    source.push_by_force(order.clone(), "");
    running.operated();
    let told = running.the_told();
    assert!(told.starts_with("git.push-another-repository: "), "{told}");
    assert_eq!(reference(&fixture, &origin, "refs/heads/main"), before);
    work_with(&running, "");
    source.push(order);
    running.operated();
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/main"),
        Some(head(&fixture, &work))
    );
}

/// GT-179: while git works in a repository the window stays with it, and the person is told so.
#[test]
fn g51_gt179_another_repository_waits_for_the_operation() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    fixture.repository("shop/ui");
    let go = fixture.path("go");
    let script = format!("while [ ! -e '{}' ]; do sleep 0.05; done", go.display());
    fixture.hook(&root, "post-checkout", &script);
    let running = start_in(&fixture, &root, Start::default());
    running.settled();
    let name = vec![Argument::new("text", "topic")];
    // Not `Running::command`, which waits for the operation.
    let run = |command: &str, arguments| {
        let call = running.host.calls.run_command(command, arguments).unwrap();
        wait(call).unwrap();
    };
    run("git.create-branch", name);
    assert!(running.git.is_operating());
    run(WORK_WITH, vec![Argument::new("path", "ui")]);
    assert_eq!(running.git.location().unwrap().workdir, root);
    assert!(
        running
            .told()
            .iter()
            .any(|told| told.starts_with("git.repository-busy: "))
    );
    write(&go, "");
    running.operated();
    work_with(&running, "ui");
    assert_eq!(running.git.location().unwrap().inside, "ui");
}

/// Another person pushes a commit of `file` to the server.
fn pushed_by_another(fixture: &Fixture, origin: &Path, file: &str) -> String {
    let theirs = clone(fixture, origin, &format!("theirs-{file}"));
    fixture.commit(&theirs, file, "theirs\n", file);
    fixture.git(&theirs, &["push", "-q", "origin", "HEAD:main"]);
    head(fixture, &theirs)
}

/// GT-179: Update Project and Fetch are about every repository of the project; the ones that are not the current one are
/// told about in one message.
#[test]
fn g51_gt179_every_repository_is_updated() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let library = clone(&fixture, &origin, "work/library");
    fixture.repository("work/local");
    // On no branch, and no submodule: nobody says which commit it has to be at.
    let old = clone(&fixture, &origin, "work/old");
    fixture.git(&old, &["switch", "-q", "--detach"]);
    let at = head(&fixture, &old);
    let running = start_in(&fixture, &work, Start::default());
    running.settled();
    let first = pushed_by_another(&fixture, &origin, "first.txt");
    running.command("git.fetch", Vec::new()).unwrap();
    assert!(
        running.the_told().starts_with("git.fetched: "),
        "nothing went wrong in the others"
    );
    let there = "refs/remotes/origin/main";
    assert_eq!(reference(&fixture, &library, there).as_ref(), Some(&first));
    assert_ne!(head(&fixture, &library), first, "downloaded and no more");

    let second = pushed_by_another(&fixture, &origin, "second.txt");
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(
        [head(&fixture, &work), head(&fixture, &library)],
        [second.clone(), second]
    );
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told.iter().any(|told| told.starts_with("git.pulled: ")),
        "{told:?}"
    );
    let others = "git.others-updated: Updated as well: library".to_owned();
    assert!(told.contains(&others), "{told:?}");
    assert_eq!(head(&fixture, &old), at);
    running.command("git.pull", Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.pull-up-to-date: "));
}

/// GT-179: a repository that cannot be updated is named with what git said, and the others are updated.
#[test]
fn g51_gt179_a_repository_that_is_not_updated_is_named() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let library = clone(&fixture, &origin, "work/library");
    let last = clone(&fixture, &origin, "work/zebra");
    fixture.commit(&library, "same.txt", "ours\n", "ours");
    let theirs = pushed_by_another(&fixture, &origin, "same.txt");
    let running = start_in(&fixture, &work, Start::default());
    running.settled();
    let how = vec![Argument::new("how", "merge")];
    running.command("git.update-by", how).unwrap();
    assert_eq!(
        [head(&fixture, &work), head(&fixture, &last)],
        [theirs.clone(), theirs]
    );
    let told = running.told();
    let failed = told
        .iter()
        .find(|told| told.starts_with("git.others-not-updated: "));
    let failed = failed.unwrap_or_else(|| panic!("{told:?}"));
    assert!(
        failed.contains("Not updated: library.") && failed.contains("same.txt"),
        "{failed}"
    );
}

/// GT-180: a submodule that is on no branch follows what the repository around it names after an update, also when the
/// window works with the submodule; one on a branch of the person stays there.
#[test]
fn g51_gt180_a_submodule_follows_the_repository_around_it() {
    let fixture = Fixture::new();
    let (library, _) = server(&fixture);
    let shop = fixture.path("shop.git");
    let git = |arguments: &[&str]| fixture.git(&fixture.top, arguments);
    git(&["init", "-q", "--bare", "-b", "main", shop.to_str().unwrap()]);
    let author = clone(&fixture, &shop, "author");
    fixture.git(&author, &["switch", "-q", "-C", "main"]);
    fixture.git(
        &author,
        &["submodule", "add", "-q", library.to_str().unwrap(), "lib"],
    );
    fixture.git(&author, &["commit", "-q", "-m", "a submodule"]);
    fixture.git(&author, &["push", "-q", "-u", "origin", "main"]);
    let project = fixture.path("project");
    let whole = [
        "clone",
        "-q",
        "--recurse-submodules",
        shop.to_str().unwrap(),
    ];
    git(&[&whole[..], &[project.to_str().unwrap()]].concat());
    let inside = project.join("lib");
    let bump = |file: &str| {
        fixture.commit(&author.join("lib"), file, "news\n", file);
        fixture.git(&author.join("lib"), &["push", "-q", "origin", "HEAD:main"]);
        fixture.git(&author, &["commit", "-q", "-am", file]);
        fixture.git(&author, &["push", "-q", "origin", "main"]);
        head(&fixture, &author.join("lib"))
    };
    let running = start_in(&fixture, &project, Start::default());
    running.settled();
    let first = bump("first.txt");
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(head(&fixture, &inside), first);
    let told = running.told();
    assert!(
        told.iter()
            .any(|told| told.ends_with("Updated as well: lib")),
        "{told:?}"
    );

    let second = bump("second.txt");
    work_with(&running, "lib");
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(head(&fixture, &inside), second);
    let told = running.told();
    assert!(
        told.iter()
            .any(|told| told.ends_with("Updated as well: project, lib")),
        "{told:?}"
    );

    fixture.git(&inside, &["switch", "-q", "-c", "mine"]);
    bump("third.txt");
    work_with(&running, "");
    running.command("git.pull", Vec::new()).unwrap();
    assert_eq!(
        (head(&fixture, &inside), fixture.head(&inside)),
        (second, "mine".to_owned())
    );
}

/// G51, G37: each repository has changelists of its own; they are as they were when the window works with it again.
#[test]
fn g51_g37_each_repository_has_its_changelists() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&root.join("a.txt"), "changed\n");
    write(&library.join("a.txt"), "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    eventually(|| to_commit(&running) == ["a.txt"]);
    // The names of the lists, and the files of the second one.
    let lists = || {
        let state = running.git.commit().lock();
        let names = state.lists.all().iter().map(|list| list.name.clone());
        let names: Vec<String> = names.collect();
        let tree = state.tree.clone().unwrap();
        let second = tree.changes_under("section:list:1").into_iter();
        let second: Vec<String> = second.map(|change| change.in_project.clone()).collect();
        (names, second)
    };
    let later = [("text", "Later"), ("paths", "a.txt")];
    let later = later.map(|(name, value)| Argument::new(name, value));
    let created = running.command("git.create-changelist", later.into());
    created.unwrap();
    let of_the_shop = (
        vec![String::new(), "Later".to_owned()],
        vec!["a.txt".to_owned()],
    );
    assert_eq!(lists(), of_the_shop);
    work_with(&running, "ui");
    eventually(|| to_commit(&running) == ["a.txt"]);
    assert_eq!(lists(), (vec![String::new()], Vec::new()));
    work_with(&running, "");
    eventually(|| to_commit(&running) == ["a.txt"]);
    assert_eq!(lists(), of_the_shop);
}

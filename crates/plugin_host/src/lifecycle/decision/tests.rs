use std::{collections::BTreeSet, fs, path::Path};

use webcyclone_core::{
    Permission, Scope,
    api::manifest::{ClipboardAccess, FileScope},
};

use super::*;

fn manifest(permissions: Option<Permissions>) -> Manifest {
    Manifest {
        id: "acme.test".into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: "0.4.0".into(),
        contributions: Vec::new(),
        strings: Vec::new(),
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions,
    }
}

fn reads_project() -> Permissions {
    let mut permissions = Permissions::default();
    permissions.files.read.push(FileScope::Project);
    permissions
}

fn reads_and_writes_clipboard() -> Permissions {
    let mut permissions = reads_project();
    permissions.clipboard = vec![ClipboardAccess::Read, ClipboardAccess::Write];
    permissions
}

fn new_of(decision: &Decision) -> BTreeSet<Permission> {
    match decision {
        Decision::Ask(asking) => asking.new.clone(),
        Decision::Load(_) => BTreeSet::new(),
    }
}

/// PL-15, docs/decisions/0068, 0078: a person is asked once, before the first load; an extension runs with what
/// was allowed and asks about the new; a refusal is not asked again until the request changes; asking for less is
/// no question; what is taken back is gone from the next decision on; editing `plugin.toml` gives nothing.
#[test]
fn pl15_a_person_answers_once_and_for_each_extension() {
    let data = tempfile::tempdir().unwrap();
    let answers = Answers::new(Some(data.path().join("plugin-permissions.toml")));
    let place = GrantPlace::Global;
    let changes = answers
        .subscribe()
        .expect("the answers tell when they change");

    assert_eq!(
        answers.decide(&manifest(None), &place),
        Decision::Load(Permissions::default()),
        "a plugin that asks for nothing is no question"
    );
    let first = answers.decide(&manifest(Some(reads_project())), &place);
    let Decision::Ask(asking) = &first else {
        panic!("asked first: {first:?}");
    };
    assert_eq!(asking.meanwhile, None, "not loaded until a person answers");
    assert_eq!(
        asking.new,
        BTreeSet::from([Permission::ReadFiles(Scope::Project)])
    );

    answers
        .allow("acme.test", &place, &reads_project())
        .unwrap();
    assert!(changes.try_recv().is_ok(), "the projects decide again");
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &place),
        Decision::Load(reads_project())
    );

    // The manifest asks for more: it runs with what it had, and the person is asked about the new ones.
    let extended = answers.decide(&manifest(Some(reads_and_writes_clipboard())), &place);
    let Decision::Ask(asking) = &extended else {
        panic!("an extension is asked about: {extended:?}");
    };
    assert_eq!(asking.meanwhile, Some(reads_project()));
    assert_eq!(
        new_of(&extended),
        BTreeSet::from([Permission::ReadClipboard, Permission::WriteClipboard])
    );

    // A refusal: the same request is not asked again, the plugin runs with what it had.
    answers
        .refuse("acme.test", &place, &reads_and_writes_clipboard())
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_and_writes_clipboard())), &place),
        Decision::Load(reads_project()),
        "a refused request is not asked again"
    );
    // Another request is.
    let mut more = reads_and_writes_clipboard();
    more.secrets = true;
    assert!(
        matches!(
            answers.decide(&manifest(Some(more)), &place),
            Decision::Ask(_)
        ),
        "a changed request is asked again"
    );

    // Less than allowed: no question.
    assert_eq!(
        answers.decide(&manifest(Some(Permissions::default())), &place),
        Decision::Load(Permissions::default())
    );

    // A place of its own: the plugin of a project is asked about per project.
    let project = GrantPlace::Project("/work/app".into());
    assert!(matches!(
        answers.decide(&manifest(Some(reads_project())), &project),
        Decision::Ask(Asking {
            meanwhile: None,
            ..
        })
    ));

    // Taken back: nothing from the next decision on, and the same request is not asked again.
    answers
        .revoke("acme.test", &place, &reads_project())
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &place),
        Decision::Load(Permissions::default())
    );
    answers.ask_again("acme.test", &place).unwrap();
    assert!(matches!(
        answers.decide(&manifest(Some(reads_project())), &place),
        Decision::Ask(Asking {
            meanwhile: Some(_),
            ..
        })
    ));

    // The file keeps it for the next run; a new process reads it.
    let again = Answers::new(Some(data.path().join("plugin-permissions.toml")));
    assert_eq!(
        again.grant("acme.test", &place).map(|grant| grant.granted),
        Some(BTreeSet::new())
    );
}

/// PL-15: writing a place gives reading it, so an extension from writing to reading is no question.
#[test]
fn pl15_writing_a_place_gives_reading_it() {
    let answers = Answers::new(None);
    let mut writes = Permissions::default();
    writes.files.write.push(FileScope::Project);
    answers
        .allow("acme.test", &GrantPlace::Global, &writes)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global),
        Decision::Load(reads_project())
    );
}

/// PL-15, REL-1: a file of answers that is broken or not the one WebCyclone writes grants nothing, is told once,
/// and is not written over; the answers of this run hold.
#[test]
fn pl15_rel1_a_broken_or_foreign_file_grants_nothing_and_is_kept() {
    type Write = Box<dyn Fn(&Path)>;
    let mut cases: Vec<(&str, Write)> = vec![
        (
            "not TOML",
            Box::new(|file| fs::write(file, "[[plugin\n").unwrap()),
        ),
        (
            "without the format",
            Box::new(|file| {
                fs::write(
                    file,
                    "[[plugin]]\nid = \"acme.test\"\nplace = \"global\"\ngranted = [\"files.read:project\"]\n",
                )
                .unwrap()
            }),
        ),
        (
            "a line that is not a permission",
            Box::new(|file| {
                fs::write(
                    file,
                    "format = 1\n[[plugin]]\nid = \"acme.test\"\nplace = \"global\"\ngranted = [\"everything\"]\n",
                )
                .unwrap()
            }),
        ),
    ];
    #[cfg(unix)]
    cases.push((
        "a symbolic link",
        Box::new(|file| {
            let real = file.with_extension("real");
            fs::write(
                &real,
                "format = 1\n[[plugin]]\nid = \"acme.test\"\nplace = \"global\"\ngranted = [\"files.read:project\"]\n",
            )
            .unwrap();
            std::os::unix::fs::symlink(&real, file).unwrap();
        }),
    ));
    for (case, write) in cases {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("plugin-permissions.toml");
        write(&file);
        let before = fs::read(&file).unwrap();
        let answers = Answers::new(Some(file.clone()));
        let decided = answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global);
        assert!(
            matches!(
                decided,
                Decision::Ask(Asking {
                    meanwhile: None,
                    ..
                })
            ),
            "{case}: nothing granted: {decided:?}"
        );
        let problem = answers.problem().unwrap_or_else(|| panic!("{case}: told"));
        assert_eq!(problem.code, "permissions.unreadable", "{case}");
        assert!(
            problem.fix.contains("remove the file"),
            "{case}: {problem:?}"
        );
        assert_eq!(answers.problem(), None, "{case}: told once");

        let error = answers
            .allow("acme.test", &GrantPlace::Global, &reads_project())
            .expect_err(case);
        assert_eq!(error.code, "permissions.unreadable", "{case}");
        assert_eq!(fs::read(&file).unwrap(), before, "{case}: not written over");
        assert_eq!(
            answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global),
            Decision::Load(reads_project()),
            "{case}: the answer holds in this run"
        );
    }
}

/// PL-15: the file is written whole under a lock: several writers lose no answer, and nothing is left beside it.
#[test]
fn pl15_writers_of_the_answers_lose_none() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("plugin-permissions.toml");
    let threads: Vec<_> = (0..6)
        .map(|thread| {
            let file = file.clone();
            std::thread::spawn(move || {
                // A process of its own: it reads the file when it writes.
                let answers = Answers::new(Some(file));
                for plugin in 0..5 {
                    let id = format!("acme.p{thread}x{plugin}");
                    answers
                        .allow(&id, &GrantPlace::Global, &reads_project())
                        .unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let answers = Answers::new(Some(file));
    let decided = (0..6)
        .flat_map(|thread| (0..5).map(move |plugin| format!("acme.p{thread}x{plugin}")))
        .filter(|id| answers.grant(id, &GrantPlace::Global).is_some())
        .count();
    assert_eq!(decided, 30);
    let mut left: Vec<String> = fs::read_dir(data.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["plugin-permissions.toml", "plugin-permissions.toml.lock"]
    );
}

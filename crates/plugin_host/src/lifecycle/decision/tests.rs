use std::{collections::BTreeSet, fs, path::Path};

use webcyclone_core::{
    Permission, Scope,
    api::manifest::{ClipboardAccess, FileScope},
};

use super::*;

/// The content of the folder of the plugins whose code does not change in a test.
const CODE: &str = "0c";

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

/// REL-1, UI-8 (docs/decisions/0171): the answers live as long as the process: a project that is closed leaves nothing in
/// them, also when no answer ever changes.
#[test]
fn sa_rel1_ui8_a_closed_project_leaves_no_listener_in_the_answers() {
    let answers = Answers::new(None);
    let stays = (answers.subscribe(), answers.subscribe_switched());
    for _ in 0..3 {
        drop((answers.subscribe(), answers.subscribe_switched()));
    }
    let listeners = |of: &Mutex<Vec<async_channel::Sender<()>>>| lock(of).len();
    // The one that stays and the last one that went.
    assert_eq!(listeners(&answers.0.subscribers), 2);
    assert_eq!(listeners(&answers.0.switched), 2);
    drop(stays);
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
        answers.decide(&manifest(None), &place, CODE),
        Decision::Load(Permissions::default()),
        "a plugin that asks for nothing is no question"
    );
    let first = answers.decide(&manifest(Some(reads_project())), &place, CODE);
    let Decision::Ask(asking) = &first else {
        panic!("asked first: {first:?}");
    };
    assert_eq!(asking.meanwhile, None, "not loaded until a person answers");
    assert_eq!(
        asking.new,
        BTreeSet::from([Permission::ReadFiles(Scope::Project)])
    );

    answers
        .allow("acme.test", &place, &reads_project(), CODE)
        .unwrap();
    assert!(changes.try_recv().is_ok(), "the projects decide again");
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &place, CODE),
        Decision::Load(reads_project())
    );

    // The manifest asks for more: it runs with what it had, and the person is asked about the new ones.
    let extended = answers.decide(&manifest(Some(reads_and_writes_clipboard())), &place, CODE);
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
        .refuse("acme.test", &place, &reads_and_writes_clipboard(), CODE)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_and_writes_clipboard())), &place, CODE),
        Decision::Load(reads_project()),
        "a refused request is not asked again"
    );
    // Another request is.
    let mut more = reads_and_writes_clipboard();
    more.secrets = true;
    assert!(
        matches!(
            answers.decide(&manifest(Some(more)), &place, CODE),
            Decision::Ask(_)
        ),
        "a changed request is asked again"
    );

    // Less than allowed: no question.
    assert_eq!(
        answers.decide(&manifest(Some(Permissions::default())), &place, CODE),
        Decision::Load(Permissions::default())
    );

    // A place of its own: the plugin of a project is asked about per project.
    let project = GrantPlace::Project("/work/app".into());
    assert!(matches!(
        answers.decide(&manifest(Some(reads_project())), &project, CODE),
        Decision::Ask(Asking {
            before: BTreeSet::new(),
            meanwhile: None,
            ..
        })
    ));

    // Taken back: nothing from the next decision on, and the same request is not asked again.
    answers
        .revoke("acme.test", &place, &reads_project(), CODE)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &place, CODE),
        Decision::Load(Permissions::default())
    );
    answers.ask_again("acme.test", &place).unwrap();
    assert!(matches!(
        answers.decide(&manifest(Some(reads_project())), &place, CODE),
        Decision::Ask(Asking {
            before: BTreeSet::new(),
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
        .allow("acme.test", &GrantPlace::Global, &writes, CODE)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global, CODE),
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
        let decided = answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global, CODE);
        assert!(
            matches!(
                decided,
                Decision::Ask(Asking {
                    before: BTreeSet::new(),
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
            .allow("acme.test", &GrantPlace::Global, &reads_project(), CODE)
            .expect_err(case);
        assert_eq!(error.code, "permissions.unreadable", "{case}");
        assert_eq!(fs::read(&file).unwrap(), before, "{case}: not written over");
        assert_eq!(
            answers.decide(&manifest(Some(reads_project())), &GrantPlace::Global, CODE),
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
                        .allow(&id, &GrantPlace::Global, &reads_project(), CODE)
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

/// What a plugin asks for: reading the files of the project and, after an edit of its `plugin.toml`, more.
fn asks(more: impl FnOnce(&mut Permissions)) -> Permissions {
    let mut permissions = reads_project();
    more(&mut permissions);
    permissions
}

fn manifest_of(id: &str, permissions: Permissions) -> Manifest {
    Manifest {
        id: id.into(),
        ..manifest(Some(permissions))
    }
}

/// Another program writes `old` → `new` into the block of the plugin `id` in the file, as an agent of the same user
/// may (docs/decisions/0089).
fn forge(file: &Path, id: &str, old: &str, new: &str) {
    let written = fs::read_to_string(file).unwrap();
    let block = block_of(file, id);
    let forged_block = block.replacen(old, new, 1);
    assert_ne!(forged_block, block, "{old} in {block}");
    fs::write(file, written.replacen(&block, &forged_block, 1)).unwrap();
}

/// The block of the file about one plugin, as written.
fn block_of(file: &Path, id: &str) -> String {
    let text = fs::read_to_string(file).unwrap();
    let start = text
        .find(&format!("id = \"{id}\""))
        .unwrap_or_else(|| panic!("{id} in {text}"));
    let start = text[..start].rfind("[[plugin]]").unwrap();
    let end = text[start + 1..]
        .find("[[plugin]]")
        .map_or(text.len(), |end| start + 1 + end);
    text[start..end].trim_end().to_owned()
}

/// AG-5, PL-15, SEC-1 (finding 1 of the acceptance of stage 5, docs/decisions/0108): a line of the file that this
/// process did not write by an answer of the person in its window takes no effect in it — not when the person answers
/// about another plugin, and not when they answer about the same one: the answer gives what the question showed. The
/// line stays in the file (the start of a process believes the file, docs/decisions/0089).
#[test]
fn ag5_pl15_sec1_a_line_this_process_did_not_write_takes_no_effect_when_it_writes_an_answer() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("plugin-permissions.toml");
    let answers = Answers::new(Some(file.clone()));
    let place = GrantPlace::Global;
    answers
        .allow("acme.grows", &place, &reads_project(), CODE)
        .unwrap();

    // An agent adds the clipboard to it, then the person answers about another plugin.
    forge(
        &file,
        "acme.grows",
        "\"files.read:project\"]",
        "\"files.read:project\", \"clipboard.read\"]",
    );
    answers
        .allow("acme.other", &place, &reads_project(), CODE)
        .unwrap();
    let wants_clipboard = asks(|asked| asked.clipboard = vec![ClipboardAccess::Read]);
    assert_eq!(
        answers.decide(
            &manifest_of("acme.grows", wants_clipboard.clone()),
            &place,
            CODE
        ),
        Decision::Ask(Asking {
            requested: wants_clipboard.clone(),
            new: BTreeSet::from([Permission::ReadClipboard]),
            before: BTreeSet::new(),
            meanwhile: Some(reads_project()),
        }),
        "a line of the file written by another program after an answer about another plugin"
    );
    assert!(
        block_of(&file, "acme.grows").contains("clipboard.read"),
        "the line of the other program is kept in the file: {}",
        fs::read_to_string(&file).unwrap()
    );

    // The same plugin: an agent adds the secrets in the file and a harmless permission to its plugin.toml; the person
    // allows what the question shows — the host it asks for.
    answers
        .allow("acme.same", &place, &reads_project(), CODE)
        .unwrap();
    forge(
        &file,
        "acme.same",
        "\"files.read:project\"]",
        "\"files.read:project\", \"secrets\"]",
    );
    let harmless = asks(|asked| asked.network = vec!["example.com".into()]);
    let shown = answers.decide(&manifest_of("acme.same", harmless.clone()), &place, CODE);
    assert_eq!(
        new_of(&shown),
        BTreeSet::from([Permission::Network("example.com".into())]),
        "the question shows the host only"
    );
    answers.allow("acme.same", &place, &harmless, CODE).unwrap();
    let wants_secrets = asks(|asked| {
        asked.network = vec!["example.com".into()];
        asked.secrets = true;
    });
    assert_eq!(
        answers.decide(
            &manifest_of("acme.same", wants_secrets.clone()),
            &place,
            CODE
        ),
        Decision::Ask(Asking {
            requested: wants_secrets.clone(),
            new: BTreeSet::from([Permission::Secrets]),
            before: BTreeSet::new(),
            meanwhile: Some(harmless.clone()),
        }),
        "the answer gives what the question showed, not a line put under it"
    );

    // An agent alone: its commit of the code of a plugin that may read the clipboard writes the file too.
    let reads_clipboard = asks(|asked| asked.clipboard = vec![ClipboardAccess::Read]);
    answers
        .allow("acme.copier", &place, &reads_clipboard, CODE)
        .unwrap();
    forge(
        &file,
        "acme.other",
        "\"files.read:project\"]",
        "\"files.read:project\", \"secrets\"]",
    );
    answers
        .code_changed_by_agent("acme.copier", &place)
        .unwrap();
    let other_wants_secrets = asks(|asked| asked.secrets = true);
    assert_eq!(
        new_of(&answers.decide(
            &manifest_of("acme.other", other_wants_secrets.clone()),
            &place,
            CODE
        )),
        BTreeSet::from([Permission::Secrets]),
        "a line written by another program after a write of an agent's change"
    );

    // Another process allowed the clipboard to a plugin whose code an agent changes here: the line of the file loses it
    // too, so that the next start does not believe it (docs/decisions/0102, 0108).
    let elsewhere = Answers::new(Some(file.clone()));
    elsewhere
        .allow("acme.elsewhere", &place, &reads_clipboard, CODE)
        .unwrap();
    answers
        .code_changed_by_agent("acme.elsewhere", &place)
        .unwrap();
    assert!(
        !block_of(&file, "acme.elsewhere").contains("clipboard"),
        "the line of another process keeps the clipboard of a plugin whose code an agent changed: {}",
        block_of(&file, "acme.elsewhere")
    );

    // A plugin the person never answered for, with the secrets in a line another program wrote: the agent changes its
    // code; the line loses them, and the plugin still waits for the person — taking back is no answer of "nothing".
    forge(
        &file,
        "acme.other",
        "\"files.read:project\", \"secrets\"]",
        "\"files.read:project\"]",
    );
    let written = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        format!(
            "{written}\n[[plugin]]\ngranted = [\"secrets\"]\nid = \"acme.unanswered\"\nplace = \"global\"\n"
        ),
    )
    .unwrap();
    answers
        .code_changed_by_agent("acme.unanswered", &place)
        .unwrap();
    assert!(!block_of(&file, "acme.unanswered").contains("secrets"));
    assert!(
        matches!(
            answers.decide(
                &manifest_of("acme.unanswered", other_wants_secrets.clone()),
                &place,
                CODE
            ),
            Decision::Ask(Asking {
                before: BTreeSet::new(),
                meanwhile: None,
                ..
            })
        ),
        "a plugin never answered for runs no line of its code"
    );

    // The next process believes the file: the boundary that stays (docs/decisions/0089, 0108).
    let next = Answers::new(Some(file.clone()));
    assert!(
        next.grant("acme.grows", &place)
            .is_some_and(|grant| grant.granted.contains(&Permission::ReadClipboard)),
        "the start of a process reads the file as it is"
    );
}

/// AG-5, PL-15, PL-18 (docs/decisions/0108): neither a refusal nor a plugin turned off is taken from a line another
/// program wrote: a refusal put in for a plugin the person never answered does not let its code run, a refusal taken
/// out does not ask the person again, a plugin the person turned off stays off. Narrowing — a permission taken out of
/// the file — holds from the next answer of the process, as before, and does not take back a "Don't Allow".
#[test]
fn ag5_pl15_refusals_and_turned_off_plugins_of_another_program_take_no_effect_and_narrowing_does() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("plugin-permissions.toml");
    let answers = Answers::new(Some(file.clone()));
    let place = GrantPlace::Global;
    let wants = asks(|asked| asked.clipboard = vec![ClipboardAccess::Read]);
    answers
        .allow("acme.first", &place, &reads_project(), CODE)
        .unwrap();
    answers
        .refuse("acme.refused", &place, &wants, CODE)
        .unwrap();
    answers.set_enabled("acme.off", &place, false).unwrap();
    answers
        .allow("acme.narrowed", &place, &wants, CODE)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest_of("acme.new", wants.clone()), &place, CODE),
        Decision::Ask(Asking {
            requested: wants.clone(),
            new: Permission::all(&wants),
            before: BTreeSet::new(),
            meanwhile: None,
        })
    );

    // Another program: a refusal for a plugin never answered, the refusal of the person taken out, the plugin turned
    // off turned on, a permission taken out.
    let fingerprint = webcyclone_core::fingerprint(&Permission::all(&wants));
    forge(
        &file,
        "acme.narrowed",
        "\"files.read:project\", \"clipboard.read\"]",
        "\"files.read:project\"]",
    );
    let written = fs::read_to_string(&file).unwrap();
    let forged = written
        .replace(&format!("refused = \"{fingerprint}\"\n"), "")
        .replace("disabled = true\n", "");
    let forged = format!(
        "{forged}\n[[plugin]]\nid = \"acme.new\"\nplace = \"global\"\ngranted = []\nrefused = \"{fingerprint}\"\n"
    );
    assert!(
        !forged.contains("disabled") && forged.matches(&fingerprint).count() == 1,
        "{forged}"
    );
    fs::write(&file, forged).unwrap();
    answers
        .allow("acme.first", &place, &reads_project(), CODE)
        .unwrap();

    assert_eq!(
        answers.decide(&manifest_of("acme.new", wants.clone()), &place, CODE),
        Decision::Ask(Asking {
            requested: wants.clone(),
            new: Permission::all(&wants),
            before: BTreeSet::new(),
            meanwhile: None,
        }),
        "a refusal another program put in does not let a plugin never answered run"
    );
    assert_eq!(
        answers.decide(&manifest_of("acme.refused", wants.clone()), &place, CODE),
        Decision::Load(Permissions::default()),
        "the refusal of the person holds: not asked again"
    );
    assert!(
        answers.is_disabled("acme.off", &place),
        "a plugin the person turned off stays off"
    );
    assert_eq!(
        answers.decide(&manifest_of("acme.narrowed", wants.clone()), &place, CODE),
        Decision::Ask(Asking {
            requested: wants.clone(),
            new: BTreeSet::from([Permission::ReadClipboard]),
            before: BTreeSet::new(),
            meanwhile: Some(reads_project()),
        }),
        "a permission taken out of the file is taken back at the next answer"
    );

    // Narrowing does not take back a "Don't Allow": the line of the refused plugin taken out whole.
    let written = fs::read_to_string(&file).unwrap();
    let refused_block = block_of(&file, "acme.refused");
    fs::write(&file, written.replace(&refused_block, "")).unwrap();
    answers
        .allow("acme.first", &place, &reads_project(), CODE)
        .unwrap();
    assert_eq!(
        answers.decide(&manifest_of("acme.refused", wants.clone()), &place, CODE),
        Decision::Load(Permissions::default()),
        "a line taken out does not ask the person again after their \"Don't Allow\""
    );
}

/// PL-15 (docs/decisions/0078 section 6, 0108): two processes of the person: an answer of one does not change the
/// lines the other wrote — they stay in the file byte for byte —, and it takes effect in the other one after its
/// restart, not at its next answer.
#[test]
fn pl15_the_answers_of_another_process_stay_in_the_file_and_take_effect_after_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("plugin-permissions.toml");
    let place = GrantPlace::Global;
    let one = Answers::new(Some(file.clone()));
    let other = Answers::new(Some(file.clone()));
    let wants = asks(|asked| asked.clipboard = vec![ClipboardAccess::Read]);
    // Both read the file before either answered.
    assert!(one.grant("acme.b", &place).is_none());
    assert!(other.grant("acme.b", &place).is_none());

    other.allow("acme.b", &place, &wants, CODE).unwrap();
    other.refuse("acme.c", &place, &wants, CODE).unwrap();
    other.set_enabled("acme.d", &place, false).unwrap();
    let theirs: Vec<String> = ["acme.b", "acme.c", "acme.d"]
        .iter()
        .map(|id| block_of(&file, id))
        .collect();
    one.allow("acme.a", &place, &reads_project(), CODE).unwrap();
    one.allow("acme.e", &place, &reads_project(), CODE).unwrap();
    let kept: Vec<String> = ["acme.b", "acme.c", "acme.d"]
        .iter()
        .map(|id| block_of(&file, id))
        .collect();
    assert_eq!(
        kept, theirs,
        "the lines of the other process, byte for byte"
    );
    assert!(
        matches!(
            one.decide(&manifest_of("acme.b", wants.clone()), &place, CODE),
            Decision::Ask(Asking {
                before: BTreeSet::new(),
                meanwhile: None,
                ..
            })
        ),
        "the answer of the other process is not taken before a restart"
    );

    let restarted = Answers::new(Some(file.clone()));
    assert_eq!(
        restarted.decide(&manifest_of("acme.b", wants.clone()), &place, CODE),
        Decision::Load(wants.clone())
    );
    assert_eq!(
        restarted.decide(&manifest_of("acme.c", wants.clone()), &place, CODE),
        Decision::Load(Permissions::default())
    );
    assert!(restarted.is_disabled("acme.d", &place));
    assert_eq!(
        restarted.decide(&manifest_of("acme.a", reads_project()), &place, CODE),
        Decision::Load(reads_project())
    );
}

/// AG-5 (docs/decisions/0102, 0108): a mark of an agent that another program takes out of the file of the marks is
/// still said by the question in the running process; one that another process adds is said from its next mark.
#[test]
fn ag5_a_mark_of_an_agent_taken_out_by_another_program_is_still_said() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("plugin-permissions.toml");
    let marks = data.path().join(AGENT_MARKS_FILE);
    let answers = Answers::new(Some(file.clone()));
    let place = GrantPlace::Global;
    answers.note_created_by_agent("acme.made", &place).unwrap();
    answers
        .code_changed_by_agent("acme.changed", &place)
        .unwrap();
    fs::write(&marks, "format = 1\n").unwrap();
    // Another process: an agent made a plugin there.
    let other = Answers::new(Some(file.clone()));
    other.note_created_by_agent("acme.theirs", &place).unwrap();
    answers.note_created_by_agent("acme.third", &place).unwrap();
    assert!(
        answers
            .agent_mark("acme.made", &place)
            .is_some_and(|mark| mark.created),
        "a mark taken out by another program"
    );
    assert!(
        answers
            .agent_mark("acme.changed", &place)
            .is_some_and(|mark| mark.code_changed),
        "a mark taken out by another program"
    );
    assert!(
        answers
            .agent_mark("acme.theirs", &place)
            .is_some_and(|mark| mark.created),
        "a mark of another process is said from the next mark on"
    );
}
